# Recovery backends, compression, and CLI research

Initial CLI/release review: **2026-11-29**. Targeted 0.3.0 exclusion and damaged-pack review: **2026-11-30**. Official documentation, source, GitHub release APIs and the downloaded executable establish **Rustic 0.12.0** as the selected tested release. Search indexes initially returned an older version. Version observations are dated evidence, not an automatic updater.

## Selected implementation

**Rustic is the owner's selected default.** StorageGuard invokes its real native CLI. It does not replace Rustic with Restic because of an experimental-platform label. An observed defect should be reproduced, diagnosed, repaired when feasible, and tested again. Restic remains an explicitly selected alternative; there is no silent fallback or automatic repository migration.

The current adapter implements initialization, explicit Rustic compression configuration, backup creation, snapshot listing, full repository data checking, exact-snapshot restoration into a fresh destination, and retention preview. Every operation is available through StorageGuard's CLI. Without `--execute`, it returns the reviewed command specification; execution returns a JSON result envelope. In 0.3.0, a preview also accepts, validates and displays requested `--stdout-file`/`--stderr-file` destinations without creating them. Captured upstream JSON/JSONL is text in `stdout`, with completeness and truncation reported by the envelope; text-only commands remain text. Use explicit output files when complete large output is needed. This is command-specific structured coverage, not a claim that every upstream command emits JSON.

### Evaluated options

| Tool | Observed stable release | Role and actual adapter status | License / official links |
|---|---|---|---|
| Rustic | [0.12.0, November 17](https://github.com/rustic-rs/rustic/releases/tag/v0.12.0) | Default; implemented recovery operations and real generated-data round trip. Native Windows release available; Windows acceptance is recorded separately from Linux acceptance. | MIT OR Apache-2.0; [source](https://github.com/rustic-rs/rustic), [manual](https://rustic.cli.rs/docs/), [downloads](https://github.com/rustic-rs/rustic/releases) |
| Restic | [0.20.0, November 19](https://github.com/restic/restic/releases/tag/v0.20.0) | Explicit alternative; implemented same operation surface. No automatic engine substitution. | BSD-2-Clause; [source](https://github.com/restic/restic), [manual](https://restic.readthedocs.io/en/stable/), [downloads](https://github.com/restic/restic/releases) |
| Kopia | [0.23.1, June 16](https://github.com/kopia/kopia/releases/tag/v0.23.1) | CLI-capable benchmark/alternative candidate; version probing is implemented, repository mutations are not integrated. | Apache-2.0; [CLI reference](https://kopia.io/docs/reference/command-line/), [installation](https://kopia.io/docs/installation/) |
| ZPAQFranz | [65.24, November 26](https://github.com/fcorbelli/zpaqfranz/releases/tag/65.24) | Optional cold-archive/metadata evaluation candidate; version probing is implemented. Archive mutations are not integrated. | Project MIT license plus applicable component notices; [source](https://github.com/fcorbelli/zpaqfranz), [downloads](https://github.com/fcorbelli/zpaqfranz/releases) |
| Zstandard | [1.6.0, November 23](https://github.com/meta/zstd/releases/tag/v1.6.0) | Optional fast transport compression and benchmark CLI. Compression alone is not encrypted, versioned recovery. | BSD-3-Clause OR GPL-2.0; [source](https://github.com/meta/zstd), [CLI manual](https://github.com/meta/zstd/blob/dev/programs/zstd.1.md) |
| 7-Zip console | [26.06, November 6](https://www.7-zip.org/download.html) | Optional interoperable archive creation/testing; use the standalone console, without GUI automation. No integrated archive mutation adapter. | Consult component licenses before redistribution; [official source](https://github.com/ip7z/7zip), [downloads](https://www.7-zip.org/download.html) |
| rclone | Probe installed version | Optional remote transport/check. Prefer a recovery backend's native remote support; never implicitly synchronize deletions. | MIT; [source](https://github.com/rclone/rclone), [CLI](https://rclone.org/commands/), [check](https://rclone.org/commands/rclone_check/) |
| Borg | Platform-specific candidate | Additional CLI alternative for appropriate hosts. Current documentation calls native MSYS2/MINGW Windows support experimental. No implemented adapter. | BSD-3-Clause; [source and platform list](https://github.com/borgbackup/borg), [installation](https://borgbackup.readthedocs.io/en/latest/installation.html) |

One chosen local recovery repository is sufficient. Do not create parallel permanent repositories for every candidate. Comparative runs belong in a bounded disposable fixture area, and competing benchmark repositories must be retired after their evidence is recorded.

## Rustic commands actually implemented

The controller supplies an explicit local repository, password-file path, cache directory, and an absolute reserved profile path whose `.toml` file must not exist. This prevents silently loading unrelated user/system hooks or implicit sources. The common runner strips inherited `RUSTIC_*`/`RESTIC_*` variables before spawning. It verifies the executable's recorded SHA-256 and uses direct argument arrays, with no command shell. The following sketches show those arguments; angle-bracket values are placeholders, and optional exclusion lines apply only when their configured paths fall within the source root.

```text
rustic --repository <BACKUP_ROOT> --password-file <PASSWORD_FILE>
       --cache-dir <DEV_ROOT>/.storageguard/cache/rustic
       --use-profile <DEV_ROOT>/.storageguard/rustic-managed-profile
       --no-progress <OPERATION>

init --set-version 2 [--set-compression=<EXPLICIT_LEVEL>]
config --set-compression=<EXPLICIT_LEVEL>
backup --json --one-file-system --label=<PROJECT>
       --glob !/.storageguard --glob !/.storageguard.json
       [--glob !/<ESCAPED_SELECTED_POLICY_RELATIVE_PATH>]
       [--glob !/<ESCAPED_CURRENT_STDOUT_RELATIVE_PATH>]
       [--glob !/<ESCAPED_CURRENT_STDERR_RELATIVE_PATH>]
       [--glob !/<ESCAPED_DISPOSABLE_RELATIVE_PATH>] -- .
snapshots --json
check --read-data
restore <FULL_64_HEX_SNAPSHOT_ID> <FRESH_RESTORE_DIRECTORY>
--dry-run forget --json --keep-last <POSITIVE_COUNT>
```

The backend's working directory is the configured development root. Source `.` makes the restored tree portable and lets root-anchored exclusions refer to the intended directory. Only the root controller state and root default policy are omitted by their reserved names; a nested source directory named `.storageguard` or a nested `.storageguard.json` remains eligible for backup unless separately excluded. Actual testing caught an earlier absolute-source recipe that did not match an anchored disposable exclusion; the implemented relative-source recipe passed the sentinel test.

The adapter escapes paths literally, including brackets, wildcards, backslashes and other pattern metacharacters. For example, selected policy `custom-policy[1]!.json` is omitted while sibling `custom-policy1!.json` is preserved. Windows uses `--iglob` in place of `--glob` to respect case-insensitive path matching. Do not substitute unescaped path strings into these patterns.

The 0.3.0 pass reproduced a further defect against the published StorageGuard 0.2.0 executable: a selected policy ending in TAB and a disposable directory ending in U+2003 entered the snapshot, while their ordinary names without the whitespace were incorrectly omitted. Rustic's gitignore parser trims trailing Unicode whitespace. The adapter now encloses each whitespace character in a singleton literal brace group so the final pattern character survives trimming and the whole UTF-8 sequence remains literal. A character-class attempt was discarded after a real restore showed that non-ASCII names still leaked. The final native fixture compares exact restored membership and hashes for 25 Unix-supported White_Space suffixes; the Windows branch exercises the 19 non-ASCII suffixes supported by ordinary filenames. It also covers the selected policy and both live capture paths.

Cleanup protections and backup exclusions have separate meanings. Files protected from cleanup still enter recovery snapshots. The controller excludes its root state, root default policy, actual selected policy when inside the source root, current invocation's raw output files, and explicitly configured disposable output roots. If a disposable root overlaps a cleanup exclusion or deployment target, that disposable root is retained in the backup so a protected descendant is not silently omitted.

StorageGuard resolves a relative `--config` from the caller's working directory. Relative restore destinations and `--stdout-file`/`--stderr-file` destinations resolve from the configured development root instead. The selected policy is checked as a regular file without following symbolic links and must have exactly one hard link. An external policy needs no source exclusion. These rules apply to both implemented backends.

Policy creation, replacement and loading reject locations inside the configured recovery repository, controller-owned locks/leases/receipts/quarantine/cache/logs or the reserved Rustic profile, and reject a policy occupying its own backup-password path. A custom `.storageguard/project-policy.json` remains supported. These checks prevent policy edits from replacing the controller's lock identity, repository state or password bytes.

For backup creation, the current invocation's `--stdout-file` and `--stderr-file` paths are excluded before the runner creates them, so a snapshot cannot capture its own incomplete output. A preview containing those flags shows the actual output-aware argument vector and normalized destinations. This is a per-invocation exclusion; ordinary reports from earlier invocations are not permanently added to the policy. Keep recurring logs inside an explicitly created `.storageguard/logs` directory when they should always remain outside recovery snapshots. A restore destination that overlaps either current output path is rejected before any output file is created or backend is launched.

Rustic compression is a **repository setting**. `auto` retains Rustic's default at initialization; explicit levels `-7..22` use `init --set-compression=<LEVEL>` (`0` disables compression). Convenience values map as follows: `off=0`, `fastest=-1`, `better=6`, `max=22`. These names describe presets, not benchmark winners. To change future writes in an existing repository, set an explicit local compression value, inspect `storageguard backup configure`, then use `storageguard backup configure --execute`. This emits `rustic config --set-compression=<LEVEL>`. It does not recompress old blobs or prune the repository. `auto` is rejected for this action because it means preserve the existing setting. Restic uses the configured compression on each backup and has no equivalent configure action here.

The [0.12.0 release](https://github.com/rustic-rs/rustic/releases/tag/v0.12.0) fixes several relevant problems, including concurrent prune/backup handling, restore-path traversal, and incomplete-backup exit reporting. StorageGuard exposes no automatic prune. Its own project lock coordinates StorageGuard operations; unrelated native Rustic/Restic processes still require operator coordination.

Rustic has no `restore --verify` equivalent in the [comparison table](https://rustic.cli.rs/docs/comparison-restic.html). After a real restore, use StorageGuard's independent `verify-restore` comparison for names/file hashes. That content check does not certify Windows ACLs, ADS, EFS, sparse allocation layout or a bootable image. Validate required metadata explicitly before recovery is used to justify removing original unique data.

### Observed damaged-pack failure and upstream fix

The 0.3.0 native Linux regression deliberately changes one byte of a synthetic encrypted data pack without changing its length. With the official Rustic 0.12.0 executable, `check --read-data` returns child exit 1 and restore terminates by signal (`exit_code: null` in the StorageGuard result). StorageGuard returns exit 6 for each operation, with `command_succeeded: false`, `success: false`, no timeout and diagnostic output. The test confirms that original source and a prior successful restore remain unchanged. Reverting only the deliberately modified fixture bytes makes a full check and restore to another fresh destination succeed.

Upstream [rustic_core PR #603](https://github.com/rustic-rs/rustic_core/pull/603), merged on November 29 as [fe80ab12f4dbb63e7b7c0db5358fbeace6526d58](https://github.com/rustic-rs/rustic_core/commit/fe80ab12f4dbb63e7b7c0db5358fbeace6526d58), changes restore workers to propagate I/O/decryption errors instead of panicking. The official [Rustic 0.12.0 lockfile](https://github.com/rustic-rs/rustic/blob/v0.12.0/Cargo.lock) pins `rustic_core 0.14.0`; it does not include this later fix. StorageGuard retains that verified 0.12.0 backend and has not vendored or adopted the new core patch. The regression proves visible failure handling and successful recovery after the synthetic damage is reversed; it is not an automatic repair workflow.

A failed restore can leave partial files in its dedicated destination. Inspect the captured error, diagnose the repository or destination, and retry only into another fresh directory once the cause is resolved. StorageGuard does not prune, repair, overwrite the failed destination or silently switch engines in response to this failure.

**Restore integrity preflight (added after 0.3.0):** every executed restore now runs the backend's full check --read-data operation first. Restore starts only when that command exits successfully and its complete output is captured. A failed, timed-out, cancelled or incomplete check returns a structured restore-integrity-preflight failure with restore_started: false; no restore process is spawned. This prevents the known damaged-pack case from reaching Rustic 0.12.0's aborting restore worker when the corruption is detectable by the full check. The preflight can be expensive because it reads repository data; preview remains read-only and does not run it. This guard does not repair a corrupt repository or prove a restore will succeed after a successful check.

### Native filename boundary

StorageGuard 0.3.0 preserves non-UTF-8 Unix path bytes in native policy/audit/recovery JSON and reports unsupported Windows unpaired-UTF-16 names losslessly. That controller representation does not establish equivalent backup fidelity. The pinned [rustic_core filename codec](https://github.com/rustic-rs/rustic_core/blob/bf1de630bd2e9b3bc82b0b481c12a009f9e07874/crates/core/src/backend/node.rs) preserves raw bytes on Unix, but its Windows path conversion uses `to_string_lossy` and retains an upstream TODO for non-Unicode names. No Windows unpaired-UTF-16 backup/restore fidelity is claimed.

Paths needed as external backend arguments or exclusion patterns must still be representable in UTF-8; unsupported argument paths are rejected before launching the backend. Raw-output components relative to the development root also retain their UTF-8 restrictions. Ordinary Unicode names and the separate Unicode-whitespace exclusion cases are covered by the native fixtures.

## Restic's explicit alternative

Use common arguments `--repo <BACKUP_ROOT> --password-file <PASSWORD_FILE> --cache-dir <APPROVED_CACHE> --json` and these operations:

```text
init --repository-version 2
backup --compression <CONFIGURED_PRESET> --one-file-system
       --exclude <ESCAPED_ABSOLUTE_STATE_DIRECTORY>
       --exclude <ESCAPED_ABSOLUTE_DEFAULT_POLICY>
       [--exclude <ESCAPED_ABSOLUTE_SELECTED_POLICY>]
       [--exclude <ESCAPED_ABSOLUTE_CURRENT_STDOUT_PATH>]
       [--exclude <ESCAPED_ABSOLUTE_CURRENT_STDERR_PATH>]
       [--exclude <ESCAPED_ABSOLUTE_DISPOSABLE_PATH>] -- <DEV_ROOT>
snapshots
check --read-data
restore <FULL_SNAPSHOT_ID> --target <FRESH_DIRECTORY> --verify
forget --dry-run --keep-last <POSITIVE_COUNT>
```

The configured Restic compression preset is `auto`, `off`, `fastest`, `better` or `max`. Exclusion paths are absolute and escaped using Restic's pattern syntax, including any metacharacters in the development root itself; Windows uses `--iexclude`. The selected-policy, current-output and protected-disposable rules described above also apply here.

Restic can preserve a source path hierarchy beneath the restore destination. Compare the corresponding restored source directory, not an arbitrary parent. Its [scripting reference](https://restic.readthedocs.io/en/stable/075_scripting.html) defines JSON/JSONL output and exit codes. A nonzero exit, including incomplete-source exit `3`, remains a failure. Unknown exit codes are failures. Do not infer success merely from a snapshot ID appearing in output.

Restic's [Windows restore documentation](https://restic.readthedocs.io/en/stable/050_restore.html) describes privilege requirements for symbolic links and full security descriptors. Its [backup reference](https://restic.readthedocs.io/en/stable/040_backup.html) documents optional VSS. Neither platform elevation nor VSS is enabled silently.

## Candidate-specific findings

**Kopia:** the [CLI covers its functions](https://kopia.io/docs/reference/command-line/). `snapshot create`, `snapshot list` and `snapshot verify` support JSON. For a future adapter, use an explicit `--config-file`, `--no-auto-maintenance`, `--no-persist-credentials`, `--no-progress`, child-only `KOPIA_PASSWORD`, and disabled snapshot actions. Restore to a fresh target with `--no-ignore-permission-errors` and no-overwrite flags. Current source defaults automatic maintenance and credential persistence on; [restore defaults](https://kopia.io/docs/reference/command-line/common/snapshot-restore/) are not the desired controller defaults. `snapshot verify --verify-files-percent=100` reads/decrypts/decompresses content; ordinary verification checks structure/existence. [Verification details](https://kopia.io/docs/advanced/consistency/). Its [compression benchmark](https://kopia.io/docs/advanced/compression/) can test algorithms on a real representative file, but is not a complete recovery benchmark.

**ZPAQFranz:** release 65.21 introduced `-json`, not the latest release. Protocol 1 streams `start`, `msg`, `text`, `prog`, and final `end` events, with final `rc` matching process status. `pakka <ARCHIVE> -json -all` lists stored versions; `t <ARCHIVE> -json` checks an archive. Require a successful process exit and complete final event. The [65.24 release](https://github.com/fcorbelli/zpaqfranz/releases/tag/65.24) expands Windows `-tar` metadata handling; those upstream claims warrant actual Windows metadata fixtures before adoption. The new whole-system file-image route is expressly experimental upstream. No system-image capability is claimed by StorageGuard.

**zstd:** `zstd -T<BOUNDED_THREADS> -3 --check -o <NEW_OUTPUT> -- <INPUT>` and `zstd --test <OUTPUT>` are useful artifact workflows. Preserve originals; do not add `--rm`. The [manual](https://github.com/meta/zstd/blob/dev/programs/zstd.1.md) explains that high/ultra levels cost memory and time. Built-in compression already exists in Rustic/Restic/Kopia; wrapping their repositories in another compressed archive would impede incremental operation and violate the no-redundant-backup intent.

**rclone:** `copy` and `check` are CLI operations. [Check](https://rclone.org/commands/rclone_check/) with `--download` compares actual downloaded content when remote hashes are unavailable. [JSONL logging](https://rclone.org/docs/#use-json-log) is useful for adapter evidence. A mirrored copy is not automatically independent versioned disaster recovery; avoid copying a repository while another writer mutates it.

## Native evidence and remaining acceptance

The ignored integration test `rustic_round_trip` requires `STORAGEGUARD_RUSTIC_BIN` and fails if explicitly selected without that executable. Its main generated, disposable corpus contains **24 files / 3,277,286 bytes**, including repeated text, pseudorandom bytes, duplicate content, Unicode names, pattern-sensitive names, and an empty directory. It exercises init, initial and unchanged backups, full data checks, listing, retention preview, explicit compression configuration and exact-snapshot restore. It independently compares SHA-256 values; confirms state/disposable omissions, nested reserved-name preservation and cleanup-protected file inclusion; and confirms wrong-password failure. The unchanged snapshot adds zero new file bytes. Additional 0.3.0 fixtures cover exact Unicode-whitespace exclusions and the damaged-pack failure/retry behavior described above.

Both `rustic_round_trip` and the explicitly selected `restic_literal_exclusions_round_trip` run through the built StorageGuard CLI. They pass a relative custom policy from a caller directory different from the source root, restore the literal lookalike sibling, and execute an additional backup/restore pair with raw stdout/stderr files. They compare complete captured output, confirm those active files and the actual selected policy are absent from restoration, and reject a restore/output collision before creating either destination. Both native receipts record the five corresponding sentinels: `custom_policy_excluded`, `literal_custom_policy_sibling_preserved`, `relative_policy_resolved_from_caller_directory`, `active_output_files_excluded`, and `restore_output_overlap_rejected_before_creation`.

The 0.3.0 release verifier additionally requires the Rustic whitespace suffix count and all corrupted-pack failure, preserved-data and successful-retry proof fields on both native platforms. It rejects missing proof, a successful child status for the deliberate corruption, and receipts whose StorageGuard executable hash does not match the packaged binary. The configured workflow runs these checks on Linux and Windows; a workflow definition is not a claim that a particular candidate run has passed.

See the [Rustic Linux round-trip receipt](../evidence/rustic-linux-roundtrip.json), [Restic Linux receipt](../evidence/restic-linux-smoke.json), and [local validation manifest](../evidence/local-validation.json). They bind native results to the tested executable, source manifest and actual command logs; the Rustic receipt also records timings and corpus bytes. These small synthetic workloads establish functionality, not a universal speed ranking, a complete metadata-fidelity guarantee, native Windows acceptance, or a claim that real user installations have been backed up.

Official Rustic 0.12.0 release archive digests used for acquisition:

| Platform | Official artifact | SHA-256 |
|---|---|---|
| Linux x86_64 musl | [tar.gz](https://github.com/rustic-rs/rustic/releases/download/v0.12.0/rustic-v0.12.0-x86_64-unknown-linux-musl.tar.gz) | `c7dc0772bb6e81f9acdcd7c2642c076c99455b20e3a57b2dfc1b7caee0035184` |
| Windows x86_64 MSVC | [tar.gz](https://github.com/rustic-rs/rustic/releases/download/v0.12.0/rustic-v0.12.0-x86_64-pc-windows-msvc.tar.gz) | `792bb1ecf32b9a01144f0316b5c1cb1e3e23fc20a8d9c2362e067d266e6ddfc9` |

Linux tested executable SHA-256: `ab2998f1b3ca85ce94a814ab353b8d084535f68485125fd0095433ecd039d5e5`. An archive digest and extracted executable digest are different values; do not interchange them. These downloads are not bundled into source control.

Before making a compression winner claim, compare complete equivalent workflows on representative project data: first and repeated backups, restore correctness, actual repository allocation, elapsed time, peak memory where measured, scratch usage and required metadata. Keep current working defaults unless an alternative demonstrates a compatible improvement. No benchmark winner, restore metadata guarantee, local cleanup, or production deployment is inferred from this research document.
