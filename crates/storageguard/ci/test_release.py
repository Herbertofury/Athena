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


    def test_rejects_windows_alias_components_but_keeps_plain_nested_names(self):
        for name in ("StorageGuard/NUL.txt", "StorageGuard/docs/COM¹.log", "StorageGuard/LPT9",
                     "StorageGuard/conin$", "StorageGuard/PRN .md", "StorageGuard/file:stream",
                     "StorageGuard/docs./guide.md", "StorageGuard/docs /guide.md",
                     "StorageGuard/file.", "StorageGuard/file ", "StorageGuard/line\x01name",
                     "StorageGuard/question?.md", "StorageGuard"):
            with self.subTest(name=name), self.assertRaises(RuntimeError):
                release.validate_member(name)
        for name in ("StorageGuard/docs/Guide - café.md", "StorageGuard/docs/conference.md",
                     "StorageGuard/.hidden"):
            self.assertEqual(release.validate_member(name), name)

    def test_rejects_case_aliased_implicit_parents_and_file_directory_conflicts(self):
        with tempfile.TemporaryDirectory() as tmp:
            for archive_kind in ("zip", "tar"):
                path = Path(tmp) / ("fixture.zip" if archive_kind == "zip" else "fixture.tar.gz")

                def write_members(members):
                    if archive_kind == "zip":
                        with zipfile.ZipFile(path, "w") as archive:
                            for name, data in members:
                                archive.writestr(name, b"" if data is None else data)
                    else:
                        with tarfile.open(path, "w:gz") as archive:
                            for name, data in members:
                                entry = tarfile.TarInfo(name)
                                if data is None:
                                    entry.type = tarfile.DIRTYPE
                                    archive.addfile(entry)
                                else:
                                    entry.size = len(data)
                                    archive.addfile(entry, io.BytesIO(data))

                for members in (
                    [("StorageGuard/Docs/a", b"x"), ("StorageGuard/docs/b", b"y")],
                    [("StorageGuard/file", b"x"), ("StorageGuard/file/child", b"y")],
                    [("StorageGuard/Docs/", None), ("StorageGuard/docs/a", b"x")],
                ):
                    for ordered in (members, list(reversed(members))):
                        with self.subTest(archive=archive_kind, members=ordered):
                            write_members(ordered)
                            with self.assertRaisesRegex(RuntimeError, "archive path prefix"):
                                release.archive_files(path)

                # Explicit directory records may follow matching implicit
                # parents; normal nested files remain byte-identical.
                write_members([("StorageGuard/docs/a", b"a"), ("StorageGuard/docs/", None),
                               ("StorageGuard/docs/b", b"b"), ("StorageGuard/", None)])
                self.assertEqual(release.archive_files(path),
                                 {"StorageGuard/docs/a": b"a", "StorageGuard/docs/b": b"b"})

    def test_zip_rejects_special_or_mismatched_unix_types_and_accepts_ordinary_dos(self):
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "fixture.zip"
            for mode, name in ((stat.S_IFIFO, "StorageGuard/fifo"), (stat.S_IFCHR, "StorageGuard/char"),
                               (stat.S_IFBLK, "StorageGuard/block"), (stat.S_IFSOCK, "StorageGuard/socket"),
                               (stat.S_IFDIR, "StorageGuard/not-directory"),
                               (stat.S_IFREG, "StorageGuard/not-file/")):
                with self.subTest(mode=mode, name=name):
                    with zipfile.ZipFile(path, "w") as archive:
                        entry = zipfile.ZipInfo(name)
                        entry.create_system = 3
                        entry.external_attr = (mode | 0o644) << 16
                        archive.writestr(entry, b"x" if not name.endswith("/") else b"")
                    with self.assertRaisesRegex(RuntimeError, "non-regular or mismatched"):
                        release.archive_files(path)
            with zipfile.ZipFile(path, "w") as archive:
                entry = zipfile.ZipInfo("StorageGuard/dos.txt")
                entry.create_system = 0
                entry.external_attr = 0x20
                archive.writestr(entry, b"dos")
                archive.writestr("StorageGuard/regular.txt", b"regular")
            self.assertEqual(release.archive_files(path),
                             {"StorageGuard/dos.txt": b"dos", "StorageGuard/regular.txt": b"regular"})

    def test_zip_rejects_name_truncated_by_parser(self):
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "fixture.zip"
            with zipfile.ZipFile(path, "w") as archive:
                archive.writestr("StorageGuard/aXb", b"x")
            raw = path.read_bytes()
            self.assertEqual(raw.count(b"StorageGuard/aXb"), 2)
            path.write_bytes(raw.replace(b"StorageGuard/aXb", b"StorageGuard/a\x00b"))
            with self.assertRaisesRegex(RuntimeError, "parser altered"):
                release.archive_files(path)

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
    def make_candidate(self, root, bad_binary_proof=False, missing_sentinel=False, missing_custom_policy=False,
                       native_edit=None):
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
                      "wrong_password_cli_exit_code": 6,
                      "whitespace_suffixes_tested": 25 if platform == "linux" else 19,
                      "corrupt_pack_check_child_exit_code": 1,
                      "corrupt_pack_restore_child_exit_code": None if platform == "linux" else 1}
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
                native[field] = True
            if bad_binary_proof:
                native["storageguard_binary_sha256"] = "0" * 64
            if missing_sentinel:
                native["nested_state_and_policy_names_preserved"] = False
            if missing_custom_policy:
                del native["custom_policy_excluded"]
            if native_edit is not None:
                native_edit(native, platform)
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

    def test_each_platform_requires_complete_whitespace_and_corruption_proof(self):
        fields = ("literal_whitespace_exclusions_verified", "corrupt_pack_check_failure_reported",
                  "corrupt_pack_restore_failure_reported", "corrupt_pack_source_and_prior_restore_preserved",
                  "corrupt_pack_reverted_fixture_retry_verified")
        for platform in ("linux", "windows"):
            for field in fields:
                for missing in (False, True):
                    def edit(native, native_platform):
                        if native_platform == platform:
                            if missing:
                                del native[field]
                            else:
                                native[field] = False

                    with self.subTest(platform=platform, field=field, missing=missing), tempfile.TemporaryDirectory() as tmp:
                        package, artifacts = self.make_candidate(Path(tmp), native_edit=edit)
                        with patch.object(release, "PACKAGE", package), patch.object(release, "ARTIFACTS", artifacts):
                            with self.assertRaisesRegex(RuntimeError, field):
                                release.verify_artifacts()

    def test_each_platform_requires_its_full_whitespace_suffix_set(self):
        for platform in ("linux", "windows"):
            expected = 25 if platform == "linux" else 19
            for value in (None, 0, expected - 1, float(expected), str(expected), True):
                def edit(native, native_platform):
                    if native_platform == platform:
                        if value is None:
                            del native["whitespace_suffixes_tested"]
                        else:
                            native["whitespace_suffixes_tested"] = value

                with self.subTest(platform=platform, value=value), tempfile.TemporaryDirectory() as tmp:
                    package, artifacts = self.make_candidate(Path(tmp), native_edit=edit)
                    with patch.object(release, "PACKAGE", package), patch.object(release, "ARTIFACTS", artifacts):
                        with self.assertRaisesRegex(RuntimeError, "whitespace_suffixes_tested"):
                            release.verify_artifacts()

    def test_each_platform_rejects_missing_successful_or_invalid_corruption_exit_codes(self):
        for platform in ("linux", "windows"):
            for field in ("corrupt_pack_check_child_exit_code", "corrupt_pack_restore_child_exit_code"):
                for value in (0, True, False, "1", 1.0, "missing"):
                    def edit(native, native_platform):
                        if native_platform == platform:
                            if value == "missing":
                                del native[field]
                            else:
                                native[field] = value

                    with self.subTest(platform=platform, field=field, value=value), tempfile.TemporaryDirectory() as tmp:
                        package, artifacts = self.make_candidate(Path(tmp), native_edit=edit)
                        with patch.object(release, "PACKAGE", package), patch.object(release, "ARTIFACTS", artifacts):
                            with self.assertRaisesRegex(RuntimeError, field):
                                release.verify_artifacts()


class NativeJobProof(unittest.TestCase):
    def test_both_platforms_require_previous_published_cli_acceptance(self):
        required = ["Formatting", "Release proof tests", "Functional and adversarial tests", "Strict compiler lint",
                    "Fetch checksum-pinned StorageGuard 0.2.0 for native compatibility proof",
                    "Previous published CLI rejects active journals and reads compact receipts",
                    "Native Rustic backup, full-data check, and independent restore comparison",
                    "Build portable CLI", "Package a single portable folder", "Retain exact candidate binary and guide"]
        candidate = {"repository": "owner/repository", "head": "a" * 40}

        def jobs_without(platform=None, omitted=None):
            return {"jobs": [
                {"name": f"native ({runner})", "conclusion": "success", "id": index,
                 "html_url": f"https://example.invalid/jobs/{index}",
                 "steps": [{"name": name, "conclusion": "success"}
                           for name in required + [f"CLI smoke ({native_platform})"]
                           if not (native_platform == platform and name == omitted)]}
                for index, (runner, native_platform) in enumerate(
                    (("ubuntu-latest", "Linux"), ("windows-latest", "Windows")), start=1)
            ]}

        with patch.dict(os.environ, {"GITHUB_RUN_ID": "123"}):
            with patch.object(release, "api", side_effect=[{"head_sha": candidate["head"]}, jobs_without()]):
                self.assertEqual(len(release.verify_native_jobs(candidate)), 2)
            for platform in ("Linux", "Windows"):
                for step in required[4:6]:
                    with self.subTest(platform=platform, step=step):
                        with patch.object(release, "api", side_effect=[{"head_sha": candidate["head"]},
                                                                     jobs_without(platform, step)]):
                            with self.assertRaisesRegex(RuntimeError, "required native step not passed"):
                                release.verify_native_jobs(candidate)


class OptimizationQualificationProof(unittest.TestCase):
    @contextlib.contextmanager
    def candidate(self):
        with tempfile.TemporaryDirectory() as tmp, working_directory(tmp):
            package = Path("package")
            (package / "evidence").mkdir(parents=True)
            artifacts = Path("artifacts")
            artifacts.mkdir()
            assessment_path = package / "evidence/optimization-assessment.json"
            assessment = {
                "retained_optimization": True,
                "adoption_scope": {
                    "complete_output_and_feature_fidelity": "verified_in_recorded_workloads",
                    "measured_large_delete_gain": "verified",
                    "cold_wall_cpu_cost": "uncertain",
                    "all_performance_guards_passed": False,
                    "universal_performance_claim": False,
                    "smaller_executable": False,
                    "binary_growth_bytes": 77336,
                },
                "performance_qualification": "Cold costs remain uncertain; prior adverse guards remain. The binary is larger.",
                "limitations": ["Recorded cohorts and executable identities remain separate."],
                "assessments": {
                    name: {"status": "no_safe_win", "decision": "fixture assessment", "version": "fixture", "command": "fixture scan"}
                    for name in ("shrink-anything", "fast-anything", "rust-anything", "google-migrate-to-rust")
                },
            }
            assessment["assessments"]["shrink-anything"]["status"] = "adopted"
            assessment["assessments"]["google-migrate-to-rust"] = {
                "status": "not_applicable", "reason": "Fixture is already native Rust."}
            assessment_path.write_text(json.dumps(assessment) + "\n", encoding="utf-8")
            (package / "evidence/stack.json").write_text('{"older_version_holds": []}', encoding="utf-8")
            candidate = {"repository": "owner/repository", "head": "a" * 40}
            receipt_path = artifacts / "storageguard-release-receipt.json"
            with patch.multiple(release, PACKAGE=package, ARTIFACTS=artifacts, RECEIPT=receipt_path), \
                    patch.dict(os.environ, {"GITHUB_RUN_ID": "123"}), \
                    patch.object(release, "git", side_effect=lambda *args: "b" * 40 if args == ("rev-parse", "HEAD^") else candidate["head"]), \
                    patch.object(release, "verify_native_jobs", return_value=[]), \
                    patch.object(release, "verify_project_workflow", return_value={"url": "https://example.invalid/app"}), \
                    patch.object(release, "verify_artifacts", return_value=[]), \
                    patch.object(release, "verify_wiki", return_value={"wiki_commit": "c" * 40}), \
                    patch.object(release, "verify_optimization_inputs"), \
                    patch.object(release.subprocess, "run"), \
                    contextlib.redirect_stdout(io.StringIO()):
                yield candidate, assessment, assessment_path, receipt_path

    def test_generated_external_receipt_keeps_exact_scope_costs_and_assessment_hash(self):
        with self.candidate() as (candidate, assessment, path, receipt_path):
            release.verify(candidate)
            receipt = json.loads(receipt_path.read_text(encoding="utf-8"))
            review = receipt["optimization_review"]
            self.assertTrue(receipt["retained_optimization"])
            self.assertEqual(review["assessment_sha256"], hashlib.sha256(path.read_bytes()).hexdigest())
            self.assertEqual(review["adoption_scope"], assessment["adoption_scope"])
            self.assertEqual(review["performance_qualification"], assessment["performance_qualification"])
            self.assertEqual(review["limitations"], assessment["limitations"])
            self.assertIn(candidate["head"], review["assessment_url"])
            self.assertFalse(review["adoption_scope"]["all_performance_guards_passed"])
            self.assertEqual(review["adoption_scope"]["binary_growth_bytes"], 77336)
            for limitation in [assessment["performance_qualification"], *assessment["limitations"]]:
                self.assertIn(limitation, receipt["limitations"])
            gate = receipt["checks"]["optimization_equivalence"]
            self.assertEqual(gate["status"], "passed")
            self.assertIn("does not assert that every performance guard passed", gate["evidence"])
            self.assertIn(assessment["performance_qualification"], gate["evidence"])
            self.assertNotIn("exact released baseline", gate["evidence"])

    def test_missing_or_invalid_qualification_is_rejected(self):
        for field, values in (
            ("retained_optimization", (None, "true", 1)),
            ("adoption_scope", (None, {}, [], "verified")),
            ("performance_qualification", (None, "", "  ", False, [])),
            ("limitations", (None, "none", [""], [False])),
        ):
            for value in values:
                with self.subTest(field=field, value=value), self.candidate() as (candidate, assessment, path, _):
                    assessment[field] = value
                    path.write_text(json.dumps(assessment), encoding="utf-8")
                    with self.assertRaisesRegex(RuntimeError, "optimization"):
                        release.read_optimization_review(candidate)
        for field in ("adoption_scope", "performance_qualification"):
            with self.subTest(missing=field), self.candidate() as (candidate, assessment, path, _):
                del assessment[field]
                path.write_text(json.dumps(assessment), encoding="utf-8")
                with self.assertRaisesRegex(RuntimeError, "optimization"):
                    release.read_optimization_review(candidate)

    def test_publish_rejects_changed_assessment_or_lost_receipt_qualification_before_publication(self):
        cases = ("assessment_bytes", "assessment_qualification", "missing_review", "scope",
                 "qualification", "qualification_limit", "assessment_limit", "gate", "retention")
        for case in cases:
            with self.subTest(case=case), self.candidate() as (candidate, assessment, path, receipt_path):
                release.verify(candidate)
                receipt = json.loads(receipt_path.read_text(encoding="utf-8"))
                if case == "assessment_bytes":
                    path.write_bytes(path.read_bytes() + b"\n")
                elif case == "assessment_qualification":
                    assessment["performance_qualification"] = "A different qualification needs a new review."
                    path.write_text(json.dumps(assessment), encoding="utf-8")
                elif case == "missing_review":
                    del receipt["optimization_review"]
                elif case == "scope":
                    receipt["optimization_review"]["adoption_scope"]["universal_performance_claim"] = True
                elif case == "qualification":
                    receipt["optimization_review"]["performance_qualification"] = "All workloads are faster."
                elif case == "qualification_limit":
                    receipt["limitations"].remove(assessment["performance_qualification"])
                elif case == "assessment_limit":
                    receipt["limitations"].remove(assessment["limitations"][0])
                elif case == "gate":
                    receipt["checks"]["optimization_equivalence"]["evidence"] = "Every performance guard passed."
                elif case == "retention":
                    receipt["retained_optimization"] = False
                receipt_path.write_text(json.dumps(receipt), encoding="utf-8")
                with patch.object(release, "eligible") as eligible:
                    with self.assertRaisesRegex(RuntimeError, "optimization"):
                        release.publish(candidate)
                    eligible.assert_not_called()

    def test_unchanged_qualified_receipt_reaches_immutable_version_check(self):
        with self.candidate() as (candidate, _, _, _):
            release.verify(candidate)
            with patch.object(release, "eligible", return_value=False) as eligible:
                release.publish(candidate)
                eligible.assert_called_once_with(candidate)


if __name__ == "__main__":
    unittest.main()
