#!/usr/bin/env python3
"""Complete-process StorageGuard comparison on explicit task-owned fixtures.

No global cache drops, source mutations or service polling. Each measured command
is a fresh process and must finish successfully with the full expected output.
File-content-cold samples use per-file fsync + POSIX_FADV_DONTNEED; this is advisory
and is reported separately from host/metadata cold start, which is not asserted.
"""
from __future__ import annotations

import argparse
import hashlib
import json
import math
import os
from pathlib import Path
import platform
import random
import shutil
import statistics
import subprocess
import sys
import tempfile
import time


def digest(path: Path) -> str:
    with path.open("rb") as handle:
        return hashlib.file_digest(handle, "sha256").hexdigest()


def quantile(values: list[float], p: float) -> float:
    ordered = sorted(values)
    at = (len(ordered) - 1) * p
    lo, hi = math.floor(at), math.ceil(at)
    return ordered[lo] + (ordered[hi] - ordered[lo]) * (at - lo)


def invoke(command: list[str], cwd: Path) -> dict:
    result = subprocess.run(command, cwd=cwd, capture_output=True, check=True)
    return json.loads(result.stdout)


def prepare(work: Path, baseline: Path) -> tuple[Path, list[Path]]:
    work.mkdir(parents=True, exist_ok=False)
    dev = work / "fixture"
    dev.mkdir()
    policy = dev / ".storageguard.json"
    invoke([str(baseline), "--config", str(policy), "init", "--project", "equivalent-work-fixture", "--dev-root", str(dev)], work)
    data_files: list[Path] = []
    payload = (b"StorageGuard equivalent complete workload\x00\xff" * 4)[:128]
    chunk = hashlib.shake_256(b"storageguard-performance-fixture-v1").digest(1024 * 1024)
    for tree in ("source", "restored"):
        root = dev / tree
        (root / "flat").mkdir(parents=True)
        for i in range(2048):
            path = root / "flat" / f"asset-{i:05}.bin"
            path.write_bytes(payload + i.to_bytes(4, "little"))
            data_files.append(path)
        current = root / "deep"
        current.mkdir()
        for level in range(32):
            for i in range(64):
                path = current / f"asset-{i:03}.bin"
                path.write_bytes(payload + level.to_bytes(4, "little") + i.to_bytes(4, "little"))
                data_files.append(path)
            current = current / "n"
            current.mkdir()
        (root / "large").mkdir()
        for i in range(3):
            path = root / "large" / f"large-{i}.bin"
            with path.open("wb") as handle:
                for _ in range(16):
                    handle.write(chunk)
            data_files.append(path)
        (root / "protected").mkdir()
        path = root / "protected" / "保留-é.txt"
        path.write_text("protected content is retained", encoding="utf-8")
        data_files.append(path)
        (root / "empty").mkdir()
    invoke([str(baseline), "--config", str(policy), "config", "path", "exclusion", "add", "source/protected"], work)
    git = shutil.which("git")
    if git:
        invoke([str(baseline), "--config", str(policy), "tools", "bind", "git", str(Path(git).resolve())], work)
    manifest = {
        "files": [{"path": str(path.relative_to(dev)), "bytes": path.stat().st_size, "sha256": digest(path)} for path in data_files],
        "policy_sha256": digest(policy),
    }
    (work / "fixture-manifest.json").write_text(json.dumps(manifest, indent=2) + "\n")
    return policy, data_files


def file_content_cold(paths: list[Path]) -> dict:
    if not hasattr(os, "posix_fadvise"):
        raise RuntimeError("file-content-cold measurement requires POSIX_FADV_DONTNEED")
    for path in paths:
        with path.open("rb") as handle:
            os.fsync(handle.fileno())
            os.posix_fadvise(handle.fileno(), 0, 0, os.POSIX_FADV_DONTNEED)
    return {"files_advised": len(paths), "method": "fsync+POSIX_FADV_DONTNEED", "whole_host_cache_cold": False}


def measured(command: list[str], cwd: Path, helper: Path) -> tuple[dict, object]:
    with tempfile.TemporaryDirectory(dir=cwd, prefix="sample-") as directory:
        metrics_path = Path(directory) / "usage.json"
        with tempfile.TemporaryFile(dir=cwd) as output, tempfile.TemporaryFile(dir=cwd) as error:
            controller_started = time.perf_counter_ns()
            child = subprocess.run([str(helper), str(metrics_path), *command], cwd=cwd, stdout=output, stderr=error, stdin=subprocess.DEVNULL)
            controller_elapsed = (time.perf_counter_ns() - controller_started) / 1e9
            output.seek(0)
            raw = output.read()
            error.seek(0)
            err = error.read()
        if child.returncode != 0:
            raise RuntimeError(f"measured command failed ({child.returncode}): {command!r}: {err.decode(errors='replace')}")
        metrics = json.loads(metrics_path.read_text())
    value = json.loads(raw)
    return {**metrics, "controller_seconds": controller_elapsed, "stdout_bytes": len(raw), "stdout_sha256": hashlib.sha256(raw).hexdigest()}, value


def equivalent(name: str, value: object, expected: object) -> bool:
    if name == "git-probe":
        # A process receipt legitimately includes wall time and new run identity.
        # The full underlying process result and completion flags must agree.
        left = {key: item for key, item in value.items() if key != "elapsed_ms"}
        right = {key: item for key, item in expected.items() if key != "elapsed_ms"}
        return left == right and value.get("success") is True
    return value == expected


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--baseline", required=True, type=Path)
    parser.add_argument("--candidate", required=True, type=Path)
    parser.add_argument("--work-dir", required=True, type=Path)
    parser.add_argument("--measure-helper", required=True, type=Path)
    parser.add_argument("--output", required=True, type=Path)
    parser.add_argument("--rounds", type=int, default=15)
    parser.add_argument("--cold-rounds", type=int, default=7)
    parser.add_argument("--reuse-fixture", action="store_true")
    args = parser.parse_args()
    if not __debug__:
        parser.error("run without Python optimization so every equivalence assertion is checked")
    if args.rounds < 3 or args.cold_rounds < 1:
        parser.error("at least 3 warm rounds and 1 cold round required")
    baseline, candidate, work = args.baseline.resolve(), args.candidate.resolve(), args.work_dir.resolve()
    helper = args.measure_helper.resolve()
    if args.reuse_fixture:
        manifest = json.loads((work / "fixture-manifest.json").read_text())
        policy = work / "fixture" / ".storageguard.json"
        assert digest(policy) == manifest["policy_sha256"]
        files = [work / "fixture" / entry["path"] for entry in manifest["files"]]
        for path, entry in zip(files, manifest["files"], strict=True):
            assert path.stat().st_size == entry["bytes"] and digest(path) == entry["sha256"]
    else:
        policy, files = prepare(work, baseline)
    workloads = {
        "startup-catalog": ["tools", "list"],
        "flat-metadata-audit": ["audit", "--path", "source/flat"],
        "deep-metadata-audit": ["audit", "--path", "source/deep"],
        "complete-hashed-audit": ["audit", "--path", "source", "--hash"],
        "complete-hashed-audit-to-file": ["audit", "--path", "source", "--hash", "--output", "<NEW_REPORT>"],
        "complete-restore-comparison": ["verify-restore", "--source", "source", "--restored", "restored"],
    }
    if "git" in json.loads(policy.read_text()).get("tools", {}):
        workloads["git-probe"] = ["tools", "run", "git", "probe", "--execute"]
    report = {
        "schema_version": 1,
        "complete": False,
        "platform": platform.platform(),
        "machine": platform.machine(),
        "logical_cpus": os.cpu_count(),
        "affinity_cpus": len(os.sched_getaffinity(0)) if hasattr(os, "sched_getaffinity") else None,
        "baseline": {"path": str(baseline), "sha256": digest(baseline), "bytes": baseline.stat().st_size},
        "candidate": {"path": str(candidate), "sha256": digest(candidate), "bytes": candidate.stat().st_size},
        "fixture_manifest_sha256": digest(work / "fixture-manifest.json"),
        "measurement_helper": {"path": str(helper), "sha256": digest(helper), "method": "Native Rust post-exec parent measures child full spawn-through-exit wall time and exact Linux wait4 resource data; controller wall time also recorded."},
        "warm_rounds": args.rounds,
        "file_content_cold_rounds": args.cold_rounds,
        "cold_scope": "Fresh process every sample. Cold samples fsync and request eviction of fixture file contents only; OS metadata, shared libraries and host cache are not asserted cold. Input block counters are recorded for each command.",
        "quantile_note": "p50/p95/p99 interpolate the recorded finite sample, not a population tail-latency guarantee. Paired bootstrap intervals resample matched AB/BA rounds with fixed seed; they describe measurement-window variability, not all hardware or datasets.",
        "warm_scope": "Repeated ordinary fresh-process runs, after fixture content verification. No separate warm-up or discarded samples. All warm workloads precede file-content cache-eviction workloads to prevent asymmetric first-touch cache state.",
        "full_output_equivalence": True,
        "workloads": {},
    }
    references = {}
    # Complete all ordinary repeated runs before any cache eviction. Otherwise
    # a preceding metadata-only cold test leaves the next baseline's first hash
    # cold while its candidate sees those newly cached bytes. No warm-up or
    # discarded samples are used; every complete output is checked.
    for mode, count in [("warm", args.rounds), ("file_content_cold", args.cold_rounds)]:
        for name, tail in workloads.items():
            if mode == "file_content_cold" and not ("audit" in name or "comparison" in name):
                continue
            groups = {"baseline": [], "candidate": []}
            for index in range(count):
                # Interleaved AB/BA balances drift; no discarded prewarming run.
                order = [("baseline", baseline), ("candidate", candidate)]
                if index % 2:
                    order.reverse()
                for label, executable in order:
                    if mode == "file_content_cold":
                        file_content_cold(files)
                    output_report = None
                    actual_tail = tail
                    if "<NEW_REPORT>" in tail:
                        reports = policy.parent / "reports"
                        reports.mkdir(exist_ok=True)
                        output_report = reports / f"{label}-{mode}-{index}.json"
                        if output_report.exists():
                            raise RuntimeError(f"refusing to overwrite benchmark output: {output_report}")
                        actual_tail = [str(output_report) if item == "<NEW_REPORT>" else item for item in tail]
                    command = [str(executable), "--config", str(policy), *actual_tail]
                    sample, value = measured(command, work, helper)
                    if output_report is not None:
                        assert json.loads(output_report.read_bytes()) == value
                        sample["report_file_bytes"] = output_report.stat().st_size
                        sample["report_file_sha256"] = digest(output_report)
                        output_report.unlink()
                    if name not in references:
                        references[name] = value
                    if not equivalent(name, value, references[name]):
                        report["full_output_equivalence"] = False
                        raise AssertionError(f"complete result differs: {name} {label} {mode}")
                    groups[label].append(sample)
            summary = {}
            for label, samples in groups.items():
                seconds = [sample["seconds"] for sample in samples]
                summary[label] = {
                    "p50_seconds": statistics.median(seconds),
                    "p95_seconds": quantile(seconds, 0.95),
                    "p99_seconds": quantile(seconds, 0.99),
                    "min_seconds": min(seconds),
                    "max_seconds": max(seconds),
                    "median_peak_rss_bytes": statistics.median([sample.get("peak_rss_bytes", 0) for sample in samples]),
                    "median_cpu_seconds": statistics.median([sample.get("user_cpu_seconds", 0) + sample.get("system_cpu_seconds", 0) for sample in samples]),
                }
            summary["median_speedup"] = summary["baseline"]["p50_seconds"] / summary["candidate"]["p50_seconds"]
            ratios = [left["seconds"] / right["seconds"] for left, right in zip(groups["baseline"], groups["candidate"], strict=True)]
            rng = random.Random(20261129)
            resamples = [statistics.median(rng.choices(ratios, k=len(ratios))) for _ in range(10_000)]
            summary["paired_median_speedup"] = statistics.median(ratios)
            summary["paired_speedup_bootstrap_95_percent"] = [quantile(resamples, 0.025), quantile(resamples, 0.975)]
            result = report["workloads"].setdefault(name, {"argv_tail": tail, "measurements": {}})
            result["measurements"][mode] = {"summary": summary, "samples": groups}
            print(json.dumps({"workload": name, "mode": mode, **summary}), flush=True)
            args.output.write_text(json.dumps(report, indent=2) + "\n")
    # Verify no benchmark or invoked command changed the measured source bytes.
    manifest = json.loads((work / "fixture-manifest.json").read_text())
    report["fixture_unchanged"] = digest(policy) == manifest["policy_sha256"] and all(digest(work / "fixture" / entry["path"]) == entry["sha256"] for entry in manifest["files"])
    assert report["fixture_unchanged"]
    report["complete"] = True
    report["completed_process_samples"] = sum(len(samples) for item in report["workloads"].values() for measurement in item["measurements"].values() for samples in measurement["samples"].values())
    args.output.write_text(json.dumps(report, indent=2) + "\n")


if __name__ == "__main__":
    main()
