#!/usr/bin/env python3
"""Verify exact CI evidence and publish a new immutable-version prerelease.

Standard-library CI orchestration only. This is not a storage cleanup engine.
The generated schema-6 receipt is a release attachment, never a source commit.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path, PurePosixPath
import re
import stat
import subprocess
import tarfile
import tomllib
import urllib.error
import urllib.parse
import urllib.request
import zipfile

PACKAGE = Path("crates/storageguard")
ARTIFACTS = Path("storageguard-release")
STATE = Path(".storageguard-release-state")
RECEIPT = ARTIFACTS / "storageguard-release-receipt.json"
WINDOWS_RESERVED_NAMES = frozenset({"con", "prn", "aux", "nul", "conin$", "conout$"}
                                   | {prefix + digit for prefix in ("com", "lpt") for digit in "123456789¹²³"})


def require(condition, message):
    if not condition:
        raise RuntimeError(message)


def git(*args):
    return subprocess.check_output(["git", *args], text=True).strip()


def context():
    version = tomllib.loads((PACKAGE / "Cargo.toml").read_text())["package"]["version"]
    require(re.fullmatch(r"[0-9]+\.[0-9]+\.[0-9]+(?:-[0-9A-Za-z.-]+)?(?:\+[0-9A-Za-z.-]+)?", version), "invalid package version")
    repository = os.environ["GITHUB_REPOSITORY"]
    require(re.fullmatch(r"[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+", repository), "invalid repository")
    head = git("rev-parse", "HEAD")
    require(head == os.environ["GITHUB_SHA"], "checkout HEAD differs from the triggering candidate")
    tag = f"storageguard-v{version}"
    ref = os.environ["GITHUB_REF"]
    require(os.environ["GITHUB_EVENT_NAME"] == "push", "publication requires a push event")
    require(ref in ("refs/heads/main", f"refs/tags/{tag}"), "tag must exactly match the Cargo version; only main or that version tag can publish")
    return {"repository": repository, "head": head, "version": version, "tag": tag, "main": ref == "refs/heads/main"}


def api(path, data=None):
    headers = {
        "Accept": "application/vnd.github+json",
        "Authorization": f"Bearer {os.environ['GH_TOKEN']}",
        "X-GitHub-Api-Version": "2022-11-28",
    }
    body = None if data is None else json.dumps(data).encode()
    request = urllib.request.Request(f"https://api.github.com/{path}", data=body, headers=headers, method="GET" if data is None else "POST")
    try:
        with urllib.request.urlopen(request, timeout=30) as response:
            return json.load(response)
    except urllib.error.HTTPError as error:
        if data is None and error.code == 404:
            return None
        raise RuntimeError(f"GitHub API {request.method} failed with HTTP {error.code}; publication stopped") from None


def remote_version(c):
    escaped = urllib.parse.quote(c["tag"], safe="")
    prefix = f"repos/{c['repository']}"
    return api(f"{prefix}/releases/tags/{escaped}"), api(f"{prefix}/git/ref/tags/{escaped}")


def tag_commit(c, tag):
    require(tag is not None, "expected version tag is absent")
    obj = tag["object"]
    for _ in range(8):
        if obj["type"] == "commit":
            return obj["sha"]
        require(obj["type"] == "tag", "version tag has unsupported target type")
        obj = api(f"repos/{c['repository']}/git/tags/{obj['sha']}")["object"]
    raise RuntimeError("version tag nesting exceeds expected bounds")


def verify_tag(c, tag):
    require(tag_commit(c, tag) == c["head"], "version tag points to different source; refusing mismatched artifacts")


def eligible(c):
    release, tag = remote_version(c)
    if release is not None:
        print(f"Preserving existing version {c['tag']}; no assets, release or tag will be overwritten.")
        return False
    if c["main"] and tag is not None:
        if tag_commit(c, tag) != c["head"]:
            print(f"Preserving existing tag {c['tag']} at a different commit; publication skipped.")
            return False
        print(f"Resuming unpublished tag {c['tag']} at the exact candidate commit.")
    if not c["main"]:
        verify_tag(c, tag)
    return True


def plan(c):
    publish = eligible(c)
    with open(os.environ["GITHUB_OUTPUT"], "a", encoding="utf-8") as output:
        output.write(f"publish={'true' if publish else 'false'}\n")
    print(json.dumps({"publish": publish, "tag": c["tag"], "target": c["head"]}))


def sha256(data):
    return hashlib.sha256(data).hexdigest()


def validate_member(name, is_directory=False):
    path = PurePosixPath(name)
    require("\\" not in name and not path.is_absolute() and ".." not in path.parts,
            "unsafe archive member")
    require(path.parts and path.parts[0] == "StorageGuard", "archive must contain one StorageGuard top-level folder")
    require(len(path.parts) > 1 or is_directory, "archive top-level member must be a directory")
    # Both portable artifacts must have the same unambiguous Windows path
    # semantics, even when inspected on the Linux publisher.
    for component in path.parts:
        stem = component.split(".", 1)[0].rstrip(" ").casefold()
        require(not component.endswith((".", " ")) and stem not in WINDOWS_RESERVED_NAMES
                and not any(ord(char) < 32 or char in '<>:"|?*' for char in component),
                "nonportable Windows archive member")
    canonical = path.as_posix()
    require(name == canonical or (is_directory and name == canonical + "/"), "noncanonical archive member")
    return canonical


def archive_files(path):
    result = {}
    seen = set()
    nodes = {}

    def record(name, is_directory):
        canonical = validate_member(name, is_directory)
        # Windows extracts case-insensitively. Register implicit parent nodes
        # too, so different spellings or a file-as-parent cannot alias a target.
        key = canonical.casefold()
        require(key not in seen, "duplicate or case-aliased archive member")
        seen.add(key)
        parts = canonical.split("/")
        for index in range(1, len(parts) + 1):
            prefix = "/".join(parts[:index])
            kind = "directory" if is_directory or index < len(parts) else "file"
            previous = nodes.setdefault(prefix.casefold(), (prefix, kind))
            require(previous == (prefix, kind), "case-aliased or conflicting archive path prefix")

    if path.suffix == ".zip":
        with zipfile.ZipFile(path) as archive:
            for member in archive.infolist():
                require(member.orig_filename == member.filename, "ZIP parser altered archive member name")
                record(member.filename, member.is_dir())
                mode = member.external_attr >> 16
                require(not stat.S_ISLNK(mode), "release archive contains a symbolic link")
                if member.create_system == 3:
                    kind = stat.S_IFDIR if member.is_dir() else stat.S_IFREG
                    # A missing Unix type is common for ordinary ZIP writers.
                    require(stat.S_IFMT(mode) in (0, kind), "release ZIP contains a non-regular or mismatched entry")
                if not member.is_dir():
                    result[member.filename] = archive.read(member)
    else:
        with tarfile.open(path, "r:gz") as archive:
            for member in archive.getmembers():
                record(member.name, member.isdir())
                require(member.isfile() or member.isdir(), "release archive contains a non-regular entry")
                if member.isfile():
                    result[member.name] = archive.extractfile(member).read()
    return result


def verify_artifacts():
    verified = []
    candidate_files = [Path("README.md"), Path("LICENSE-MIT"), Path("THIRD-PARTY-NOTICES.txt")]
    for directory in ("docs", "evidence"):
        candidate_files.extend(sorted(p.relative_to(PACKAGE) for p in (PACKAGE / directory).rglob("*") if p.is_file()))
    for platform, name, binary in [
        ("linux", "storageguard-Linux-X64.tar.gz", "storageguard"),
        ("windows", "storageguard-Windows-X64.zip", "storageguard.exe"),
    ]:
        path = ARTIFACTS / name
        checksum_path = path.with_name(path.name + ".sha256")
        words = checksum_path.read_text(encoding="ascii").split()
        require(len(words) == 2 and words[1] == name, "invalid archive checksum record")
        archive_digest = sha256(path.read_bytes())
        require(words[0] == archive_digest, f"archive checksum mismatch: {name}")
        files = archive_files(path)
        expected = {f"StorageGuard/{relative.as_posix()}" for relative in candidate_files}
        expected.update(f"StorageGuard/{relative}" for relative in (binary, "storageguard.sha256.json", "rustic-round-trip.json"))
        require(set(files) == expected, f"archive file set differs from the exact candidate package: {name}")
        actual_binary = sha256(files[f"StorageGuard/{binary}"])
        declared = json.loads(files["StorageGuard/storageguard.sha256.json"].decode("utf-8-sig"))
        require(actual_binary == declared["sha256"], f"bundled executable hash mismatch: {name}")
        for relative in candidate_files:
            packaged = files[f"StorageGuard/{relative.as_posix()}"]
            source = (PACKAGE / relative).read_bytes()
            require(packaged.replace(b"\r\n", b"\n") == source.replace(b"\r\n", b"\n"), f"packaged documentation differs: {relative}")
        native_bytes = files["StorageGuard/rustic-round-trip.json"]
        native = json.loads(native_bytes)
        require(native["platform"] == platform and native["rustic_version"] == "rustic v0.12.0", "wrong native recovery receipt")
        require(native.get("storageguard_binary_sha256") == actual_binary,
                "native recovery was not executed through this exact packaged CLI binary")
        version = tomllib.loads((PACKAGE / "Cargo.toml").read_text())["package"]["version"]
        require(native.get("storageguard_version") == f"storageguard {version}", "native recovery used a different CLI version")
        require(native.get("wrong_password_cli_exit_code") == 6, "wrong-password failure was not visible to CLI automation")
        require(type(native.get("whitespace_suffixes_tested")) is int
                and native["whitespace_suffixes_tested"] == {"linux": 25, "windows": 19}[platform],
                f"native recovery evidence missing: {platform} whitespace_suffixes_tested")
        for field in ("corrupt_pack_check_child_exit_code", "corrupt_pack_restore_child_exit_code"):
            require(field in native and (native[field] is None
                    or (type(native[field]) is int and native[field] != 0)),
                    f"native corruption failure was not visible: {platform} {field}")
        for field in ("independent_sha256_round_trip", "empty_directory_restored", "cleanup_protected_file_backed_up",
                      "state_credentials_and_policy_excluded", "disposable_root_excluded", "retention_preview_preserved_snapshots",
                      "wrong_password_rejected", "full_repository_read_data_check", "explicit_compression_configuration",
                      "executed_via_cli", "doctor_verified", "nested_state_and_policy_names_preserved",
                      "literal_metacharacter_exclusions_verified", "custom_policy_excluded",
                      "literal_custom_policy_sibling_preserved", "relative_policy_resolved_from_caller_directory",
                      "active_output_files_excluded", "restore_output_overlap_rejected_before_creation",
                      "literal_whitespace_exclusions_verified", "corrupt_pack_check_failure_reported",
                      "corrupt_pack_restore_failure_reported", "corrupt_pack_source_and_prior_restore_preserved",
                      "corrupt_pack_reverted_fixture_retry_verified"):
            require(native.get(field) is True, f"native recovery evidence missing: {platform} {field}")
        verified.append({"platform": platform, "archive": name, "sha256": archive_digest,
                         "binary_sha256": actual_binary, "native_receipt_sha256": sha256(native_bytes),
                         "native_receipt": native})
    return verified


def verify_native_jobs(c):
    run_id = os.environ["GITHUB_RUN_ID"]
    prefix = f"repos/{c['repository']}/actions/runs/{run_id}"
    run = api(prefix)
    require(run is not None and run["head_sha"] == c["head"], "CI run source does not match release candidate")
    jobs = api(prefix + "/jobs?filter=latest&per_page=100")["jobs"]
    evidence = []
    common = ["Formatting", "Release proof tests", "Functional and adversarial tests", "Strict compiler lint",
              "Fetch checksum-pinned StorageGuard 0.2.0 for native compatibility proof",
              "Previous published CLI rejects active journals and reads compact receipts",
              "Native Rustic backup, full-data check, and independent restore comparison",
              "Build portable CLI", "Package a single portable folder", "Retain exact candidate binary and guide"]
    for runner, platform in (("ubuntu-latest", "Linux"), ("windows-latest", "Windows")):
        matches = [job for job in jobs if job["name"] == f"native ({runner})"]
        require(len(matches) == 1 and matches[0]["conclusion"] == "success", f"native {platform} job has not passed")
        job = matches[0]
        steps = {step["name"]: step for step in job["steps"]}
        for name in common + [f"CLI smoke ({platform})"]:
            require(steps.get(name, {}).get("conclusion") == "success", f"required native step not passed: {platform} {name}")
        evidence.append({"platform": platform, "job_id": job["id"], "url": job["html_url"], "conclusion": job["conclusion"]})
    return evidence


def verify_project_workflow(c):
    workflow = "athena-learning-checks.yml"
    query = urllib.parse.urlencode({"head_sha": c["head"], "event": "push", "status": "success", "per_page": 100})
    result = api(f"repos/{c['repository']}/actions/workflows/{workflow}/runs?{query}")
    require(result is not None, "required Athena learning workflow is unavailable")
    candidates = [run for run in result["workflow_runs"]
                  if run["head_sha"] == c["head"] and run["event"] == "push"
                  and run["status"] == "completed" and run["conclusion"] == "success"
                  and run.get("head_repository", {}).get("full_name") == c["repository"]
                  and run["path"] == f".github/workflows/{workflow}"]
    require(candidates, "no successful Athena learning checks push run exists for this exact candidate; release blocked")
    run = max(candidates, key=lambda item: item["id"])
    jobs = api(f"repos/{c['repository']}/actions/runs/{run['id']}/jobs?filter=latest&per_page=100")["jobs"]
    matches = [job for job in jobs if job["name"] == "learning"]
    require(len(matches) == 1 and matches[0]["conclusion"] == "success", "required Athena learning job did not pass")
    job = matches[0]
    steps = {step["name"]: step for step in job["steps"]}
    required = ["Run npm run build", "Run npm test", "Generated curriculum is current",
                "Test exact Pages artifact readiness", "Test isolated read-only storage experiment",
                "Install browser for actual runtime checks", "Verify progress import persistence and recovery in Chromium",
                "Verify native project continuity", "Verify native project browser",
                "Verify native guidance reader and reference exports", "Verify safe browser-only training missions",
                "Test unified public app in Chromium"]
    for name in required:
        require(steps.get(name, {}).get("conclusion") == "success", f"required Athena learning step not passed: {name}")
    return {"workflow": workflow, "run_id": run["id"], "head": run["head_sha"],
            "branch": run["head_branch"], "url": run["html_url"], "job_url": job["html_url"],
            "conclusion": run["conclusion"], "verified_steps": required}


def verify_wiki(c):
    STATE.mkdir(exist_ok=True)
    destination = STATE / "wiki"
    require(not destination.exists(), "wiki verification directory already exists; use a fresh job checkout")
    env = dict(os.environ, GIT_TERMINAL_PROMPT="0")
    subprocess.run(["git", "-c", "credential.helper=", "clone", "--depth", "1",
                    f"https://github.com/{c['repository']}.wiki.git", str(destination)], check=True, env=env, timeout=90)
    actual = (destination / "StorageGuard.md").read_bytes()
    expected = Path("wiki/StorageGuard.md").read_bytes()
    require(actual == expected, "live Wiki StorageGuard page differs from this exact candidate; release blocked")
    home = (destination / "Home.md").read_text(encoding="utf-8")
    public_page = f"https://github.com/{c['repository']}/wiki/StorageGuard"
    link = r"\]\((?:StorageGuard(?:\.md)?|" + re.escape(public_page) + r")(?:#[^)]*)?\)"
    require(re.search(link, home), "live Wiki Home does not link to StorageGuard")
    return {"mode": "live_wiki", "url": public_page,
            "wiki_commit": git("-C", str(destination), "rev-parse", "HEAD"),
            "page_sha256": sha256(actual),
            "readback_evidence": "Fresh public Wiki git clone: StorageGuard.md byte-equals candidate wiki/StorageGuard.md; Home.md contains a Markdown link to StorageGuard."}


def verify_optimization_inputs(assessment):
    assessed = assessment["assessments"]["shrink-anything"]["source_inputs_sha256"]
    require(isinstance(assessed, dict) and assessed, "optimization source-input evidence is missing")
    expected = {PACKAGE / name for name in ("Cargo.toml", "Cargo.lock", "rust-toolchain.toml", ".cargo/config.toml")}
    for directory, suffix in (("src", "*.rs"), ("tests", "*.rs"), ("examples", "*.rs"), ("ci", "*.py")):
        expected.update((PACKAGE / directory).rglob(suffix))
    require(set(assessed) == {path.as_posix() for path in expected},
            "optimization input inventory must cover the entire current runtime, tests, CI helpers and pinned build configuration")
    for source_path, expected_digest in assessed.items():
        source = Path(source_path)
        require(not source.is_absolute() and ".." not in source.parts and source.is_file(), "invalid assessed source path")
        require(sha256(source.read_bytes()) == expected_digest, f"optimization evidence is stale for {source_path}")


def read_optimization_review(c):
    path = PACKAGE / "evidence/optimization-assessment.json"
    raw = path.read_bytes()
    assessment = json.loads(raw)
    require(type(assessment.get("retained_optimization")) is bool,
            "optimization assessment must declare retained_optimization")
    scope = assessment.get("adoption_scope")
    require(isinstance(scope, dict) and scope, "optimization adoption_scope must be a nonempty object")
    qualification = assessment.get("performance_qualification")
    require(isinstance(qualification, str) and qualification.strip(),
            "optimization performance_qualification must be nonempty text")
    limits = assessment.get("limitations", [])
    require(isinstance(limits, list) and all(isinstance(item, str) and item.strip() for item in limits),
            "optimization limitations must be a list of nonempty strings")
    source_url = f"https://github.com/{c['repository']}/blob/{c['head']}"
    return assessment, {
        "assessment_url": f"{source_url}/{path.as_posix()}",
        "assessment_sha256": sha256(raw),
        "adoption_scope": scope,
        "performance_qualification": qualification,
        "limitations": limits,
    }


def optimization_gate(review):
    return {
        "status": "passed",
        "evidence": (
            f"{review['assessment_url']}: this scoped gate records complete output and feature fidelity "
            "in the tested workloads plus the independently reviewed measured gain identified in "
            "optimization_review.adoption_scope. Source/test/helper hashes and native functional "
            "acceptance are independently verified. It does not assert that every performance guard "
            "passed or establish universal performance equivalence. Recorded qualification: "
            + review["performance_qualification"]
        ),
    }


def verify_optimization_receipt(c, receipt):
    assessment, review = read_optimization_review(c)
    require(receipt.get("retained_optimization") is assessment["retained_optimization"],
            "release optimization retention differs from the reviewed assessment")
    require(receipt.get("optimization_review") == review,
            "release optimization qualification or assessment changed after verification")
    limits = receipt.get("limitations")
    require(isinstance(limits, list)
            and all(item in limits for item in [review["performance_qualification"], *review["limitations"]]),
            "release limitations omit the reviewed optimization qualification")
    if assessment["retained_optimization"]:
        require(receipt.get("checks", {}).get("optimization_equivalence") == optimization_gate(review),
                "release optimization gate lost its reviewed scope or qualification")


def verify(c):
    native = verify_native_jobs(c)
    project_workflow = verify_project_workflow(c)
    artifacts = verify_artifacts()
    wiki = verify_wiki(c)
    baseline = git("rev-parse", "HEAD^")
    source_url = f"https://github.com/{c['repository']}/blob/{c['head']}"
    run_url = f"https://github.com/{c['repository']}/actions/runs/{os.environ['GITHUB_RUN_ID']}"
    assessment, optimization = read_optimization_review(c)
    verify_optimization_inputs(assessment)
    core = {}
    for name in ("shrink-anything", "fast-anything", "rust-anything", "google-migrate-to-rust"):
        item = assessment["assessments"][name]
        record = {"status": item["status"],
                  "evidence": f"{source_url}/{PACKAGE}/evidence/optimization-assessment.json: " + item.get("decision", item.get("reason", ""))}
        if item["status"] in ("adopted", "no_safe_win"):
            record.update(tool_version=item["version"], command=item["command"])
        for field in ("source_commit", "mode", "parity_evidence"):
            if field in item:
                record[field] = item[field]
        core[name] = record
    stack = json.loads((PACKAGE / "evidence/stack.json").read_text())
    checks = {
        "project_checks": {"status": "passed", "evidence": f"{run_url}: both native jobs and required formatting, full tests, strict lint, release build and CLI smoke steps independently read back as successful. {project_workflow['url']}: exact-candidate Athena learning build, tests, generated-content freshness and mandatory browser/runtime steps independently verified successful."},
        "workflow_acceptance": {"status": "passed", "evidence": f"{run_url}: Linux and Windows native Rustic init/backup/check/list/restore/retention/configure tests; archive receipts verified, with independent restored hashes and exclusion sentinels."},
        "artifact_integrity": {"status": "passed", "evidence": "Downloaded artifacts from this run: both archive SHA-256 records and bundled binary SHA-256 records verified; one top-level StorageGuard folder; packaged guide/license/docs compared with candidate source; exact hashes in artifacts."},
        "artifact_rollback": {"status": "passed", "evidence": f"{run_url}: native quarantine/restore and no-overwrite regressions passed. On Linux and Windows, checksum-pinned public StorageGuard 0.2.0 rejects active new-format journals before changes and reads compacted receipts. This portable CLI release replaces no installed binary and performs no installer or data migration; permanent deletion is not represented as reversible."},
        "review": {"status": "passed", "evidence": f"{source_url}/{PACKAGE}/docs/VALIDATION.md: source/component and filesystem review record, reconciled with current native CI; no universal absence-of-defects claim."},
        "stack_freshness": {"status": "passed", "evidence": f"{source_url}/{PACKAGE}/evidence/stack.json and {source_url}/{PACKAGE}/docs/BACKUP-RESEARCH.md: dated official-source versions, lockfile resolutions and selected current Rustic release.", "holds": stack["older_version_holds"]},
        "risk_specific": {"status": "passed", "evidence": f"{run_url}: both supported native environments run adversarial filesystem identities/links/approval/lease/rollback tests and subprocess containment tests; real native recovery receipt independently checked. This does not establish ACL/ADS fidelity or safety against uncooperative active writers."},
        "documentation_closeout": {"status": "passed", "evidence": "Packaged guide/license/docs checked against candidate; live Wiki page and Home link read back from a fresh clone.",
            "documented_head": c["head"], "coverage_evidence": f"{source_url}/{PACKAGE}/README.md and docs/CLI-TOOLS.md: actual implemented commands, setup, exit codes, backend scope and limitations.",
            "walkthrough_evidence": f"{run_url}: native CLI/configuration regression tests, real Rustic workflow, and packaged binary command-discovery smoke.",
            "simplification_evidence": f"{source_url}/{PACKAGE}/docs/VALIDATION.md: one policy/CLI, optional tool bindings, one reviewed cleanup batch, no assumed user installation paths or implicit maintenance.",
            "publication": wiki},
    }
    if assessment["retained_optimization"]:
        checks["optimization_equivalence"] = optimization_gate(optimization)
    receipt = {"schemaVersion": 6, "head": c["head"], "baseline": baseline, "lane": "high-risk",
               "scope": "StorageGuard native Rust storage/recovery CLI hardening and measured complete-workload optimization; Linux and Windows portable artifacts; no user-machine cleanup, installed deployment or Constellation GUI integration.",
               "hard_blockers": [], "retained_optimization": assessment["retained_optimization"], "core_tools": core,
               "checks": checks, "ci_run": run_url, "native_jobs": native, "project_workflow": project_workflow, "artifacts": artifacts,
               "optimization_review": optimization,
               "limitations": ["Controlled StorageGuard workload measurements do not establish a universal hardware or backup-product speed ranking.",
                   "No full ACL, ADS, EFS, sparse-layout or system-image restoration certification.",
                   "Uncooperative filesystem writers must be quiescent for cleanup; no universal power-loss transaction guarantee.",
                   "No automatic backend pruning, external tool installation, or fleet hook deployment.",
                   optimization["performance_qualification"], *optimization["limitations"]]}
    with RECEIPT.open("x", encoding="utf-8") as output:
        json.dump(receipt, output, indent=2)
        output.write("\n")
    subprocess.run(["python3", "guidance/tools/release_checkout.py", "--receipt", str(RECEIPT), "--head", git("rev-parse", "HEAD")], check=True)
    print(f"Verified native archives, live Wiki commit {wiki['wiki_commit']} and external schema-6 receipt.")


def publish(c):
    require(RECEIPT.is_file(), "verified external receipt is missing")
    receipt = json.loads(RECEIPT.read_text())
    require(receipt["head"] == c["head"], "receipt does not match candidate")
    subprocess.run(["python3", "guidance/tools/release_checkout.py", "--receipt", str(RECEIPT), "--head", git("rev-parse", "HEAD")], check=True)
    verify_optimization_receipt(c, receipt)
    if not eligible(c):
        return
    _, existing_tag = remote_version(c)
    if c["main"] and existing_tag is None:
        # Atomic create refuses a concurrent pre-existing tag. gh --target alone
        # could otherwise reuse a tag created between checking and publishing.
        api(f"repos/{c['repository']}/git/refs", {"ref": f"refs/tags/{c['tag']}", "sha": c["head"]})
    _, tag = remote_version(c)
    verify_tag(c, tag)
    for artifact in receipt["artifacts"]:
        require(sha256((ARTIFACTS / artifact["archive"]).read_bytes()) == artifact["sha256"], "release archive changed after verification")
    assets = []
    for artifact in receipt["artifacts"]:
        assets.extend([str(ARTIFACTS / artifact["archive"]), str(ARTIFACTS / (artifact["archive"] + ".sha256"))])
    assets.append(str(RECEIPT))
    subprocess.run(["gh", "release", "create", c["tag"], *assets, "--repo", c["repository"],
                    "--verify-tag", "--target", c["head"], "--prerelease", "--title", f"StorageGuard {c['version']}",
                    "--notes-file", str(PACKAGE / "docs/RELEASE.md")], check=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("action", choices=("plan", "verify", "publish"))
    action = parser.parse_args().action
    try:
        {"plan": plan, "verify": verify, "publish": publish}[action](context())
    except (OSError, ValueError, KeyError, RuntimeError, subprocess.SubprocessError) as error:
        raise SystemExit(f"Release blocked: {error}") from None


if __name__ == "__main__":
    main()
