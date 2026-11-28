"""Verify the shipped executable's synthetic-only chat selection contract."""
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile


def verify(package):
    package = Path(package).resolve(strict=True)
    receipt = json.loads((package / "native-package.json").read_text(encoding="utf-8"))
    name = "atlas-lab.exe" if os.name == "nt" else "atlas-lab"
    if receipt["engine"] != name:
        raise ValueError("Unexpected packaged engine name")
    engine = package / name
    records = [row for row in receipt["files"] if row["path"] == name]
    if len(records) != 1 or engine.is_symlink() or not engine.is_file():
        raise ValueError("Missing or ambiguous packaged engine record")
    record = records[0]
    with engine.open("rb") as stream:
        actual_digest = hashlib.file_digest(stream, "sha256").hexdigest()
    if engine.stat().st_size != record["bytes"] or actual_digest != record["sha256"]:
        raise ValueError("Packaged engine differs from its receipt")

    verify_fixture(engine, "verify-constellation-chat-selection", {
        "evidence": "synthetic-local-only",
        "exact_source_and_chat": True,
        "unavailable_is_not_empty": True,
        "stale_selection_refused": True,
        "provider_or_local_client_ingress_tested": False,
    })
    verify_fixture(engine, "verify-constellation-codex-projection", {
        "evidence": "synthetic-local-only",
        "scoped_index_filters": True,
        "cursor_binds_source": True,
        "same_connection_replies_correlated": True,
        "exact_id_selected": True,
        "transport_or_account_tested": False,
    })

    verify_fixture(engine, "verify-constellation-codex-stdio", {
        "evidence": "synthetic-child-stdio-only",
        "scoped_paginated_metadata": True,
        "missing_account_is_unavailable": True,
        "deadlines_and_frame_bounds": True,
        "notifications_distinguished_from_requests": True,
        "late_reply_refused": True,
        "exact_selected_thread_read": True,
        "turns_and_noncorrelated_read_refused": True,
        "read_revalidates_snapshot_and_connection": True,
        "child_exit_and_cleanup_verified": True,
        "live_codex_account_or_device_tested": False,
    })


def verify_fixture(engine, entry, expected):
    command = [str(engine), entry]
    marker = "private-fixture-argument-not-to-echo"
    with tempfile.TemporaryDirectory(prefix="athena-chat-selection-") as work:
        accepted = subprocess.run(command, cwd=work, capture_output=True, timeout=15)
        if accepted.returncode != 0 or accepted.stderr:
            raise AssertionError("Packaged chat selection proof did not succeed cleanly")
        report = json.loads(accepted.stdout)
        if set(report) != set(expected) or any(
            type(report[key]) is not type(value) or report[key] != value
            for key, value in expected.items()
        ):
            raise AssertionError("Packaged proof mislabeled its scope or result")
        rejected = subprocess.run([*command, marker], cwd=work, capture_output=True, timeout=15)
        if rejected.returncode == 0 or rejected.stdout or marker.encode() in rejected.stderr:
            raise AssertionError("Synthetic entry accepted or echoed an extra argument")
        if any(Path(work).iterdir()):
            raise AssertionError("Synthetic entry wrote to its working directory")


if __name__ == "__main__":
    if len(sys.argv) != 2:
        raise SystemExit("usage: test_constellation_chat_selection_package.py EXTRACTED_PACKAGE")
    verify(sys.argv[1])
    print("PASS: packaged synthetic Constellation exact-chat, Codex projection and stdio proofs; no provider or device acceptance.")
