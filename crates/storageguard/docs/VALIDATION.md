# StorageGuard validation record

Implementation work: November 29, 2026. This record separates executed native
tests, researched command interfaces, and remaining platform/integration work.

## Executed locally

- Rust 1.100.1, with the checked-in Cargo lockfile; Linux native build/test.
- Final Linux suite: **51 passing tests**, plus the separately executed native
  Rustic round-trip test. Formatting, strict Clippy and all-target Windows GNU
  compilation passed. The exact native CI run remains the platform release gate.
- SHA-bound batch approval, changed bytes despite restored mtime, replaced inodes,
  changed trees/policy, explicit leases, hardlinks, no-clobber staging, real advisory
  locks, symlink roots/ancestors/leaves, FIFO rejection, malicious receipt paths,
  quarantine restoration, CLI configuration and inventory-budget failures.
- Real subprocess tests: exact arguments, hash mismatch before execution, nonzero
  exit, both output streams, overflow reporting, exact 384,002-byte raw output on each stream, timeout,
  cancellation, and descendant containment.
- Independent restored-tree comparison detects missing, extra and modified entries;
  it explicitly does not attest ACLs, alternate streams, sparse layout or every
  filesystem metadata property.
- Windows GNU target type-checking passed. This is not native Windows runtime proof.

## Real Rustic recovery evidence

The [machine-readable Linux receipt](../evidence/rustic-linux-roundtrip.json)
records a real Rustic 0.12.0 run through StorageGuard's command builder and runner.
It covers initialization, a fresh backup, unchanged incremental backup, full-data
integrity check, snapshot listing, nondestructive retention preview, fresh restore,
independent SHA-256 comparison, exact exclusions, a protected Unicode file, an empty
directory, and a wrong-password failure.

The fixture contains 20 regular files totaling 3,277,205 bytes. This is synthetic
functional evidence, not a representative performance ranking of backup products
or the user's mod collection. Single-run durations are diagnostic observations;
they do not establish statistical speed superiority. See the receipt for exact
versions, digests and observations. No real user data was cleaned or backed up.

Two concrete integration problems were repaired during implementation: using an
absolute Rustic backup source made anchored disposable-output exclusions ineffective;
using source `.` with the configured development root as cwd fixes that. Windows
information structures use a mix of BOOL and boolean fields; the target compilation
checks caught and corrected those API types.

## Source-backed tool choices

Rustic 0.12.0 is the owner-selected primary backend. The current release already
contains upstream fixes for concurrent prune behavior, restore traversal and partial
backup exit reporting; the wrapper uses the current release and never performs
implicit pruning. Restic remains an explicitly selected alternative. No automatic
switch to an older tool occurs because a platform is labeled experimental.

See [backend research](BACKUP-RESEARCH.md) and [CLI adapter coverage](CLI-TOOLS.md)
for official URLs, checked versions, actual wrapper coverage, and alternatives.
An upstream CLI recipe or a successful version probe is not a full integration test.

## Release and integration scope

The [native workflow](https://github.com/Herbertofury/Athena/blob/main/.github/workflows/storageguard.yml) runs Linux and
Windows functional tests, strict lint, release build, real checksum-pinned Rustic
backup/restore, binary smoke checks and artifact upload. Consult the actual run
status and exact source revision; merely adding this workflow does not prove it ran.

The reusable implementation is in Athena. Project Constellation can invoke the
structured CLI, but no Constellation graphical integration, all-repository hook
installation, user-machine deployment, cleanup, or full metadata restore acceptance
is claimed. Cleanup on Unix requires quiescent nonparticipating writers because
POSIX has no atomic conditional unlink operation. The journal supports process
interruption recovery, not a universal power-loss transaction.

## Final checkout

The [local validation receipt](../evidence/local-validation.json) records final
command outcomes and source digests. Optional Git, Dust, Kondo and Worktrunk CLI
smokes and the explicit Restic alternative are recorded alongside the primary
Rustic evidence. The [optimization assessment](../evidence/optimization-assessment.json)
and [stack inventory](../evidence/stack.json) document the required bounded review.

Native Windows execution and published artifact links remain pending until the
workflow completes. Its native release packages include their actual Rustic
round-trip receipt; a cross-compile is not substituted for that result.
