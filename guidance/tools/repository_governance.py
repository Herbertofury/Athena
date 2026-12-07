#!/usr/bin/env python3
"""Athena-owned port of Agent-Foundry 87166b5 repository governance.

Versioned shared-policy snapshots; preserve repository-specific instructions.

plan/status/verify-consumer are read-only. apply never replaces AGENTS.md or edited snapshots.
This is separate from foundry_sync.py's explicitly selected Skill installs.
"""
from __future__ import annotations

import argparse
import hashlib
import json
import re
import subprocess
import sys
from pathlib import Path

from athena_io import atomic_json, load_json
from adoption_transaction import write_set

SOURCE_URL = "https://github.com/Herbertofury/Athena"
MANIFEST = "registry/repository-governance.json"
LOCK = ".athena/governance-lock.json"
SNAPSHOT = ".agents/athena"
POLICY_FILES = (
    "PRODUCT_INVARIANTS.md", "MODERNIZATION_STANDARD.md", "DESIGN_QUALITY_STANDARD.md",
    "PORTFOLIO_PILLARS.md", "FIVE_PRODUCT_EXPERIENCE_PILLARS.md",
    "FAILURE_INTELLIGENCE_STANDARD.md", "CHALLENGER_INTEGRATION_STANDARD.md",
    "PERFORMANCE_ACCEPTANCE.md", "RUNTIME_PROOF.md", "DURABLE_EXECUTION_STANDARD.md",
    "EVALUATION_STANDARD.md", "OBSERVABILITY_STANDARD.md", "INTEROPERABILITY_STANDARD.md",
    "AUTHORIZATION_CONTROL_STANDARD.md", "THIRD_PARTY_SKILL_SECURITY.md",
    "SUPPLY_CHAIN_STANDARD.md", "DISTRIBUTION_STANDARD.md", "templates/AGENTS.repository.md",
)


def content(path: Path) -> bytes:
    # Markdown snapshots are portable across Git's Windows line-ending conversion.
    return path.read_text(encoding="utf-8").replace("\r\n", "\n").encode("utf-8")


def digest(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def release(repo: Path, version: str) -> dict:
    if not re.fullmatch(r"\d+\.\d+\.\d+", version):
        raise ValueError("version must be major.minor.patch")
    ids = re.findall(r"^## (\d+)\. ", (repo / POLICY_FILES[0]).read_text(encoding="utf-8"), re.M)
    return {"schemaVersion": 1, "version": version, "sourceRepository": SOURCE_URL,
            "digestFormat": "sha256-utf8-lf", "invariantIds": [int(x) for x in ids],
            "files": {name: digest(content(repo / name)) for name in POLICY_FILES}}


def checked_release(repo: Path) -> dict:
    manifest = load_json(repo / MANIFEST, None)
    if not isinstance(manifest, dict) or manifest.get("schemaVersion") != 1:
        raise ValueError("missing/unsupported repository governance manifest")
    if manifest != release(repo, manifest["version"]):
        raise ValueError("canonical policy drift; publish a new manifest version before adoption")
    return manifest


def destination(name: str) -> str:
    filename = "AGENTS-adapter.md" if name.startswith("templates/") else name
    return f"{SNAPSHOT}/{filename}"


def safe_path(target: Path, relative: str) -> Path:
    # Never write through a symlink/junction into another project or user directory.
    path = target / relative
    for item in [path, *path.parents]:
        if item == target:
            break
        if item.is_symlink() or (hasattr(item, "is_junction") and item.is_junction()):
            raise ValueError(f"linked destination refused: {item}")
    if not path.resolve().is_relative_to(target.resolve()):
        raise ValueError(f"destination escapes target: {relative}")
    return path


def plan(repo: Path, target: Path) -> tuple[dict, dict, list[dict]]:
    if not target.is_dir() or target == repo:
        raise ValueError("target must be an existing consumer directory, separate from Athena guidance")
    manifest = checked_release(repo)
    legacy = safe_path(target, ".agent-foundry/governance-lock.json")
    if legacy.exists():
        raise ValueError("legacy Agent-Foundry consumer: preserve its lock and snapshots; reviewed migration required before Athena apply")
    lock = load_json(safe_path(target, LOCK), {})
    if lock and (lock.get("schemaVersion") != 1 or lock.get("sourceRepository") != SOURCE_URL):
        raise ValueError("foreign or unsupported governance lock; preserve and review it")
    managed = lock.get("files", {})
    actions = []
    for source, wanted in manifest["files"].items():
        rel = destination(source)
        path = safe_path(target, rel)
        current = digest(content(path)) if path.is_file() else None
        previous = managed.get(rel)
        if path.exists() and (not path.is_file() or not previous):
            action, reason = "conflict", "unmanaged destination exists"
        elif previous and current != previous:
            action, reason = "conflict", "managed snapshot locally edited or removed"
        elif current == wanted:
            action, reason = "noop", "pinned snapshot matches"
        else:
            action, reason = ("update" if previous else "create"), "canonical snapshot changed or missing"
        actions.append({"action": action, "path": rel, "reason": reason, "sha256": wanted})
    # Root instructions are project-owned. Add a new router only when absent.
    root = safe_path(target, "AGENTS.md")
    if root.exists() and not root.is_file():
        actions.append({"action": "conflict", "path": "AGENTS.md", "reason": "not a regular file"})
    elif not root.exists():
        actions.append({"action": "create", "path": "AGENTS.md", "reason": "add thin repository router"})
    elif not re.search(r"\.agents/athena/(?:PRODUCT_INVARIANTS|AGENTS-adapter)\.md", root.read_text(encoding="utf-8")):
        actions.append({"action": "review", "path": "AGENTS.md", "reason": "preserved; add a reviewed reference to .agents/athena/AGENTS-adapter.md"})
    claude = safe_path(target, "CLAUDE.md")
    if not claude.exists():
        actions.append({"action": "create", "path": "CLAUDE.md", "reason": "import project-owned AGENTS.md"})
    elif not claude.is_file():
        actions.append({"action": "conflict", "path": "CLAUDE.md", "reason": "not a regular file"})
    elif not re.search(r"^@(?:\./)?AGENTS\.md\s*$", claude.read_text(encoding="utf-8"), re.M):
        actions.append({"action": "review", "path": "CLAUDE.md", "reason": "preserved; review existing guidance and add @AGENTS.md import"})
    override = safe_path(target, "AGENTS.override.md")
    if override.exists():
        if not override.is_file():
            actions.append({"action": "conflict", "path": "AGENTS.override.md", "reason": "not a regular file"})
        elif not re.search(r"\.agents/athena/(?:PRODUCT_INVARIANTS|AGENTS-adapter)\.md", override.read_text(encoding="utf-8")):
            actions.append({"action": "review", "path": "AGENTS.override.md",
                            "reason": "preserved; review harness precedence and add adapter integration to the override"})
    lock_current = lock.get("version") == manifest["version"] and managed == {
        destination(k): v for k, v in manifest["files"].items()}
    actions.append({"action": "noop" if lock_current else "update", "path": LOCK,
                    "reason": "adoption lock matches" if lock_current else "record adoption version and lineage"})
    return manifest, lock, actions


def apply(repo: Path, target: Path) -> list[dict]:
    manifest, _, actions = plan(repo, target)
    if any(a["action"] == "conflict" for a in actions):
        raise ValueError("conflicts detected; no files changed")
    # Preflight the whole write set before starting any writes.
    for action in actions:
        safe_path(target, action["path"])
    data = {destination(name): content(repo / name) for name in manifest["files"]}
    if any(digest(data[destination(name)]) != expected for name, expected in manifest["files"].items()):
        raise ValueError("source changed during planning; no files changed")
    data["AGENTS.md"] = b"# Repository instructions\n\nRead `.agents/athena/AGENTS-adapter.md` for the pinned shared engineering core.\nKeep this file and nested instructions project-owned: setup, commands, constraints and acceptance belong here.\n"
    data["CLAUDE.md"] = b"@AGENTS.md\n"
    commit = subprocess.run(["git", "-C", str(repo), "rev-parse", "HEAD"],
                            capture_output=True, text=True, check=True).stdout.strip()
    dirty = subprocess.run(["git", "-C", str(repo), "status", "--porcelain"],
                           capture_output=True, text=True, check=True).stdout.strip()
    payloads = {a["path"]: data[a["path"]] for a in actions
                if a["action"] in {"create", "update"} and a["path"] != LOCK}
    if any(a["path"] == LOCK and a["action"] == "update" for a in actions):
        lock_data = {"schemaVersion": 1, "sourceRepository": SOURCE_URL,
                    "sourceCommit": commit, "sourceWorkingTreeDirty": bool(dirty),
                    "version": manifest["version"], "digestFormat": manifest["digestFormat"],
                    "files": {destination(k): v for k, v in manifest["files"].items()}}
        # Lock is committed last, after all snapshots and optional routers.
        payloads[LOCK] = (json.dumps(lock_data, indent=2, sort_keys=True) + "\n").encode("utf-8")
    write_set(target, payloads, safe_path)
    return plan(repo, target)[2]


LEGACY_LOCK = ".agent-foundry/governance-lock.json"
LEGACY_URL = "https://github.com/Herbertofury/Agent-Foundry"
PIN_ROUTE = re.compile(r"(?i)^Read[ \t]+`(\.agents/(?:athena|foundry)/AGENTS-adapter\.md)`")
FENCE = re.compile(r"^ {0,3}(`{3,}|~{3,})(.*)$")
VERIFY_FILE_LIMIT = 128 * 1024


def read_review_text(target: Path, relative: str) -> str:
    path = safe_path(target, relative)
    if not path.is_file():
        raise ValueError(f"expected ordinary file: {relative}")
    with path.open("rb") as file:
        data = file.read(VERIFY_FILE_LIMIT + 1)
    if len(data) > VERIFY_FILE_LIMIT:
        raise ValueError(f"governance review limit exceeded: {relative}")
    return data.decode("utf-8").replace("\r\n", "\n")


def verify_lock(target: Path, relative: str, source: str,
                expected_keys: set[str], canonical: dict | None = None) -> dict:
    lock = json.loads(read_review_text(target, relative))
    if (not isinstance(lock, dict) or type(lock.get("schemaVersion")) is not int
            or lock["schemaVersion"] != 1 or lock.get("digestFormat") != "sha256-utf8-lf"
            or lock.get("sourceRepository") != source or lock.get("sourceWorkingTreeDirty") is not False
            or not isinstance(lock.get("sourceCommit"), str)
            or not re.fullmatch(r"[a-f0-9]{40}", lock["sourceCommit"])
            or not isinstance(lock.get("version"), str) or not re.fullmatch(r"\d+\.\d+\.\d+", lock["version"])
            or not isinstance(lock.get("files"), dict) or set(lock["files"]) != expected_keys):
        raise ValueError(f"unsupported or incomplete governance lock: {relative}")
    if canonical and (
        lock["version"] != canonical["version"]
        or lock["files"] != {destination(k): v for k, v in canonical["files"].items()}
    ):
        raise ValueError("Athena lock does not match the selected canonical release")
    for filename, expected in sorted(lock["files"].items()):
        if not isinstance(expected, str) or not re.fullmatch(r"[a-f0-9]{64}", expected):
            raise ValueError(f"invalid digest: {filename}")
        if digest(read_review_text(target, filename).encode("utf-8")) != expected:
            raise ValueError(f"pinned file drift: {filename}")
    return {"version": lock["version"], "claimedSourceCommit": lock["sourceCommit"],
            "filesVerified": len(expected_keys),
            "verification": "canonical release and local bytes" if canonical else "local bytes against retained lock"}


def read_directives(markdown: str) -> list[str]:
    routes = []
    fence = None
    for line in re.sub(r"<!--.*?(?:-->|\Z)", "", markdown, flags=re.S).splitlines():
        mark = FENCE.match(line)
        if fence:
            if mark and mark[1][0] == fence[0] and len(mark[1]) >= len(fence) and not mark[2].strip():
                fence = None
            continue
        if mark:
            fence = mark[1]
        elif route := PIN_ROUTE.match(line):
            routes.append(route[1])
    return routes


def verify_consumer(repo: Path, target: Path) -> dict:
    """Check explicit routes and immutable snapshot bytes; no adoption or writes."""
    if not target.is_dir() or target == repo:
        raise ValueError("select a separate consumer directory")
    canonical = checked_release(repo)
    expected = {destination(name) for name in canonical["files"]}
    native = verify_lock(target, LOCK, SOURCE_URL, expected, canonical)
    expected_route = f"{SNAPSHOT}/AGENTS-adapter.md"
    for path in ("AGENTS.md", "AGENTS.override.md"):
        candidate = safe_path(target, path)
        if path != "AGENTS.md" and not candidate.exists():
            continue
        if read_directives(read_review_text(target, path)) != [expected_route]:
            raise ValueError(f"explicit Athena-only Read directive not verified: {path}")
    legacy = None
    if safe_path(target, LEGACY_LOCK).exists():
        retained = {name.replace(f"{SNAPSHOT}/", ".agents/foundry/", 1) for name in expected}
        legacy = verify_lock(target, LEGACY_LOCK, LEGACY_URL, retained)
    return {"schemaVersion": 1, "rootReadDirective": expected_route, "athena": native,
            "retainedLegacy": legacy,
            "scope": "Offline pinned bytes and root Read directives; no loaded-client, provenance, or retirement proof."}


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("command", choices=("manifest", "check", "plan", "status", "apply", "verify-consumer"))
    parser.add_argument("--repo", type=Path, default=Path(__file__).resolve().parents[1])
    parser.add_argument("--target", type=Path)
    parser.add_argument("--version", help="explicit new version for manifest generation")
    args = parser.parse_args()
    try:
        repo = args.repo.resolve()
        if args.command == "manifest":
            if not args.version:
                raise ValueError("manifest requires --version")
            new = release(repo, args.version)
            old = load_json(repo / MANIFEST, {})
            if old and new != old and tuple(map(int, args.version.split('.'))) <= tuple(map(int, old["version"].split('.'))):
                raise ValueError("changed shared policy requires a newer version")
            atomic_json(repo / MANIFEST, new)
            print(f"Recorded repository governance {args.version}")
        elif args.command == "check":
            print(f"Canonical repository governance {checked_release(repo)['version']} verified")
        else:
            if not args.target:
                raise ValueError("consumer command requires --target; targets are never discovered automatically")
            target = args.target.expanduser().resolve()
            if args.command == "verify-consumer":
                print(json.dumps(verify_consumer(repo, target), indent=2))
                return 0
            actions = apply(repo, target) if args.command == "apply" else plan(repo, target)[2]
            print(json.dumps(actions, indent=2))
            if any(a["action"] == "conflict" for a in actions):
                return 2
            if args.command in {"status", "apply"} and any(a["action"] != "noop" for a in actions):
                return 2
        return 0
    except (ValueError, OSError, KeyError, subprocess.CalledProcessError) as exc:
        print(f"repository-governance: {exc}", file=sys.stderr)
        return 3


if __name__ == "__main__":
    raise SystemExit(main())
