# StorageGuard: development storage and recovery CLI

StorageGuard is Athena's reusable Rust library and standalone CLI for configurable
development storage policy. Rustic is the selected default recovery backend.

The pending 0.3.1 patch adds a mandatory full-repository `check --read-data`
before every executed restore. Failed, timed-out, cancelled or incomplete checks
return a structured `restore-integrity-preflight` result with
`restore_started: false`. After a successful check, StorageGuard revalidates the
exact snapshot and fresh destination immediately before spawning restore, closing
the destination-creation race during a long integrity scan. This detects corruption
that the backend check can detect; it does not repair damaged data or guarantee
restoration after a clean check. The full-data scan can be expensive on large
repositories. The [0.3.1 patch notes](https://github.com/Herbertofury/Athena/blob/main/crates/storageguard/docs/RELEASE.md)
and actual native release receipt establish the tested and published status.

The [0.3.0 feature and release notes](https://github.com/Herbertofury/Athena/blob/main/crates/storageguard/docs/RELEASE.md)
describe read-only receipt inspection, durable per-file deletion progress,
raw-capture previews, exact Unicode-whitespace backup exclusions, bounded input
reads and lossless native-path JSON. The existing configured roots, editable
exclusions and exact-batch approval model remain in place. No installation
location or deployment target is assumed.

The immutable [0.2.0 portable release](https://github.com/Herbertofury/Athena/releases/tag/storageguard-v0.2.0)
remains available. It introduced complete-inventory improvements, stale-edit
protection, confined state I/O, stronger recovery receipts and pinned subprocess
execution. Its interrupted-deletion recovery and explicit `unavailable` state are
retained: missing files never invent deleted or reclaimed bytes. Supported older
0.1 and 0.2 receipts remain readable by the new engine.

## Review output and inspect recovery

With the chosen optional tool or backup backend configured, review the actual
proposed capture paths before execution:

```text
storageguard --config <POLICY.json> tools run dust audit --stdout-file <NEW_REPORT_FILE>
storageguard --config <POLICY.json> backup create --stdout-file <NEW_STDOUT_FILE> --stderr-file <NEW_STDERR_FILE>
```

`tools run` and `backup` preview without `--execute`. The preview validates and
shows normalized raw-output destinations, requires existing parent directories,
and creates no files. Backup creation includes its exact live-output exclusions
in the preview. Restore/output collisions and protected or leased output paths
are rejected before launching the backend. Adding `--execute` runs the reviewed
operation; the existing timeout and complete-output result fields still apply.

For an existing local cleanup receipt, inspect its recorded result and restore
recoverable entries as needed:

```text
storageguard --config <POLICY.json> receipt <DEV_ROOT/.storageguard/receipts/PLAN_ID.json>
storageguard --config <POLICY.json> restore --receipt <DEV_ROOT/.storageguard/receipts/PLAN_ID.json>
```

`receipt` reads every recorded entry and any durable deletion progress without
taking the operation lock or creating state. A valid inspection exits 0 even
when the recorded status is partial or in progress. It reports recorded progress;
restoration separately validates actual file contents, identities and the current
policy, preserves conflicts, and never overwrites existing data.

Large deletion batches use a complete immutable schema-2 barrier receipt plus a
versioned, checksummed binary progress record, preserving a durable checkpoint
after every unlink. The accompanying file is named `PLAN_ID.delete-progress.bin`.
This avoids rewriting the entire receipt after each irreversible deletion.
Small batches retain standalone receipts. Handled-error and completed outcomes
compact to complete schema-1 receipts, while the full receipt-size check and
per-file verification remain intact. Keep the original receipt and progress
record together. An interrupted schema-2 operation requires 0.3 or later; the
public 0.2 reader rejects active schema-2 state before changes. A completed
schema-1 receipt is authoritative even if a small diagnostic progress file
remains. Deleted bytes remain irreversible.

## Exact native paths and bounded reads

UTF-8 path fields keep their existing JSON strings. On Unix, paths containing
other native bytes use `{"platform":"unix","bytes_hex":"..."}` objects and
retain their exact identity through native configuration, inventory, hashes,
leases, plans and recovery. Platform-tagged paths require a compatible reader;
older string-only readers and other operating systems cannot reinterpret them.
Normal traversal and protection rules still apply after decoding.

Windows names with unpaired UTF-16 units are reported losslessly using
`platform: "windows"` and `utf16le_hex`, but remain unsupported by the walker:
audit exits 3 and gate exits 4 with incomplete results, preserving the file.
This reporting does not establish Rustic backup fidelity for those names.
External backend argument paths and exclusion patterns, and raw-capture
components relative to the development root, retain their UTF-8 restrictions.

JSON and public hash reads check cancellation and reject growth or changes after
the observed file length; JSON inputs retain a 64 MiB cap. Gate output preserves
supported timestamps outside signed 64-bit nanoseconds. Consumers should retain
integer precision when reading timestamp fields.

Selected policy files cannot occupy controller-owned locks, leases, receipts,
quarantine, cache, logs or the reserved Rustic profile; they also cannot live
inside the recovery repository or be their own configured password file. Custom
policy paths such as `.storageguard/project-policy.json` remain supported.

## Recovery backend behavior

Rustic 0.12.0 remains the selected default; Restic is an explicit alternative.
Rustic exclusions now preserve literal Unicode whitespace, keeping selected
policies, disposable outputs and active capture files out of the snapshot while
retaining ordinary sibling names. Nested policy/state templates and cleanup
protections keep their existing behavior.

The deliberately corrupted-pack Linux fixture observes an upstream Rustic
0.12.0 restore abort. StorageGuard reports both that restore and the failed
full-data check with exit 6 and failed result flags, preserves source and prior
restored data, and verifies a fresh retry after the synthetic damage is reversed.
Upstream [core PR #603](https://github.com/rustic-rs/rustic_core/pull/603) fixes the
error propagation, but that later patch is not included in the pinned backend.
A failed restore may leave partial destination files; diagnose the cause and
use another fresh directory for retry. No repair, pruning or engine switch is
performed automatically.

## Guides, validation and publication

The [canonical feature guide and exact commands](https://github.com/Herbertofury/Athena/tree/main/crates/storageguard)
cover project setup, one development/backup root, editable exclusions, protected
deployment targets, native audit, file-allocation budgets, task leases, reviewed
batch cleanup, quarantine restoration, backup verification and optional CLI tools.
Machine-specific paths remain in the user's local JSON policy.

The [CLI tool matrix](https://github.com/Herbertofury/Athena/blob/main/crates/storageguard/docs/CLI-TOOLS.md)
and [backup research](https://github.com/Herbertofury/Athena/blob/main/crates/storageguard/docs/BACKUP-RESEARCH.md)
link current official sources and distinguish implemented adapters from comparison
candidates. The [validation record](https://github.com/Herbertofury/Athena/blob/main/crates/storageguard/docs/VALIDATION.md)
states what actually ran, exact tested versions and remaining limitations.
The [performance record](https://github.com/Herbertofury/Athena/blob/main/crates/storageguard/docs/PERFORMANCE.md)
links repeatable baseline/candidate workloads, complete-output equivalence,
resource measurements, actual optimizer assessments and remaining scaling limits.

The configured native release jobs require release-profile tests, real Rustic
recovery through the executable that is packaged, and compatibility checks using
checksum-pinned public 0.2.0 executables on Linux and Windows. The compatibility
test must actually be selected before execution. Publication checks the packaged
SHA-256 against the native recovery receipt, including whitespace and corrupted-pack
proof fields, validates the exact source-input assessment, and reads back this
live Wiki. The actual workflow run and versioned release receipt establish which
candidate passed and was published; this page alone does not establish either.

No cleanup, backup, hook installation or user-machine deployment happens simply
because these rules or this package exist. Project Constellation can consume the
JSON CLI; a graphical integration is separate work. Cleanup protection does not
block otherwise authorized development, deployment or testing.
