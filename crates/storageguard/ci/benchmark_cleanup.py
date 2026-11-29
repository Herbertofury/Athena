#!/usr/bin/env python3
"""Measure complete, explicitly authorized synthetic cleanup/recovery workflows.

Creates only a fresh named task directory. Each sample plans the same disposable
files, then either quarantines/restores the exact approved batch or deletes only
those generated files. Every staged/restored byte or deleted-file absence is
checked, together with complete output membership and protected sentinels.
No existing user data, backup repository, global cache or background task is used.
"""
from __future__ import annotations

import argparse
import hashlib
import json
import os
from pathlib import Path
import platform
import random
import statistics
import time

from benchmark import digest, invoke, measured, quantile


def payload_for(index: int) -> bytes:
    return hashlib.shake_256(f"cleanup-fixture-v1-{index}".encode()).digest(4096 + index % 97)


def prepare(dev: Path, executable: Path, count: int) -> dict:
    dev.mkdir(parents=True, exist_ok=False)
    (dev / "output" / "empty").mkdir(parents=True)
    (dev / "output" / "protected").mkdir()
    (dev / "evidence").mkdir()
    expected = {}
    for index in range(count):
        relative = f"output/group-{index // 25:03d}/asset-{index:05d}.bin"
        path = dev / relative
        path.parent.mkdir(exist_ok=True)
        payload = payload_for(index)
        with path.open("xb") as handle:
            handle.write(payload)
        expected[relative] = {"bytes": len(payload), "sha256": hashlib.sha256(payload).hexdigest()}
    protected = dev / "output" / "protected" / "keep-保留.txt"
    protected.write_bytes(b"protected unique bytes must remain unchanged")
    sentinel = dev / "keep.txt"
    sentinel.write_bytes(b"unselected source must remain unchanged")
    policy = dev / ".storageguard.json"
    prefix = [str(executable), "--config", str(policy)]
    invoke(prefix + ["init", "--project", "cleanup-equivalent-work", "--dev-root", str(dev)], dev)
    invoke(prefix + ["config", "path", "disposable", "add", "output"], dev)
    invoke(prefix + ["config", "path", "exclusion", "add", "output/protected"], dev)
    return {
        "dev": dev,
        "policy": policy,
        "policy_sha256": digest(policy),
        "expected": expected,
        "protected": {str(path.relative_to(dev)): digest(path) for path in [protected, sentinel]},
        "directories": {str(path.relative_to(dev)) for path in (dev / "output").rglob("*") if path.is_dir()},
    }


def verify_protected(fixture: dict) -> None:
    for relative, sha256 in fixture["protected"].items():
        assert digest(fixture["dev"] / relative) == sha256, f"protected data changed: {relative}"
    assert digest(fixture["policy"]) == fixture["policy_sha256"], "policy changed"


def verify_output_membership(fixture: dict, include_disposable: bool) -> None:
    dev = fixture["dev"]
    expected_files = {path for path in fixture["protected"] if path.startswith("output/")}
    if include_disposable:
        expected_files |= set(fixture["expected"])
    paths = list((dev / "output").rglob("*"))
    assert all(not path.is_symlink() and (path.is_file() or path.is_dir()) for path in paths)
    actual_files = {str(path.relative_to(dev)) for path in paths if path.is_file()}
    actual_directories = {str(path.relative_to(dev)) for path in paths if path.is_dir()}
    assert actual_files == expected_files and actual_directories == fixture["directories"]


def regenerate_deleted_fixture(fixture: dict) -> None:
    """Recreate only known generated files, outside the measured command interval."""
    verify_output_membership(fixture, include_disposable=False)
    verify_protected(fixture)
    for index, (relative, expected) in enumerate(fixture["expected"].items()):
        payload = payload_for(index)
        assert len(payload) == expected["bytes"] and hashlib.sha256(payload).hexdigest() == expected["sha256"]
        with (fixture["dev"] / relative).open("xb") as handle:
            handle.write(payload)
    verify_output_membership(fixture, include_disposable=True)


def sample(executable: Path, fixture: dict, helper: Path, work: Path, index: int) -> dict:
    dev, policy = fixture["dev"], fixture["policy"]
    expected = fixture["expected"]
    prefix = [str(executable), "--config", str(policy)]
    plan_path = dev / "evidence" / f"plan-{index:03d}.json"
    started = time.perf_counter()
    plan_metrics, plan = measured(prefix + [
        "plan", "--path", "output", "--action", "quarantine",
        "--owner", "storageguard-benchmark", "--reason", "Task-owned reproducible synthetic files",
        "--output", str(plan_path), "--max-entries", str(len(expected) * 2 + 20),
    ], work, helper)
    assert json.loads(plan_path.read_bytes()) == plan
    planned = {entry["path"] for entry in plan["payload"]["entries"] if entry["snapshot"]["kind"] == "file"}
    assert planned == set(expected)
    assert len(plan["payload"]["skipped"]) == 1
    apply_metrics, journal = measured(prefix + [
        "apply", "--plan", str(plan_path), "--approve", plan["id"],
        "--approval-reference", "Owner-authorized disposable synthetic benchmark; complete byte verification",
    ], work, helper)
    assert journal["status"] == "quarantined" and len(journal["entries"]) == len(expected)
    assert journal["actual_reclaimed_bytes"] is None
    for entry in journal["entries"]:
        assert not (dev / entry["source"]).exists()
        assert digest(dev / entry["staged"]) == expected[entry["source"]]["sha256"]
    verify_protected(fixture)
    receipt = dev / ".storageguard" / "receipts" / f"{plan['id']}.json"
    assert json.loads(receipt.read_bytes()) == journal
    quarantine_receipt_bytes = receipt.stat().st_size
    restore_metrics, restored = measured(prefix + ["restore", "--receipt", str(receipt)], work, helper)
    assert restored["status"] == "restored"
    assert all(entry["state"] == "restored" for entry in restored["entries"])
    assert json.loads(receipt.read_bytes()) == restored
    verify_output_membership(fixture, include_disposable=True)
    for relative, entry in expected.items():
        assert (dev / relative).stat().st_size == entry["bytes"]
        assert digest(dev / relative) == entry["sha256"]
    verify_protected(fixture)
    stages = {"plan": plan_metrics, "quarantine": apply_metrics, "restore": restore_metrics}
    return {
        "index": index,
        "workflow_controller_seconds": time.perf_counter() - started,
        "tool_seconds": sum(item["seconds"] for item in stages.values()),
        "cpu_seconds": sum(item["user_cpu_seconds"] + item["system_cpu_seconds"] for item in stages.values()),
        "peak_child_rss_bytes": max(item["peak_rss_bytes"] for item in stages.values()),
        "input_blocks": sum(item["input_blocks"] for item in stages.values()),
        "output_blocks": sum(item["output_blocks"] for item in stages.values()),
        "planned_regular_files": len(planned),
        "quarantine_receipt_bytes": quarantine_receipt_bytes,
        "restored_receipt_bytes": receipt.stat().st_size,
        "staged_bytes_equal": True,
        "restored_full_tree_equal": True,
        "protected_bytes_unchanged": True,
        "stages": stages,
    }


def delete_sample(executable: Path, fixture: dict, helper: Path, work: Path, index: int) -> dict:
    dev, policy = fixture["dev"], fixture["policy"]
    expected = fixture["expected"]
    prefix = [str(executable), "--config", str(policy)]
    plan_path = dev / "evidence" / f"delete-plan-{index:03d}.json"
    started = time.perf_counter()
    plan_metrics, plan = measured(prefix + [
        "plan", "--path", "output", "--action", "delete",
        "--owner", "storageguard-benchmark", "--reason", "Task-owned reproducible synthetic files",
        "--output", str(plan_path), "--max-entries", str(len(expected) * 2 + 20),
    ], work, helper)
    assert json.loads(plan_path.read_bytes()) == plan
    planned = {entry["path"]: entry["snapshot"] for entry in plan["payload"]["entries"] if entry["snapshot"]["kind"] == "file"}
    assert set(planned) == set(expected) and len(plan["payload"]["skipped"]) == 1
    for relative, snapshot in planned.items():
        assert snapshot["sha256"] == expected[relative]["sha256"] and snapshot["len"] == expected[relative]["bytes"]
    apply_metrics, journal = measured(prefix + [
        "apply", "--plan", str(plan_path), "--approve", plan["id"],
        "--approval-reference", "Owner-authorized deletion of regenerated synthetic benchmark files only",
    ], work, helper)
    assert journal["status"] == "deleted" and journal["action"] == "delete"
    assert journal["actual_reclaimed_bytes"] is None and journal["error"] is None
    assert len(journal["entries"]) == len(expected)
    assert {entry["source"] for entry in journal["entries"]} == set(expected)
    for entry in journal["entries"]:
        assert entry["state"] == "deleted"
        assert not os.path.lexists(dev / entry["source"]) and not os.path.lexists(dev / entry["staged"])
        assert entry["expected"]["sha256"] == expected[entry["source"]]["sha256"]
        assert entry["staged_snapshot"]["sha256"] == entry["expected"]["sha256"]
    verify_output_membership(fixture, include_disposable=False)
    verify_protected(fixture)
    receipt = dev / ".storageguard" / "receipts" / f"{plan['id']}.json"
    assert json.loads(receipt.read_bytes()) == journal
    stages = {"plan": plan_metrics, "delete": apply_metrics}
    return {
        "index": index,
        "workflow_controller_seconds": time.perf_counter() - started,
        "tool_seconds": sum(item["seconds"] for item in stages.values()),
        "cpu_seconds": sum(item["user_cpu_seconds"] + item["system_cpu_seconds"] for item in stages.values()),
        "peak_child_rss_bytes": max(item["peak_rss_bytes"] for item in stages.values()),
        "input_blocks": sum(item["input_blocks"] for item in stages.values()),
        "output_blocks": sum(item["output_blocks"] for item in stages.values()),
        "planned_regular_files": len(planned),
        "deleted_receipt_bytes": receipt.stat().st_size,
        "deleted_files_absent_from_source_and_staging": True,
        "retained_directory_membership_equal": True,
        "protected_bytes_unchanged": True,
        "persisted_receipt_matches_full_cli_output": True,
        "stages": stages,
    }


def summarize(samples: list[dict]) -> dict:
    result = {}
    keys = ["tool_seconds", "workflow_controller_seconds", "cpu_seconds", "peak_child_rss_bytes", "input_blocks", "output_blocks"]
    keys.extend(key for key in samples[0] if key.endswith("_receipt_bytes"))
    for key in keys:
        values = [sample[key] for sample in samples]
        result[key] = {"p50": statistics.median(values), "p95": quantile(values, 0.95), "p99": quantile(values, 0.99), "min": min(values), "max": max(values)}
    for stage in samples[0]["stages"]:
        values = [sample["stages"][stage]["seconds"] for sample in samples]
        result[f"{stage}_seconds"] = {"p50": statistics.median(values), "p95": quantile(values, 0.95), "p99": quantile(values, 0.99)}
    return result


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    if not __debug__:
        parser.error("benchmark parity checks require Python assertions enabled (do not use -O)")
    parser.add_argument("--baseline", required=True, type=Path)
    parser.add_argument("--candidate", required=True, type=Path)
    parser.add_argument("--measure-helper", required=True, type=Path)
    parser.add_argument("--work-dir", required=True, type=Path)
    parser.add_argument("--output", required=True, type=Path)
    parser.add_argument("--rounds", type=int, default=11)
    parser.add_argument("--workflows", choices=["all", "quarantine", "delete"], default="all")
    args = parser.parse_args()
    if args.rounds < 3:
        parser.error("at least three interleaved rounds are required")
    baseline, candidate, helper, work = [path.resolve() for path in [args.baseline, args.candidate, args.measure_helper, args.work_dir]]
    if args.output.exists():
        parser.error("output must be a new file")
    work.mkdir(parents=True, exist_ok=False)
    report = {
        "schema_version": 1,
        "complete": False,
        "platform": platform.platform(),
        "machine": platform.machine(),
        "logical_cpus": os.cpu_count(),
        "baseline": {"sha256": digest(baseline), "bytes": baseline.stat().st_size},
        "candidate": {"sha256": digest(candidate), "bytes": candidate.stat().st_size},
        "measure_helper_sha256": digest(helper),
        "benchmark_driver_sha256": digest(Path(__file__).resolve()),
        "rounds": args.rounds,
        "method": "Fresh tool processes, interleaved AB/BA rounds, native wait4 child resource measurements. Controller workflow includes full JSON/receipt validation and all staged/restored content hashes or deleted-file absence. No discarded warm-up samples or cache manipulation. Source/state fixtures persist equally for both variants. Delete fixtures regenerate only previously verified-absent synthetic files from deterministic bytes outside measurement, with no backup dependency.",
        "limits": "Synthetic Linux small-file cleanup. Filesystem cache is uncontrolled and no physical-disk-cold or Windows speed claim is made. Quantiles describe this finite sample; bootstrap intervals reflect matched round variability, not every machine/workload. Full-journal writes remain O(n^2); reversible checkpoints are batched but every irreversible deletion retains its checkpoint.",
        "workloads": {},
    }
    workflows = ["quarantine", "delete"] if args.workflows == "all" else [args.workflows]
    for workflow, count in [(workflow, count) for workflow in workflows for count in [50, 200]]:
        fixtures = {label: prepare(work / f"{workflow}-files-{count:03d}" / label, baseline, count) for label in ["baseline", "candidate"]}
        assert fixtures["baseline"]["expected"] == fixtures["candidate"]["expected"]
        groups = {"baseline": [], "candidate": []}
        for index in range(args.rounds):
            order = [("baseline", baseline), ("candidate", candidate)]
            if index % 2:
                order.reverse()
            for label, executable in order:
                if workflow == "delete" and index:
                    regenerate_deleted_fixture(fixtures[label])
                run_sample = sample if workflow == "quarantine" else delete_sample
                groups[label].append(run_sample(executable, fixtures[label], helper, work, index))
        summary = {label: summarize(samples) for label, samples in groups.items()}
        ratios = [left["tool_seconds"] / right["tool_seconds"] for left, right in zip(groups["baseline"], groups["candidate"], strict=True)]
        rng = random.Random(20261129)
        resamples = [statistics.median(rng.choices(ratios, k=len(ratios))) for _ in range(10_000)]
        summary["paired_tool_speedup_median"] = statistics.median(ratios)
        summary["paired_speedup_bootstrap_95_percent"] = [quantile(resamples, 0.025), quantile(resamples, 0.975)]
        name = f"plan-quarantine-restore-{count}-files" if workflow == "quarantine" else f"plan-delete-{count}-files"
        report["workloads"][name] = {
            "regular_disposable_files": count,
            "logical_disposable_bytes": sum(entry["bytes"] for entry in fixtures["baseline"]["expected"].values()),
            "fixture_manifest_sha256": hashlib.sha256(json.dumps(fixtures["baseline"]["expected"], sort_keys=True, separators=(",", ":")).encode()).hexdigest(),
            "protected_sentinels": 2,
            "all_parity_checks_passed": True,
            "samples": groups,
            "summary": summary,
        }
        print(json.dumps({"workload": name, "paired_tool_speedup_median": summary["paired_tool_speedup_median"], "paired_speedup_bootstrap_95_percent": summary["paired_speedup_bootstrap_95_percent"]}), flush=True)
    assert digest(baseline) == report["baseline"]["sha256"] and digest(candidate) == report["candidate"]["sha256"]
    report["complete"] = True
    report["completed_workflow_samples"] = sum(len(samples) for item in report["workloads"].values() for samples in item["samples"].values())
    report["completed_process_samples"] = sum(len(sample["stages"]) for item in report["workloads"].values() for samples in item["samples"].values() for sample in samples)
    with args.output.open("x", encoding="utf-8") as handle:
        json.dump(report, handle, indent=2)
        handle.write("\n")
    print(json.dumps({"output": str(args.output), "workloads": {name: value["summary"]["paired_tool_speedup_median"] for name, value in report["workloads"].items()}}))


if __name__ == "__main__":
    main()
