# StorageGuard

Rust CLI for one development root, one optional backup root, editable protection,
native disk inventory, agent leases, verified recovery commands, and exact reviewed
cleanup batches. **Rustic is the owner-selected default recovery backend.**

StorageGuard runs on demand and exits. It has no background polling, GUI requirement,
global installation step, assumed personal installation paths, or bundled cleanup
engines. Project Constellation can invoke this CLI and consume JSON; a Constellation
UI integration is not claimed by this package.

## Version 0.3.1

This version keeps the existing storage policy, commands and default Rustic
backend while improving deletion progress, command previews and exact native-path
handling. It continues to read supported 0.1 and 0.2 recovery receipts.

- `receipt <RECEIPT>` reads the complete recorded cleanup result, including active
  deletion progress, without taking a project lock or changing files. Its output
  is a recorded status, not a fresh content audit.
- Large delete batches retain a complete schema-2 barrier receipt and update a
  compact durable progress record after every unlink. Completed or handled-error
  outcomes compact back to a complete schema-1 receipt. Recovery retains each
  entry, original identity, hash, conflict check and per-file deletion barrier.
- `backup` and `tools run` preview proposed raw stdout/stderr files. Preview
  validates the destinations and shows them in JSON without creating files;
  backup creation also shows the exclusions for those exact live captures.
- Rustic exclusions preserve literal Unicode whitespace, so a policy or disposable
  name ending in whitespace cannot leak into a snapshot or hide an ordinary
  sibling. Selected policies cannot occupy controller-owned state, the recovery
  repository or their own backup-password file.
- Native Unix paths with non-UTF-8 bytes round-trip through the native engine's
  JSON as tagged hexadecimal objects; ordinary UTF-8 paths remain strings.
  Unsupported Windows unpaired-UTF-16 names are reported losslessly as issues in an incomplete
  audit. Gate output also preserves timestamps outside signed 64-bit
  nanoseconds instead of failing during serialization.
- Public JSON and artifact-hash reads check cancellation and stop at the observed
  file length plus one growth-detection byte. Growing or changed inputs fail
  explicitly; JSON inputs retain their 64 MiB limit.
- Executed restores now run a full repository data-integrity check first. If the
  backend check fails, times out, is cancelled, or produces incomplete output,
  StorageGuard refuses to start restore and returns the failed preflight result.
  This is especially important for Rustic 0.12.0, whose pinned restore worker can
  abort on a deliberately corrupted pack. The check can be expensive on large
  repositories; it is the default safety boundary, not a substitute for independent
  off-device backups or verified restore drills. Because the full check can take
  time, the exact snapshot and fresh destination policy are validated again after
  preflight immediately before the restore process is spawned.

The [published 0.2.0 baseline](https://github.com/Herbertofury/Athena/releases/tag/storageguard-v0.2.0)
introduced complete-inventory improvements, stale-edit protection, confined state
I/O, interrupted-deletion recovery and pinned subprocess execution. Those features,
editable exclusions and the existing exact-batch approval model remain in place.
See the [0.3.0 notes](docs/RELEASE.md), [measured workloads and limits](docs/PERFORMANCE.md)
and [validation record](docs/VALIDATION.md) for evidence and publication status.

## Build and command discovery

```sh
cd crates/storageguard
cargo build --locked --release
./target/release/storageguard --help
./target/release/storageguard --version
./target/release/storageguard tools list
./target/release/storageguard backup --help
./target/release/storageguard tools run --help
./target/release/storageguard receipt --help
./target/release/storageguard config budget --help
```

Build from the crate directory so its pinned toolchain and platform settings are
applied. On Windows, invoke `.\target\release\storageguard.exe`. For a downloaded
portable folder, invoke its executable by full path or add that chosen folder to
your PATH; later examples use `storageguard` as shorthand.

The pinned toolchain is in `rust-toolchain.toml`; dependencies are locked. The
[native workflow](https://github.com/Herbertofury/Athena/blob/main/.github/workflows/storageguard.yml) builds and tests Linux
and Windows candidates and retains binaries with SHA-256 receipts. A configured
workflow is not evidence that a particular run passed; see the actual run and
[validation record](docs/VALIDATION.md).

Every operation is available through subcommands. Normal command results are JSON
on stdout; diagnostics/errors are JSON on stderr. `--help` and `--version` are text.
No mandatory interactive REPL or shell interpolation is used.

## First project setup

Replace angle-bracket placeholders with your chosen existing paths. Nothing infers
where an application or installation lives. Keep the local policy out of Git.

```text
storageguard --config <POLICY.json> init --project <NAME> --dev-root <DEV_ROOT> --backup-root <BACKUP_ROOT>
storageguard --config <POLICY.json> config show
storageguard --config <POLICY.json> config path exclusion add <PROTECTED_PATH>
storageguard --config <POLICY.json> config path exclusion remove <PROTECTED_PATH>
storageguard --config <POLICY.json> config path deployment add <DEPLOYMENT_TARGET>
storageguard --config <POLICY.json> config path disposable add <DEV_ROOT/OUTPUT_DIRECTORY>
storageguard --config <POLICY.json> config budget --bytes <FILE_ALLOCATION_BUDGET>
storageguard --config <POLICY.json> config retention --keep-last 3
```

Exactly one `dev_root` and optional `backup_root` exist in the schema. They cannot
contain one another. Existing trees are never relocated. Normal source directories
and registered worktrees inside the development root remain normal directories.
Shared caches and installations are separate resources, not extra working copies.

Exclusions and deployment targets protect cleanup. They do not prohibit otherwise
authorized development, deployment, or testing. Removing an exclusion does not
authorize deletion. No MO2 installation names or drive letters are baked into the
engine. Machine paths exist only in the user-editable JSON policy.

The default policy filename is `.storageguard.json` in the caller's current
directory; pass `--config` from anywhere else. State and compact execution receipts
live under the selected development root's `.storageguard/`. This is task state,
not another backup repository. No full source copies are created.

Concurrent CLI edits compare the policy digest they read with the policy under
the project lock. A stale edit fails with a reload/retry message. The policy file
cannot be placed inside a disposable root or recovery repository, cannot be its
own configured backup-password file, and cannot occupy controller-owned locks,
leases, receipts, quarantine, caches, logs or the reserved Rustic profile.
A custom `.storageguard/project-policy.json` remains valid. An existing policy
cannot silently switch its development root. Rebind an updated executable explicitly. Unix proxy
bindings may include the optional `invoked_as` field; an older 0.1 executable does
not understand that field, so preserve the previous policy if rolling back that
new binding. Policy schema remains version 1; encoded native paths and active
schema-2 deletion receipts require a 0.3-aware reader, as described below.

## Native audit and task gates

```text
storageguard --config <POLICY.json> audit --output <NEW_REPORT.json>
storageguard --config <POLICY.json> audit --path <RELATIVE_SUBTREE> --hash
storageguard --config <POLICY.json> audit --path . --hash
storageguard --config <POLICY.json> gate
storageguard --config <POLICY.json> lease acquire --id <TASK_ID> --owner <AGENT_ID> --path <RELATIVE_OUTPUT>
storageguard --config <POLICY.json> lease list
storageguard --config <POLICY.json> lease release --id <TASK_ID> --owner <AGENT_ID>
```

Audit does not mutate inspected data. It enumerates regular files and directories
without following symlinks, Windows reparse points, or mount crossings. Linux also
checks mount IDs so same-device bind mounts are rejected. Unsupported identities,
unreadable paths, entry-limit exhaustion, and changed files are explicit incomplete
results, not successful inventories.

`.` and an omitted `--path` both select the complete configured development root;
all other selectors remain relative to that root. Every selector is validated,
so adding `.` never hides an invalid path. Cleanup plans still require explicit
non-root selections. Content hashing stops at the observed file length plus one
growth-detection byte, and directory enumeration observes cancellation per entry.

The explicit `--max-entries` bound counts distinct visited paths, including errors
and protected paths. It does not silently sample a successful result. Directory
names are sorted before traversal, so one exceptionally wide directory still
requires memory for its name list. The directory-handle cache bounds open handles,
not the number of directories or depth accepted by a complete scan.

Logical file bytes and measured file allocation are separate. Hardlinked files are
counted once by identity; they are not cleanup candidates in this version. Directory
and filesystem overhead, snapshots, reflinks, and compressed shared extents mean
file allocation is not a promise of free space. `actual_reclaimed_bytes` remains
null unless an independent measurement exists; this version does not invent one.
Exclusions are skipped and listed, so the budget applies to the inspected scope.

Leases coordinate participating agents. They require explicit release and do not
silently expire. They do not discover every third-party process. Builders and other
writers must be quiescent for cleanup; a lease is not a universal process lock.
`gate` performs inventory/budget checks suitable for existing start/closeout hooks.
It does not install hooks or claim all repositories' CI is enforced automatically.

### Native paths and numeric output

Ordinary UTF-8 path fields keep their existing JSON strings. On Unix, an otherwise
valid native path containing non-UTF-8 bytes is represented losslessly, for example:

```json
{"platform":"unix","bytes_hex":"66696c652dff"}
```

This represents the bytes of a path, not a display-name replacement. Native
configuration, audit, hash, lease, plan, receipt and restore operations preserve
that representation and still enforce the same traversal and protection rules.
Tagged paths are platform-specific; malformed encodings, paths for another
platform and unsafe decoded paths are rejected. Older clients expecting only
strings cannot consume these objects. Keep a compatible policy and reader when
reverting versions.

Windows diagnostic objects use `platform: "windows"` and `utf16le_hex`. Names with
unpaired UTF-16 units remain unsupported by the filesystem walker: `audit` exits 3
and `gate` exits 4 with the exact name and incomplete status, preserving the file.
This does not establish Rustic backup/restore fidelity for those names. External
backend path arguments and exclusion patterns still require UTF-8, as do raw-capture
components relative to the development root. Native tool probes can use a Unix
development root whose bytes are not UTF-8.

Timestamp fields are integer nanoseconds. Gate serialization preserves the full
supported timestamp range; JSON consumers should retain integer precision when
reading those fields.

## One reviewed cleanup batch

Only explicit paths within configured disposable roots can enter a plan. Git
internals, StorageGuard state, deployment targets, exclusions, hardlinked files,
and unsupported entries are refused or protected. Normal source directories are
retained unless the owner explicitly configures and selects a disposable subtree.

```text
storageguard --config <POLICY.json> plan --path <RELATIVE_OUTPUT> --owner <TASK_ID> --reason <DISPOSAL_OR_RECOVERY_EVIDENCE> --action quarantine --output <NEW_PLAN.json>
```

Read the manifest: it lists exact paths, identities, content hashes, ownership,
reason, skipped protected paths, allocation estimate, action, expiry, and policy
digest. Select different paths and make a new plan if the batch is wrong. Plans
expire after one hour. The default `quarantine` action preserves bytes and does
not reclaim space. For a disposable batch intended for irreversible deletion,
create the reviewed plan with `--action delete` instead.

After **genuine user approval of that exact batch and action**, the authorized
caller supplies its exact digest and the approval reference:

```text
storageguard --config <POLICY.json> apply --plan <PLAN.json> --approve <EXACT_PLAN_ID> --approval-reference <USER_APPROVAL_REFERENCE>
```

One approval covers the selected batch; there are no redundant per-file prompts.
A digest binds the reviewed contents but does not authenticate a human. Agents
must never manufacture approval by copying an unreviewed digest into this command.

Execution holds a project lock, checks active leases and the on-disk policy,
re-inspects the complete selected tree, checks identities and SHA-256 values,
and stages only the exact regular files. It verifies staged contents before any
irreversible deletion. It never recursively deletes a directory and never deletes
newly discovered files. A changed item, locked file, failed move, changed policy,
or backend failure is not permission to continue blindly. Partial progress and
remaining recoverable files are recorded in a local journal. Existing files are
never overwritten during restoration. Inspect the original local receipt, then
restore recoverable entries as needed:

```text
storageguard --config <POLICY.json> receipt <DEV_ROOT/.storageguard/receipts/PLAN_ID.json>
storageguard --config <POLICY.json> restore --receipt <DEV_ROOT/.storageguard/receipts/PLAN_ID.json>
```

`receipt` checks the original project's receipt, identity, schema and any required
progress record, then emits every recorded entry. It does not move files, create
state or take the operation lock. A valid receipt inspection exits 0 even when
`status` is partial or in progress; inspect its status and entries. Restoration
separately checks the current policy, actual file identities and contents.
Active schema-2 progress is materialized into the usual schema-1 result for output
without rewriting the on-disk records.

Deleted bytes cannot be restored by the quarantine command; use a separately
verified recovery snapshot. Empty source directories are intentionally retained.
If deletion was interrupted between unlink and receipt persistence, restoration
records `unavailable` only when both recorded locations are genuinely absent.
That means unknown whereabouts, not proven deletion; its allocation is not added
to removed totals. Other verified entries are restored and the command exits 5.
Retry remains partial until the original identity and contents return, while
conflicting replacement files remain untouched. Use 0.2 or later to recover a
receipt containing `unavailable`; older restorers may reject that new state.
The filesystem contract assumes cooperating/quiescent writers, not an adversarial
process with equivalent account privileges. The journal assists interruption
recovery; it is not a filesystem snapshot or a power-loss transaction guarantee.

JSON policy, plan and receipt inputs have a 64 MiB bound. Before applying a batch,
StorageGuard checks the possible completed receipt, including staged snapshots
and a diagnostic allowance, against that same bound. A batch that cannot retain
readable recovery state is refused before any file moves. JSON and public `hash`
reads remain bound to the initially observed file size, detect growth or changes,
and observe cancellation while streaming.

For deletion batches larger than 16 files, the irreversible phase uses a complete
immutable schema-2 barrier receipt plus a versioned, checksummed binary progress
record named `PLAN_ID.delete-progress.bin` in the same receipts directory.
Each unlink still has its own durable checkpoint; it no longer
rewrites the complete JSON receipt after every deleted file. Complete manifests
remain at phase barriers; handled errors and completion compact to a complete
schema-1 receipt. Small deletion batches retain standalone receipts, and reversible
moves retain their bounded checkpoint groups. Full validation still covers the
entire approved manifest; no automatic splitting changes the approved batch.

Keep the original receipt and its accompanying progress record together. Use
`receipt` to read active progress rather than treating the barrier JSON alone as
a final result. Recover an interrupted schema-2 operation with 0.3 or later;
the public 0.2 CLI rejects that active format before changing files. Compacted
schema-1 receipts with supported states and ordinary UTF-8 paths remain readable
by compatible older restorers. A leftover progress record after compaction is
small diagnostic state and no longer authoritative. See [performance](docs/PERFORMANCE.md)
for measured scope; these records do not make filesystem operations transactional.

## Rustic recovery through the CLI

Select an existing official executable, inspect its provenance, then pin its hash:

```text
storageguard --config <POLICY.json> tools bind rustic <RUSTIC_EXECUTABLE>
storageguard --config <POLICY.json> tools doctor
storageguard --config <POLICY.json> config backup --engine rustic --password-file <PRIVATE_PASSWORD_FILE>
storageguard --config <POLICY.json> backup init
storageguard --config <POLICY.json> backup init --execute
storageguard --config <POLICY.json> backup create --execute
storageguard --config <POLICY.json> backup snapshots --execute
storageguard --config <POLICY.json> backup check --execute
storageguard --config <POLICY.json> backup restore --snapshot <FULL_SNAPSHOT_ID> --destination <FRESH_RESTORE_DIRECTORY> --execute
storageguard --config <POLICY.json> verify-restore --source <RELATIVE_SOURCE_SUBTREE> --restored <CORRESPONDING_RESTORED_SUBTREE>
storageguard --config <POLICY.json> backup retention-preview --execute
```

Backup commands preview their exact argument vector unless `--execute` is supplied.
Include proposed raw-capture paths in the preview to review both output destinations
and the backup exclusions before execution:

```text
storageguard --config <POLICY.json> backup create --stdout-file <NEW_STDOUT_FILE> --stderr-file <NEW_STDERR_FILE>
```

Passwords are read by the backend from a private file; their contents are never
put on command lines. Repositories use one selected engine, with no silent migration
or fallback. Keep the password outside the recovery repository and outside backed-up
source; the excluded `.storageguard/credentials` directory is a supported portable
location. Repository initialization must be deliberate. Retention preview does not
prune, and no hidden maintenance deletes snapshots.

To change compression for future Rustic writes, select an explicit preset or
numeric level with `config backup --compression <VALUE>`, preview `backup configure`,
then run `backup configure --execute`. The operation does not recompress existing
blobs. Preset names describe compression settings; they are not performance rankings.

Use immutable full snapshot IDs for restore verification. A successful repository
check is different from independently comparing restored contents and required
metadata. No backup result automatically authorizes cleanup. Nonzero or partial
backend exits remain failures. See [backup research and exact backend limits](docs/BACKUP-RESEARCH.md)
and the actual restore test evidence in [validation](docs/VALIDATION.md).

The Linux damaged-pack fixture makes official Rustic 0.12.0 fail its full-data
check and abort during restore. StorageGuard reports both failures with exit 6 and
failed result flags, preserves source and prior restored data, and does not repair or
switch backends automatically. The upstream core fix is documented in the research
record and is not part of the pinned Rustic release. A failed restore can leave a
partial destination; after diagnosing the repository, retry into another fresh
directory.

`verify-restore` compares independent, non-nested matching subtrees inside the
configured development root, including nested policy/state template names. For a
whole-project backup restored beneath that root, select corresponding data
subtrees explicitly; the command does not recursively compare a root with its own
restore destination or infer the backend's exclusion policy. Repository integrity
checking and independent content comparison are separate checks.

## Optional tools and alternatives

[The full CLI tool matrix](docs/CLI-TOOLS.md) records official links, checked releases,
licenses, command recipes and supported wrapper operations. Use one appropriate
tool for a job; installation of every candidate is unnecessary.

```text
storageguard tools list
storageguard --config <POLICY.json> tools bind dust <DUST_EXECUTABLE>
storageguard --config <POLICY.json> tools run dust audit
storageguard --config <POLICY.json> tools run dust audit --execute
storageguard --config <POLICY.json> tools unbind dust
```

The runner uses argument arrays, null stdin, bounded in-memory capture, timeouts,
and owned process groups/jobs. Missing tools are reported as unconfigured. Hash
mismatches fail before execution; updating a tool requires intentionally rebinding
its new binary. Output capture limits and incomplete/truncated output are explicit.
Optional tool reports are advisory; StorageGuard's native manifest is the cleanup
authority. There is no generic shell/passthrough deletion route.

For complete large reports, both `tools run` and `backup` accept optional
`--stdout-file <NEW_FILE_UNDER_DEV_ROOT>` and `--stderr-file <NEW_FILE_UNDER_DEV_ROOT>`.
Paths resolve inside the configured development root and require existing plain
parent directories; existing files are never overwritten. Without `--execute`,
both `tools run` and `backup` validate and display the requested destinations but
create no files. For example:

```text
storageguard --config <POLICY.json> tools run dust audit --stdout-file <NEW_REPORT_FILE>
```

With `--execute`, the
runner writes every raw byte to the chosen files while retaining at most 256 KiB
per stream in the JSON receipt. Check `stdout_file_complete` and
`stderr_file_complete` before consuming those files. A truncated summary can still
have `success: true` when its complete raw file was synced and verified. Write or
capture failures remain explicit, and no additional output files are created by
default. See the [output contract](docs/CLI-TOOLS.md) for exact fields and restrictions.

Both raw paths are validated before creating either file. Reports, raw captures,
and restore destinations must not occupy protected or actively leased paths,
including ancestors of protected future paths. Raw captures cannot enter Git
internals, the policy file or reserved state, except an explicitly created
`.storageguard/logs/` directory. The command holds the project lock and rechecks
the current policy before external execution. These are report/recovery boundaries;
cleanup exclusions still do not control separately authorized application deployment.

During `backup create`, the selected live stdout/stderr files are explicitly
excluded from that operation's backup, so the backend cannot back up the logs it
is currently writing. During `backup restore`, a raw-output path that overlaps the
restore destination is rejected before either raw file is created. Previously
completed log files keep the normal configured backup policy.

Worktrunk, Agentdisk, Kondo, Czkawka, Dust, Git-Sizer, sccache, pnpm, uv and Cargo
are CLI-capable. Agentdisk and Kondo are audit/classification integrations, not
delegated deletion engines. Hyperfine adds repeatable benchmarks. Kopia, ZPAQFranz,
zstd, 7-Zip and rclone have CLI routes for specialist comparisons; a catalog entry
does not claim every upstream operation has been implemented in this wrapper.

## Exit codes and validation

| Code | Meaning |
| --- | --- |
| 0 | Requested operation completed; receipt inspection may report a valid partial or in-progress record |
| 2 | Invalid configuration/arguments, failed precondition, or operation error |
| 3 | Incomplete native audit |
| 4 | Inventory/budget gate or restored-content comparison did not pass |
| 5 | Cleanup or restore partially completed; inspect the local recovery receipt for unavailable files |
| 6 | External tool failed, timed out, was cancelled, output capture was incomplete, or a configured `doctor` probe failed |

```sh
cargo test --locked --release --all-targets --manifest-path crates/storageguard/Cargo.toml
cargo clippy --locked --all-targets --manifest-path crates/storageguard/Cargo.toml -- -D warnings
cargo fmt --manifest-path crates/storageguard/Cargo.toml -- --check
```

The package is a reusable Athena library and standalone CLI. It does not move,
clean, reconfigure or deploy any real project merely because it is built or tested.
Project-specific integration and release acceptance remain explicit.
