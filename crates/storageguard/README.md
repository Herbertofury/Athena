# StorageGuard

Rust CLI for one development root, one optional backup root, editable protection,
native disk inventory, agent leases, verified recovery commands, and exact reviewed
cleanup batches. **Rustic is the owner-selected default recovery backend.**

StorageGuard runs on demand and exits. It has no background polling, GUI requirement,
global installation step, assumed personal installation paths, or bundled cleanup
engines. Project Constellation can invoke this CLI and consume JSON; a Constellation
UI integration is not claimed by this package.

## Version 0.2.0

This release improves the same engine's complete-workload performance and closes
concrete storage and process-control defects. It retains the existing commands,
policy schema, default Rustic backend, and readable 0.1 recovery receipts.

- The scanner reuses verified directory handles and streams complete JSON through
  bounded buffers. It retains every entry and hash; a cache eviction reopens and
  verifies the directory instead of dropping its contents. Directory changes are
  reported as incomplete scans.
- Policy edits reject stale versions instead of overwriting another agent's edit.
  State reads, locks and writes use held directory capabilities; dangling links,
  hardlinked lock files, malformed leases and inconsistent receipts fail closed.
- Restore verifies recorded completed moves again and preserves interrupted 0.1
  recovery compatibility. Private journal JSON is compact; the complete possible
  receipt is checked against the reader's existing size bound before any move.
  A complete initial receipt supports recovery between checkpoints; reversible
  moves checkpoint in groups of at most 16, with phase, error and final flushes.
  Irreversible deletion retains a checkpoint after every file.
  A restore with permanently deleted or unavailable files reports their individual
  states in JSON and exits with 5.
- Recovery also handles interruption immediately after an irreversible unlink:
  an entry with unknown whereabouts is reported as `unavailable`, and the other
  verified files can still be restored. Missing files never invent reclaimed bytes.
- Rustic excludes this project's controller state, default and selected policy
  files, literal disposable paths, and the current operation's live raw captures.
  Nested policy/state templates and names containing glob characters survive the
  independent backup/restore test.
- Native executable provenance remains pinned through launch. Unix Cargo/Rustup
  aliases retain their invocation name, and configured tool failures give `doctor`
  a nonzero exit code. Argument errors are JSON and a closed output pipe does not
  cause a panic.
- Read-only `audit --path .` selects the complete configured root. Backup help
  lists supported actions, and incomplete restore arguments or invalid timeouts
  fail before loading policy or launching a backend. Restore comparisons reuse
  the already sorted inventories without allocating duplicate path indexes.
  Command help explains each backup action, preview versus execution, destination
  requirements, timeout consequences and budget behavior before activation.

See the [measured workloads and limitations](docs/PERFORMANCE.md),
[validation record](docs/VALIDATION.md), and
[versioned portable release](https://github.com/Herbertofury/Athena/releases/tag/storageguard-v0.2.0).

## Build and command discovery

```sh
cd crates/storageguard
cargo build --locked --release
./target/release/storageguard --help
./target/release/storageguard --version
./target/release/storageguard tools list
./target/release/storageguard backup --help
./target/release/storageguard tools run --help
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
cannot be placed inside a disposable root, and an existing policy cannot silently
switch its development root. Rebind an updated executable explicitly. Unix proxy
bindings may include the optional `invoked_as` field; an older 0.1 executable does
not understand that field, so preserve the previous policy if rolling back that
new binding. Other policy fields and recovery receipts retain schema version 1.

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
never overwritten during restoration:

```text
storageguard --config <POLICY.json> restore --receipt <DEV_ROOT/.storageguard/receipts/PLAN_ID.json>
```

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
readable recovery state is refused before any file moves. This release still
rewrites the full journal at durable progress points; very large cleanup batches
have quadratic journal work. It does not claim the scan speedup fixes that separate
cost. No automatic splitting changes the approved batch.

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
parent directories; existing files are never overwritten. With `--execute`, the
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
| 0 | Requested operation completed; inspect the JSON for measured scope |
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
