#!/usr/bin/env python3
"""Inventory the signed-in owner's exact source trees. No writes, installs or release approvals."""
from __future__ import annotations

import argparse
import concurrent.futures
import datetime as dt
import hashlib
import json
import os
import re
import subprocess
import sys
from pathlib import Path

VERSION = "1.0.0"
IDENTITY = """id databaseId nameWithOwner visibility isArchived isFork isTemplate isDisabled
isEmpty hasWikiEnabled viewerPermission defaultBranchRef {name target {oid ... on Commit {tree {oid}}}}
latestRelease {tagName publishedAt}"""
PAGE = """query($after:String){viewer{login repositories(first:50,ownerAffiliations:[OWNER],
after:$after,orderBy:{field:NAME,direction:ASC}){pageInfo{hasNextPage endCursor}
totalCount nodes{""" + IDENTITY + "}}}}"
NAME = re.compile(r"[A-Za-z0-9][\w.-]*", re.ASCII)
OID = re.compile(r"[0-9a-f]{40}")
# Only paths, not arbitrary source or private file contents, are reported.
MARKS = {
    "cli": r"(?:^|/)(?:cli-anything[-_.]|agent-harness/|cli/|cli[.]|[a-z0-9-]+-cli/|[a-z0-9-]+_cli[.])",
    "browser": r"(?:^|/)[^/]*(?:noxviola|browser[-_](?:sdk|host|bridge|platform|core|guest|adapter|webview)|webview|shared[-_]browser)[^/]*$",
    "receipt": r"(?:^|/)(?:release[_-]checkout|[a-z0-9._-]*closeout|release[_-]receipt|portfolio[_-]gate)[^/]*$",
    "wiki": r"^(?:wiki/[^/]+[.]md$|[.]github/workflows/[^/]*wiki|(?:scripts|tools)/[^/]*wiki)",
    "workflow": r"^[.]github/workflows/[^/]+[.]ya?ml$",
}
PATTERNS = {k: re.compile(v, re.I | re.ASCII) for k, v in MARKS.items()}
SKIP = re.compile(r"(^|/)(node_modules|target|vendor|__pycache__|[.]venv|dist|recovery)(/|$)")
BROWSER_OWNERS = {"noxviola", "mod-workshop", "mo2r", "enderloom", "modhunter", "athena",
                  "gamesync-next", "project-constellation"}
WRITABLE = {"ADMIN", "MAINTAIN", "WRITE"}


def api(*args):
    try:
        call = subprocess.run(["gh", "api", "--hostname", "github.com", *args], check=True,
                              capture_output=True, timeout=60, stdin=subprocess.DEVNULL,
                              env={**os.environ, "GH_PROMPT_DISABLED": "1", "GH_PAGER": "cat"})
        result = json.loads(call.stdout)
    except (OSError, subprocess.SubprocessError, ValueError) as exc:
        raise ValueError("GitHub read failed; check gh access and rate limits") from exc
    if not isinstance(result, dict) or result.get("errors"):
        raise ValueError("incomplete GitHub response")
    return result


def graphql(query, **variables):
    args = ["graphql", "-f", "query=" + query]
    for key, val in variables.items():
        args.extend(("-f", key + "=" + val))
    return api(*args)["data"]


def owned(owner):
    if not NAME.fullmatch(owner):
        raise ValueError("invalid owner")
    seen, cursors, cursor, total = {}, set(), None, None
    while True:
        viewer = graphql(PAGE, **({"after": cursor} if cursor else {}))["viewer"]
        if viewer["login"].casefold() != owner.casefold():
            raise ValueError("authenticated account differs from requested owner")
        page = viewer["repositories"]
        if total is not None and total != page["totalCount"]:
            raise ValueError("repository count changed during inventory")
        total = page["totalCount"]
        for row in page["nodes"]:
            user, name = row["nameWithOwner"].split("/")
            if user.casefold() != owner.casefold() or not NAME.fullmatch(name) or row["id"] in seen:
                raise ValueError("unexpected owner, name or repeated repository")
            seen[row["id"]] = row
        if not page["pageInfo"]["hasNextPage"]:
            break
        cursor = page["pageInfo"]["endCursor"]
        if not cursor or cursor in cursors:
            raise ValueError("pagination stalled")
        cursors.add(cursor)
    if len(seen) != total or len({x["nameWithOwner"].casefold() for x in seen.values()}) != total:
        raise ValueError("incomplete repository inventory")
    return list(seen.values())


def tree(repo, sha):
    if not OID.fullmatch(sha):
        raise ValueError("invalid Git tree")
    data = api(f"repos/{repo}/git/trees/{sha}?recursive=1")
    if data["sha"] != sha or data["truncated"] is not False:
        raise ValueError("incomplete Git tree")
    return data["tree"]


def evidence(entries):
    found = {name: [] for name in PATTERNS}
    for entry in entries:
        path = entry["path"]
        if entry["type"] != "blob" or entry.get("mode") not in {"100644", "100755"} or SKIP.search(path):
            continue
        for name, pattern in PATTERNS.items():
            if pattern.search(path):
                found[name].append({"path": path, "blob": entry["sha"]})
    return {k: {"count": len(v), "examples": v[:6]} for k, v in found.items()}


SIGNALS = {
    "receipt": r"\b(?:release[_-]checkout|portfolio[_-]gate)[.]py\b",
    "cli_anything": r"\bcli[-_]anything\b|agent[-_]harness",
    "ohmyrust": r"\bohmyrust\b",
    "browser": r"\bnoxviola(?:[-_]browser|[-_]core)?\b",
    "fast": r"\bfast[-_]anything\b",
    "shrink": r"\bshrink[-_]anything\b",
    "rust": r"\brust[-_]anything\b",
    "google": r"\bmigrate[-_]to[-_]rust\b",
    "wiki": r"\.wiki\.git\b|(?:sync|publish|check)[_-]wiki\b",
    "cargo": r"\bcargo\s+(?:test|clippy|check|run|build)\b",
}


def workflow_signals(repo, entries):
    """Match literals, not inferred execution. Never return workflow text."""
    owner, name = repo.split("/")
    files = [e for e in entries if e.get("mode") in {"100644", "100755"}
             and PATTERNS["workflow"].fullmatch(e["path"])]
    hits, inspected = {}, 0
    skipped = []
    for offset in range(0, len(files), 15):
        group = files[offset:offset + 15]
        if not all(OID.fullmatch(e["sha"]) for e in group):
            raise ValueError("invalid workflow blob")
        query = "query($owner:String!,$name:String!){repository(owner:$owner,name:$name){"
        query += " ".join('f%d:object(oid:"%s"){... on Blob{oid isBinary isTruncated text}}'
                          % (i, e["sha"]) for i, e in enumerate(group)) + "}}"
        try:
            values = graphql(query, owner=owner, name=name)["repository"] or {}
        except (ValueError, KeyError, TypeError):
            values = {}
        for i, e in enumerate(group):
            blob = values.get(f"f{i}") or {}
            source = blob.get("text")
            if (blob.get("oid") != e["sha"] or blob.get("isBinary") is not False
                    or blob.get("isTruncated") is not False or not isinstance(source, str)):
                skipped.append(e["path"])
                continue
            inspected += 1
            text = "\n".join(s for s in source.splitlines() if not s.lstrip().startswith("#"))
            for key, pattern in SIGNALS.items():
                if re.search(pattern, text, re.I | re.ASCII):
                    hits.setdefault(key, []).append({"path": e["path"], "blob": e["sha"]})
    return {"inspected": inspected, "total": len(files), "unverified": skipped, "literals": hits}


def audit(row, holds, workflows=False):
    name = row["nameWithOwner"].split("/")[1].lower()
    writable = row["viewerPermission"] in WRITABLE and not row["isArchived"] and not row["isDisabled"]
    scope = "held" if name in holds else ("read-only" if not writable else
                                        "review-fork" if row["isFork"] else "review")
    result = {**row, "writable": writable, "scope": scope, "status": "unverified",
              "browser": "required" if name in BROWSER_OWNERS else "unverified",
              "reason": "no exact source tree"}
    if row["isEmpty"]:
        result.update(status="not_applicable", reason="empty repository")
    elif row["defaultBranchRef"]:
        try:
            entries = tree(row["nameWithOwner"], row["defaultBranchRef"]["target"]["tree"]["oid"])
            marks = evidence(entries)
            result.update(evidence=marks, treeEntries=len(entries),
                          reason="candidate paths only; verify invocation, artifact and workflow")
            if not marks["receipt"]["count"]:
                result.update(status="review", reason="no conventional receipt path; check external or custom gates")
            if workflows:
                result["workflows"] = workflow_signals(row["nameWithOwner"], entries)
                if result["workflows"]["unverified"]:
                    result.update(status="unverified", reason="workflow coverage incomplete")
        except (ValueError, KeyError, TypeError):
            result.update(reason="exact tree unavailable or truncated")
    return result


def inventory(owner, holds, jobs, workflows=False):
    rows = owned(owner)
    if holds - {row["nameWithOwner"].split("/")[1].lower() for row in rows}:
        raise ValueError("hold does not match a repository")
    with concurrent.futures.ThreadPoolExecutor(max_workers=jobs) as pool:
        results = list(pool.map(lambda row: audit(row, holds, workflows), rows))
    return {"version": VERSION, "owner": owner, "observedUtc": dt.datetime.now(dt.timezone.utc).isoformat(),
            "repositoryCount": len(results), "repositories": results,
            "coverage": ("Default tree filenames and workflow literals." if workflows else "Default tree filenames.")
            + " Not proof of runtime adoption, release or wiki publication."}


def tool_route(tool, binary=None):
    catalog = Path(__file__).resolve().parents[1] / "registry" / "agent-tools.json"
    registry = json.loads(catalog.read_text(encoding="utf-8"))
    matches = [x for x in registry["tools"] if x["id"] == tool]
    if len(matches) != 1:
        raise ValueError("unknown or ambiguous tool; see guidance/registry/agent-tools.json")
    item = matches[0]
    if binary:
        if not item.get("windowsX64Sha256"):
            raise ValueError("no reviewed Windows x64 binary pin for this tool")
        size = item.get("windowsX64Bytes")
        if binary.is_symlink() or not binary.is_file():
            raise ValueError("expected a regular local executable")
        actual = binary.stat().st_size
        if actual > 256 * 1024**2 or (size is not None and size != actual):
            raise ValueError("binary size does not match the reviewed Windows x64 pin")
        with binary.open("rb") as stream:
            digest = hashlib.file_digest(stream, "sha256").hexdigest()
        if digest != item["windowsX64Sha256"]:
            raise ValueError("binary does not match the reviewed Windows x64 pin")
        item["binaryMatched"] = True
    return item


def main(argv=None):
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--version", action="version", version=VERSION)
    modes = p.add_mutually_exclusive_group(required=True)
    modes.add_argument("--owner", help="expected signed-in user, not an organization")
    modes.add_argument("--tool", help="look up one local route, e.g. fastsh, without running or installing it")
    p.add_argument("--verify-windows-x64", type=Path, metavar="FILE", help="verify a pinned tool executable without running it")
    p.add_argument("--hold", action="append", default=[], metavar="REPO", help="label as owner-held; repeatable")
    p.add_argument("--jobs", type=int, default=2, choices=range(1, 5))
    p.add_argument("--json", action="store_true", help="private inventory; do not commit this output")
    p.add_argument("--workflows", action="store_true", help="check exact CI workflow blobs for literal references")
    args = p.parse_args(argv)
    try:
        if args.tool:
            if args.workflows or args.hold:
                raise ValueError("inventory options cannot be combined with --tool")
            item = tool_route(args.tool, args.verify_windows_x64)
            print(json.dumps(item) if args.json else "\n".join(f"{k}: {v}" for k, v in item.items()))
            return 0
        if args.verify_windows_x64:
            raise ValueError("--verify-windows-x64 requires --tool")
        data = inventory(args.owner, {s.lower() for s in args.hold}, args.jobs, args.workflows)
    except (OSError, ValueError, KeyError, TypeError) as exc:
        message = str(exc) if isinstance(exc, ValueError) else "missing file or repository metadata"
        print(json.dumps({"error": message}) if args.json else message, file=sys.stderr)
        return 2
    if args.json:
        print(json.dumps(data, separators=(",", ":")))
    else:
        print(data["coverage"])
        for row in data["repositories"]:
            print(row["nameWithOwner"], row["scope"], row["status"], row["reason"])
    return int(any((not x.get("evidence") and not x["isEmpty"]) or x.get("workflows", {}).get("unverified")
                   for x in data["repositories"]))


if __name__ == "__main__":
    raise SystemExit(main())
