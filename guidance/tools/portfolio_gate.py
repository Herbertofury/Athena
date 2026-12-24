#!/usr/bin/env python3
"""Check an exact clean checkout and evidence. Never runs commands supplied by a receipt."""
from __future__ import annotations

import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import sys
from urllib.parse import unquote

from portfolio_quality import BROWSER_OWNERS, OID, VERSION, api
from release_checkout import CORE, nonempty, unique_object, validate

REPO = re.compile(r"[A-Za-z0-9-]+/[\w.-]+", re.ASCII)
ROUTES = ("native_cli", "cli_anything", "api", "headless", "manual_exception")
ROLES = ("sdk_owner", "embedded", "extension", "not_applicable")
HEX = re.compile(r"[0-9a-f]{64}")


def git(path, *args, raw=False):
    try:
        result = subprocess.run(["git", "--no-optional-locks", "-C", str(path), *args],
                                stdin=subprocess.DEVNULL, capture_output=True, timeout=30,
                                check=True, env={**os.environ, "GIT_TERMINAL_PROMPT": "0"})
    except (OSError, subprocess.SubprocessError) as err:
        raise ValueError("Git read failed; verify the checkout, publication and read access") from err
    return result.stdout if raw else result.stdout.decode("utf-8").strip()


def repo_head(project, repo):
    if not REPO.fullmatch(repo):
        raise ValueError("expected an owner/repository name")
    remote = git(project, "remote", "get-url", "origin").removesuffix(".git")
    if remote.casefold() not in {f"https://github.com/{repo}".casefold(), f"git@github.com:{repo}".casefold()}:
        raise ValueError("checkout origin does not match repository")
    if git(project, "status", "--porcelain", "--untracked-files=normal"):
        raise ValueError("candidate worktree is not clean; preserve or checkpoint changes before release")
    # A clean status is not proof of a full checkout when index flags can
    # suppress tracked changes or omit sparse files. Parse only the raw flag
    # byte of each NUL-delimited entry; paths need not be valid UTF-8.
    entries = git(project, "ls-files", "-v", "-z", raw=True)
    if any(entry[:1].islower() or entry.startswith(b"S ")
           for entry in entries.split(b"\0") if entry):
        raise ValueError("candidate worktree uses assume-unchanged or skip-worktree; "
                         "verify a full unmasked checkout before release")
    head = git(project, "rev-parse", "--verify", "HEAD")
    if not OID.fullmatch(head):
        raise ValueError("expected a GitHub commit")
    return head


def read_json(path):
    if path.is_symlink() or not path.is_file():
        raise ValueError("expected regular evidence file")
    with path.open("rb") as stream:
        raw = stream.read(1_048_577)
    if len(raw) > 1_048_576:
        raise ValueError("evidence file exceeds 1 MiB")
    try:
        data = json.loads(raw, object_pairs_hook=unique_object)
    except (ValueError, UnicodeError, RecursionError) as exc:
        raise ValueError("invalid JSON or duplicate field in evidence") from exc
    if not isinstance(data, dict):
        raise ValueError("expected a JSON object")
    return data, hashlib.sha256(raw).hexdigest()


def check_report(base, key, row, head):
    name = row.get("report_file")
    if not isinstance(name, str) or not re.fullmatch(r"[A-Za-z0-9][A-Za-z0-9_.-]*[.]json", name):
        raise ValueError(f"{key}: a report filename in the receipt directory is required")
    report, digest = read_json(base / name)
    if digest != row.get("report_sha256") or report.get("head") != head or report.get("gate") != key:
        raise ValueError(f"{key}: evidence identity mismatch")
    if (type(report.get("exit")) is not int or report["exit"] != 0
            or not nonempty(report.get("result")) or not nonempty(report.get("command"))):
        raise ValueError(f"{key}: require successful command, integer exit and result")
    if report["command"] != row.get("command"):
        raise ValueError(f"{key}: command mismatch")
    if key in CORE and report.get("tool_version") != row.get("tool_version"):
        raise ValueError(f"{key}: version mismatch")


def checked_blob(project, revision, path):
    if not page_path(path):
        raise ValueError("invalid wiki page path")
    # Both symlinks and ordinary files are Git blobs. Check the mode as well as the object.
    line = git(project, "ls-tree", "--full-tree", revision, "--", path)
    match = re.fullmatch(r"100(?:644|755) blob ([a-f0-9]{40})\t[^\n]+", line)
    if not match:
        raise ValueError("expected one regular tracked Markdown file, never a symlink")
    return match.group(1)


def docs_match(pub, project, repo, head, wiki, baseline):
    root = f"https://github.com/{repo}"
    if pub["mode"] == "repository_docs":
        if wiki is not None or not pub["url"].startswith(f"{root}/blob/{head}/"):
            raise ValueError("repository documentation requires exact-head links and no wiki override")
        info = api(f"repos/{repo}")
        if info.get("full_name") != repo or info.get("has_wiki") is not False:
            raise ValueError("repository-only closeout requires a confirmed disabled wiki")
        if api(f"repos/{repo}/commits/{head}").get("sha") != head:
            raise ValueError("documentation revision is not published")
        path = pub["url"].split(f"/blob/{head}/", 1)[1]
        checked_blob(project, head, unquote(path))
        return
    if not wiki or not pub["url"].startswith(f"{root}/wiki/") or not pub["url"].removeprefix(f"{root}/wiki/"):
        raise ValueError("supply a verified live wiki checkout for this repository")
    commit = pub["wiki_commit"]
    remote = git(project, "ls-remote", "--exit-code", f"{root}.wiki.git", "HEAD")
    if remote.split() != [commit, "HEAD"] or git(wiki, "rev-parse", "--verify", "HEAD") != commit:
        raise ValueError("wiki readback does not match the advertised live commit")
    pages = pub.get("pages")
    if not isinstance(pages, dict) or not pages:
        raise ValueError("supply each changed source page and wiki filename")
    if not all(page_path(k) and page_path(v) for k, v in pages.items()):
        raise ValueError("invalid wiki page path")
    slugs = {page[:-3].replace(" ", "-").casefold() for page in pages.values()}
    url_slug = unquote(pub["url"].removeprefix(f"{root}/wiki/")).casefold()
    if url_slug not in slugs or len(slugs) != len(pages):
        raise ValueError("publication URL must identify a mapped page and destinations must be unique")
    changed = git(project, "diff", "--name-only", "--no-renames", "--diff-filter=ACMRT",
                  "-z", baseline, head, "--", "wiki/", "docs/wiki/")
    if any(p.lower().endswith(".md") and p not in pages for p in changed.split("\0")):
        raise ValueError("include every changed wiki source page in the readback")
    for path, page in pages.items():
        source = checked_blob(project, head, path)
        if checked_blob(wiki, commit, page) != source:
            raise ValueError("wiki page content differs from the checked-in source")


def page_path(path):
    return (isinstance(path, str) and re.fullmatch(r"[\w ./-]+[.]md", path) is not None
            and not set(path.split("/")).intersection({"", "..", "."}))


def verify(receipt, base, head, repo, project, wiki):
    issues = validate(receipt, head)
    if issues:
        return issues
    checks = receipt["checks"]
    if receipt.get("repository") != repo:
        issues.append("receipt repository mismatch")
    for name in CORE:
        result = receipt["core_tools"][name]
        if result["status"] == "not_applicable":
            if result.get("basis") not in {"docs_only", "native_rust", "no_supported_source", "no_port_boundary"}:
                issues.append(f"{name}: specify the actual inapplicability basis")
            elif name == "shrink-anything" and result["basis"] in {"native_rust", "no_port_boundary"}:
                issues.append("native Rust still needs Shrink Anything")
        else:
            try:
                check_report(base, name, result, head)
            except (ValueError, OSError) as exc:
                issues.append(f"{name}: evidence unavailable or inconsistent" if not isinstance(exc, ValueError) else str(exc))
    cli = checks.get("cli_first", {})
    if cli.get("route") not in ROUTES:
        issues.append("CLI-first route is missing or unsupported")
    elif cli["route"] == "manual_exception" and not all(nonempty(cli.get(k)) for k in ("gap", "consent")):
        issues.append("manual exception needs a concrete capability gap and consent reference")
    else:
        try:
            check_report(base, "cli_first", cli, head)
        except (ValueError, OSError):
            issues.append("CLI-first command lacks matching successful evidence")
    browser = checks.get("browser_scope", {})
    role = browser.get("role")
    if role not in ROLES or not nonempty(browser.get("reason")):
        issues.append("state the browser scope and rationale")
    elif role in ("embedded", "sdk_owner"):
        revision = browser.get("source_revision")
        try:
            check_report(base, "browser_scope", browser, head)
        except (ValueError, OSError):
            issues.append("browser scope lacks matching successful evidence")
        if not isinstance(revision, str) or not OID.fullmatch(revision):
            issues.append("browser scope needs the exact reviewed Noxviola source revision")
        for field in ("capabilities", "fallback", "disposition", "runtime_evidence"):
            if not nonempty(browser.get(field)):
                issues.append(f"browser scope needs {field}")
    elif repo.split("/")[1].lower() in BROWSER_OWNERS and browser.get("touches_browser") is not False:
        issues.append("known browser host: only a documented non-browser scope may skip host evidence")
    if receipt["retained_optimization"]:
        parity = checks["optimization_equivalence"]
        before = parity.get("baseline_sha256")
        if (not isinstance(before, str) or not HEX.fullmatch(before) or before != parity.get("candidate_sha256")
                or not all(nonempty(parity.get(k)) for k in ("workload", "measurement", "rollback"))):
            issues.append("retained optimization needs equal output hashes, same-work measurement and rollback")
    if not issues:
        try:
            docs_match(checks["documentation_closeout"]["publication"], project, repo, head, wiki,
                       receipt["baseline"])
        except (OSError, ValueError) as exc:
            issues.append(str(exc) if isinstance(exc, ValueError) else "wiki readback failed")
    return issues


def main(argv=None):
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--version", action="version", version=VERSION)
    p.add_argument("--project", required=True, type=Path)
    p.add_argument("--repository", required=True)
    p.add_argument("--receipt", required=True, type=Path)
    p.add_argument("--wiki", type=Path, help="existing checkout matching the published GitHub Wiki")
    p.add_argument("--json", action="store_true")
    args = p.parse_args(argv)
    try:
        receipt, _ = read_json(args.receipt)
        head = repo_head(args.project, args.repository)
        issues = verify(receipt, args.receipt.parent, head, args.repository, args.project, args.wiki)
        if not issues and repo_head(args.project, args.repository) != head:
            issues.append("candidate moved during verification")
    except (OSError, ValueError, RecursionError, TypeError, KeyError) as exc:
        message = str(exc) if isinstance(exc, ValueError) else "invalid checkout or evidence"
        print(json.dumps({"error": message}) if args.json else message, file=sys.stderr)
        return 2
    result = {"head": head, "status": "blocked" if issues else "consistent", "issues": issues,
              "scope": "Evidence consistency only; not approval, native acceptance or publication."}
    print(json.dumps(result) if args.json else "\n".join([result["status"], *issues, result["scope"]]))
    return int(bool(issues))


if __name__ == "__main__":
    raise SystemExit(main())
