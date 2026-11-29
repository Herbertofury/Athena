"""Offline regressions for release provenance and archive rejection boundaries."""
import contextlib
import hashlib
import importlib.util
import io
import json
import os
from pathlib import Path
import stat
import tarfile
import tempfile
import unittest
from unittest.mock import patch
import zipfile

spec = importlib.util.spec_from_file_location("storageguard_release", Path(__file__).with_name("release.py"))
release = importlib.util.module_from_spec(spec)
spec.loader.exec_module(release)


@contextlib.contextmanager
def working_directory(path):
    previous = Path.cwd()
    os.chdir(path)
    try:
        yield
    finally:
        os.chdir(previous)


class ArchiveValidation(unittest.TestCase):
    def test_rejects_traversal_absolute_noncanonical_and_wrong_root_names(self):
        for name in ("../StorageGuard/file", "/StorageGuard/file", "StorageGuard/../file",
                     "StorageGuard//file", "StorageGuard/./file", "StorageGuard\\file", "Other/file"):
            with self.subTest(name=name), self.assertRaises(RuntimeError):
                release.validate_member(name)
        self.assertEqual(release.validate_member("StorageGuard/docs/guide.md"), "StorageGuard/docs/guide.md")
        self.assertEqual(release.validate_member("StorageGuard/docs/", True), "StorageGuard/docs")

    def test_rejects_case_aliases_and_symlinks_in_zip(self):
        with tempfile.TemporaryDirectory() as tmp:
            archive_path = Path(tmp) / "fixture.zip"
            with zipfile.ZipFile(archive_path, "w") as archive:
                archive.writestr("StorageGuard/a", b"one")
                archive.writestr("StorageGuard/A", b"two")
            with self.assertRaises(RuntimeError):
                release.archive_files(archive_path)
            with zipfile.ZipFile(archive_path, "w") as archive:
                link = zipfile.ZipInfo("StorageGuard/link")
                link.create_system = 3
                link.external_attr = (stat.S_IFLNK | 0o777) << 16
                archive.writestr(link, "outside")
            with self.assertRaises(RuntimeError):
                release.archive_files(archive_path)

    def test_rejects_tar_links_and_preserves_regular_file_bytes(self):
        with tempfile.TemporaryDirectory() as tmp:
            archive_path = Path(tmp) / "fixture.tar.gz"
            for kind in (tarfile.SYMTYPE, tarfile.LNKTYPE, tarfile.FIFOTYPE):
                with tarfile.open(archive_path, "w:gz") as archive:
                    entry = tarfile.TarInfo("StorageGuard/link")
                    entry.type = kind
                    entry.linkname = "outside"
                    archive.addfile(entry)
                with self.subTest(kind=kind), self.assertRaises(RuntimeError):
                    release.archive_files(archive_path)
            with tarfile.open(archive_path, "w:gz") as archive:
                entry = tarfile.TarInfo("StorageGuard/file")
                entry.size = 4
                archive.addfile(entry, io.BytesIO(b"\x00\xff\n!"))
            self.assertEqual(release.archive_files(archive_path), {"StorageGuard/file": b"\x00\xff\n!"})


class ExactInputProof(unittest.TestCase):
    def test_missing_added_or_changed_source_invalidates_assessment(self):
        with tempfile.TemporaryDirectory() as tmp, working_directory(tmp), patch.object(release, "PACKAGE", Path("package")):
            files = {
                "Cargo.toml": b"manifest", "Cargo.lock": b"lock", "rust-toolchain.toml": b"pin",
                ".cargo/config.toml": b"platform", "src/lib.rs": b"source",
                "tests/contract.rs": b"test", "examples/measure_process.rs": b"measurement",
                "ci/release.py": b"helper", "ci/test_release.py": b"helper test",
            }
            for name, data in files.items():
                path = release.PACKAGE / name
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_bytes(data)
            inputs = {(release.PACKAGE / name).as_posix(): hashlib.sha256(data).hexdigest() for name, data in files.items()}
            assessment = {"assessments": {"shrink-anything": {"source_inputs_sha256": inputs}}}
            release.verify_optimization_inputs(assessment)
            removed = inputs.pop("package/tests/contract.rs")
            with self.assertRaises(RuntimeError):
                release.verify_optimization_inputs(assessment)
            inputs["package/tests/contract.rs"] = removed
            Path("package/src/lib.rs").write_bytes(b"changed after benchmark")
            with self.assertRaises(RuntimeError):
                release.verify_optimization_inputs(assessment)
            Path("package/src/lib.rs").write_bytes(b"source")
            Path("package/src/new_runtime.rs").write_bytes(b"new unassessed code")
            with self.assertRaises(RuntimeError):
                release.verify_optimization_inputs(assessment)


class ArtifactProof(unittest.TestCase):
    def make_candidate(self, root, bad_binary_proof=False, missing_sentinel=False, missing_custom_policy=False):
        package = root / "package"
        artifacts = root / "artifacts"
        package.mkdir()
        artifacts.mkdir()
        (package / "Cargo.toml").write_text('[package]\nversion="0.2.0"\n', encoding="utf-8")
        for name in ("README.md", "LICENSE-MIT", "THIRD-PARTY-NOTICES.txt"):
            (package / name).write_text(f"fixture {name}\n", encoding="utf-8")
        for platform, name, binary in (("linux", "storageguard-Linux-X64.tar.gz", "storageguard"),
                                       ("windows", "storageguard-Windows-X64.zip", "storageguard.exe")):
            body = f"synthetic proof-only {platform}".encode()
            binary_digest = hashlib.sha256(body).hexdigest()
            native = {"platform": platform, "rustic_version": "rustic v0.12.0",
                      "storageguard_version": "storageguard 0.2.0", "storageguard_binary_sha256": binary_digest,
                      "wrong_password_cli_exit_code": 6}
            for field in ("independent_sha256_round_trip", "empty_directory_restored", "cleanup_protected_file_backed_up",
                          "state_credentials_and_policy_excluded", "disposable_root_excluded", "retention_preview_preserved_snapshots",
                          "wrong_password_rejected", "full_repository_read_data_check", "explicit_compression_configuration",
                          "executed_via_cli", "doctor_verified", "nested_state_and_policy_names_preserved",
                          "literal_metacharacter_exclusions_verified", "custom_policy_excluded",
                          "literal_custom_policy_sibling_preserved", "relative_policy_resolved_from_caller_directory",
                          "active_output_files_excluded", "restore_output_overlap_rejected_before_creation"):
                native[field] = True
            if bad_binary_proof:
                native["storageguard_binary_sha256"] = "0" * 64
            if missing_sentinel:
                native["nested_state_and_policy_names_preserved"] = False
            if missing_custom_policy:
                del native["custom_policy_excluded"]
            files = {f"StorageGuard/{filename}": (package / filename).read_bytes()
                     for filename in ("README.md", "LICENSE-MIT", "THIRD-PARTY-NOTICES.txt")}
            files[f"StorageGuard/{binary}"] = body
            files["StorageGuard/storageguard.sha256.json"] = json.dumps({"sha256": binary_digest}).encode()
            files["StorageGuard/rustic-round-trip.json"] = json.dumps(native).encode()
            archive_path = artifacts / name
            if platform == "windows":
                with zipfile.ZipFile(archive_path, "w") as archive:
                    for member, data in files.items():
                        archive.writestr(member, data)
            else:
                with tarfile.open(archive_path, "w:gz") as archive:
                    for member, data in files.items():
                        entry = tarfile.TarInfo(member)
                        entry.size = len(data)
                        archive.addfile(entry, io.BytesIO(data))
            archive_path.with_name(name + ".sha256").write_text(
                f"{hashlib.sha256(archive_path.read_bytes()).hexdigest()}  {name}\n", encoding="ascii")
        return package, artifacts

    def test_requires_exact_cli_binary_recovery_proof_and_sentinels(self):
        for bad_binary, missing_sentinel in ((False, False), (True, False), (False, True)):
            with self.subTest(bad_binary=bad_binary, missing_sentinel=missing_sentinel), tempfile.TemporaryDirectory() as tmp:
                package, artifacts = self.make_candidate(Path(tmp), bad_binary, missing_sentinel)
                with patch.object(release, "PACKAGE", package), patch.object(release, "ARTIFACTS", artifacts):
                    if bad_binary or missing_sentinel:
                        with self.assertRaises(RuntimeError):
                            release.verify_artifacts()
                    else:
                        result = release.verify_artifacts()
                        self.assertEqual([entry["platform"] for entry in result], ["linux", "windows"])

    def test_rejects_archive_tampering_even_with_original_internal_receipt(self):
        with tempfile.TemporaryDirectory() as tmp:
            package, artifacts = self.make_candidate(Path(tmp))
            archive = artifacts / "storageguard-Linux-X64.tar.gz"
            archive.write_bytes(archive.read_bytes() + b"tampered")
            with patch.object(release, "PACKAGE", package), patch.object(release, "ARTIFACTS", artifacts):
                with self.assertRaises(RuntimeError):
                    release.verify_artifacts()

    def test_rejects_native_receipt_without_actual_custom_policy_exclusion(self):
        with tempfile.TemporaryDirectory() as tmp:
            package, artifacts = self.make_candidate(Path(tmp), missing_custom_policy=True)
            with patch.object(release, "PACKAGE", package), patch.object(release, "ARTIFACTS", artifacts):
                with self.assertRaisesRegex(RuntimeError, "custom_policy_excluded"):
                    release.verify_artifacts()


if __name__ == "__main__":
    unittest.main()
