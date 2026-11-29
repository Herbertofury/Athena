# Recovery backends, compression, and CLI research

Checked **2026-11-29** against official documentation, source and GitHub release APIs. Search indexes initially returned an older Rustic release; the release API and downloaded binary establish **Rustic 0.12.0** as the tested release. Version observations are dated evidence, not an automatic updater.

## Selected implementation

**Rustic is the owner's selected default.** StorageGuard invokes its real native CLI. It does not replace Rustic with Restic because of an experimental-platform label. An observed defect should be reproduced, diagnosed, repaired when feasible, and tested again. Restic remains an explicitly selected alternative; there is no silent fallback or automatic repository migration.

The current adapter implements initialization, backup creation, snapshot listing, full repository data checking, exact-snapshot restoration into a fresh destination, and retention preview. Every operation is available through StorageGuard's CLI and returns a JSON envelope. Upstream commands with JSON preserve that JSON in `stdout`; text-only commands remain text in the envelope. This is command-specific structured coverage, not a claim that every upstream command emits JSON.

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

The controller supplies an explicit local repository, password-file path, cache directory, and an absolute reserved profile path whose `.toml` file must not exist. This prevents silently loading unrelated user/system hooks or implicit sources. The common runner strips inherited `RUSTIC_*`/`RESTIC_*` variables before spawning. It verifies the executable's recorded SHA-256 and uses direct argument arrays, with no command shell.

```text
rustic --repository <BACKUP_ROOT> --password-file <PASSWORD_FILE>
       --cache-dir <DEV_ROOT>/.storageguard/cache/rustic
       --use-profile <DEV_ROOT>/.storageguard/rustic-managed-profile
       --no-progress <OPERATION>

init --set-version 2
config --set-compression=<EXPLICIT_LEVEL>
backup --json --one-file-system --label <PROJECT>
       --glob !.storageguard --glob !.storageguard.json
       [--glob !/<DISPOSABLE_RELATIVE_PATH>] -- .
snapshots --json
check --read-data
restore <FULL_64_HEX_SNAPSHOT_ID> <FRESH_RESTORE_DIRECTORY>
--dry-run forget --json --keep-last <POSITIVE_COUNT>
```

The working directory is the configured development root. Source `.` makes the restored tree portable and lets anchored disposal exclusions refer to the intended directory. Actual testing caught an earlier absolute-source recipe that did not match an anchored disposable exclusion; the implemented relative-source recipe passed the sentinel test.

Cleanup protections and backup exclusions have separate meanings. Files protected from cleanup still enter recovery snapshots. The controller excludes its state, local policy, and explicitly configured disposable output roots. If a disposable root overlaps a cleanup exclusion or deployment target, that disposable root is retained in the backup so a protected descendant is not silently omitted.

Rustic compression is a **repository setting**. `auto` retains Rustic's default at initialization; explicit levels `-7..22` use `init --set-compression=<LEVEL>` (`0` disables compression). Convenience values map as follows: `off=0`, `fastest=-1`, `better=6`, `max=22`. These names describe presets, not benchmark winners. To change future writes in an existing repository, set an explicit local compression value, inspect `storageguard backup configure`, then use `storageguard backup configure --execute`. This emits `rustic config --set-compression=<LEVEL>`. It does not recompress old blobs or prune the repository. `auto` is rejected for this action because it means preserve the existing setting. Restic uses the configured compression on each backup and has no equivalent configure action here.

The [0.12.0 release](https://github.com/rustic-rs/rustic/releases/tag/v0.12.0) fixes several relevant problems, including concurrent prune/backup handling, restore-path traversal, and incomplete-backup exit reporting. StorageGuard exposes no automatic prune. Its own project lock coordinates StorageGuard operations; unrelated native Rustic/Restic processes still require operator coordination.

Rustic has no `restore --verify` equivalent in the [comparison table](https://rustic.cli.rs/docs/comparison-restic.html). After a real restore, use StorageGuard's independent `verify-restore` comparison for names/file hashes. That content check does not certify Windows ACLs, ADS, EFS, sparse allocation layout or a bootable image. Validate required metadata explicitly before recovery is used to justify removing original unique data.

## Restic's explicit alternative

Use common arguments `--repo <BACKUP_ROOT> --password-file <PASSWORD_FILE> --cache-dir <APPROVED_CACHE> --json` and these operations:

```text
init --repository-version 2
backup --compression auto --one-file-system
       --exclude <STATE_DIRECTORY> --exclude <LOCAL_POLICY>
       [--exclude <DISPOSABLE_PATH>] -- <DEV_ROOT>
snapshots
check --read-data
restore <FULL_SNAPSHOT_ID> --target <FRESH_DIRECTORY> --verify
forget --dry-run --keep-last <POSITIVE_COUNT>
```

Restic can preserve a source path hierarchy beneath the restore destination. Compare the corresponding restored source directory, not an arbitrary parent. Its [scripting reference](https://restic.readthedocs.io/en/stable/075_scripting.html) defines JSON/JSONL output and exit codes. A nonzero exit, including incomplete-source exit `3`, remains a failure. Unknown exit codes are failures. Do not infer success merely from a snapshot ID appearing in output.

Restic's [Windows restore documentation](https://restic.readthedocs.io/en/stable/050_restore.html) describes privilege requirements for symbolic links and full security descriptors. Its [backup reference](https://restic.readthedocs.io/en/stable/040_backup.html) documents optional VSS. Neither platform elevation nor VSS is enabled silently.

## Candidate-specific findings

**Kopia:** the [CLI covers its functions](https://kopia.io/docs/reference/command-line/). `snapshot create`, `snapshot list` and `snapshot verify` support JSON. For a future adapter, use an explicit `--config-file`, `--no-auto-maintenance`, `--no-persist-credentials`, `--no-progress`, child-only `KOPIA_PASSWORD`, and disabled snapshot actions. Restore to a fresh target with `--no-ignore-permission-errors` and no-overwrite flags. Current source defaults automatic maintenance and credential persistence on; [restore defaults](https://kopia.io/docs/reference/command-line/common/snapshot-restore/) are not the desired controller defaults. `snapshot verify --verify-files-percent=100` reads/decrypts/decompresses content; ordinary verification checks structure/existence. [Verification details](https://kopia.io/docs/advanced/consistency/). Its [compression benchmark](https://kopia.io/docs/advanced/compression/) can test algorithms on a real representative file, but is not a complete recovery benchmark.

**ZPAQFranz:** release 65.21 introduced `-json`, not the latest release. Protocol 1 streams `start`, `msg`, `text`, `prog`, and final `end` events, with final `rc` matching process status. `pakka <ARCHIVE> -json -all` lists stored versions; `t <ARCHIVE> -json` checks an archive. Require a successful process exit and complete final event. The [65.24 release](https://github.com/fcorbelli/zpaqfranz/releases/tag/65.24) expands Windows `-tar` metadata handling; those upstream claims warrant actual Windows metadata fixtures before adoption. The new whole-system file-image route is expressly experimental upstream. No system-image capability is claimed by StorageGuard.

**zstd:** `zstd -T<BOUNDED_THREADS> -3 --check -o <NEW_OUTPUT> -- <INPUT>` and `zstd --test <OUTPUT>` are useful artifact workflows. Preserve originals; do not add `--rm`. The [manual](https://github.com/meta/zstd/blob/dev/programs/zstd.1.md) explains that high/ultra levels cost memory and time. Built-in compression already exists in Rustic/Restic/Kopia; wrapping their repositories in another compressed archive would impede incremental operation and violate the no-redundant-backup intent.

**rclone:** `copy` and `check` are CLI operations. [Check](https://rclone.org/commands/rclone_check/) with `--download` compares actual downloaded content when remote hashes are unavailable. [JSONL logging](https://rclone.org/docs/#use-json-log) is useful for adapter evidence. A mirrored copy is not automatically independent versioned disaster recovery; avoid copying a repository while another writer mutates it.

## Native evidence and remaining acceptance

The ignored integration test `rustic_round_trip` requires `STORAGEGUARD_RUSTIC_BIN` and fails if explicitly selected without that executable. It uses a generated, disposable 20-file corpus with repeated text, pseudorandom bytes, duplicate content, Unicode names, and an empty directory. It exercises init, two backups, full data check, listing, retention preview and restore; independently compares SHA-256 values; confirms state/disposable omissions and cleanup-protected file inclusion; and confirms wrong-password failure.

See [Linux round-trip receipt](../evidence/rustic-linux-roundtrip.json). It records actual timings, source bytes, binary hash and limitations. This small synthetic workload establishes functionality, not a universal speed ranking or a claim that real user installations have been backed up.

Official Rustic 0.12.0 release archive digests used for acquisition:

| Platform | Official artifact | SHA-256 |
|---|---|---|
| Linux x86_64 musl | [tar.gz](https://github.com/rustic-rs/rustic/releases/download/v0.12.0/rustic-v0.12.0-x86_64-unknown-linux-musl.tar.gz) | `c7dc0772bb6e81f9acdcd7c2642c076c99455b20e3a57b2dfc1b7caee0035184` |
| Windows x86_64 MSVC | [tar.gz](https://github.com/rustic-rs/rustic/releases/download/v0.12.0/rustic-v0.12.0-x86_64-pc-windows-msvc.tar.gz) | `792bb1ecf32b9a01144f0316b5c1cb1e3e23fc20a8d9c2362e067d266e6ddfc9` |

Linux tested executable SHA-256: `ab2998f1b3ca85ce94a814ab353b8d084535f68485125fd0095433ecd039d5e5`. An archive digest and extracted executable digest are different values; do not interchange them. These downloads are not bundled into source control.

Before making a compression winner claim, compare complete equivalent workflows on representative project data: first and repeated backups, restore correctness, actual repository allocation, elapsed time, peak memory where measured, scratch usage and required metadata. Keep current working defaults unless an alternative demonstrates a compatible improvement. No benchmark winner, restore metadata guarantee, local cleanup, or production deployment is inferred from this research document.
