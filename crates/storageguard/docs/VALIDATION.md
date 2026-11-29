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
- Native Windows acceptance: **42 tests plus the real Rustic round trip passed**
  at revision `c495410687408af599018bcb310b05830d6537e2`, including exact
  rename/delete, quarantine/restore, Unicode names, locked/readonly files and
  junction/path-alias protections. Formatting, strict native lint, release build,
  executable smoke and single-folder packaging also passed on both platforms.
  [Successful native pipeline](https://github.com/Herbertofury/Athena/actions/runs/46292814885).
  An earlier native run caught a test-cleanup lint issue; the fixture now restores
  its saved original permissions without weakening strict lint.

## Real Rustic recovery evidence

The [machine-readable Linux receipt](../evidence/rustic-linux-roundtrip.json)
records a real Rustic 0.12.0 run through StorageGuard's command builder and runner.
The native Windows pipeline passed the same real backend test; both platform
packages include their own `rustic-round-trip.json` receipt.
It covers initialization, a fresh backup, unchanged incremental backup, full-data
integrity check, snapshot listing, nondestructive retention preview, fresh restore,
independent SHA-256 comparison, exact exclusions, a protected Unicode file, an empty
directory, and a wrong-password failure.

The fixture contains 20 regular files totaling 3,277,205 bytes. This is synthetic
functional evidence, not a representative performance ranking of backup products
or the user's mod collection. Single-run durations are diagnostic observations;
they do not establish statistical speed superiority. See the receipt for exact
versions, digests and observations. No real user data was cleaned or backed up.

The real workflow found and repaired the following integration defects:

- An absolute Rustic backup source made anchored disposable exclusions ineffective;
  source `.` with the configured development root as cwd restored correct exclusion.
- Windows prefix normalization queried an incomplete drive prefix; it now validates
  complete absolute roots and rejects junctions even before a nonexistent tail.
- A directory-only sharing option conflicted with the tool's own locked regular-file
  handle. Regular-file verification now uses compatible sharing while the mutation
  lock continues to block writes and deletion.
- The Win32 rename wrapper returned error 87 on native Windows. The native
  handle-relative rename API, correctly sized UTF-16 structure, explicit completion
  handling and exact status reporting passed all native filesystem regressions.
- Interrupted restore recovery now recognizes a verified file move completed before
  its journal update. Large CLI output can be preserved in explicit verified files.
- Athena's canonical documentation generator now preserves StorageGuard navigation.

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

Publication is conditional on the **entire** native workflow and Athena's existing
learning/build/browser workflow succeeding for the exact candidate. The
[versioned release](https://github.com/Herbertofury/Athena/releases/tag/storageguard-v0.1.0)
contains the actual Linux and Windows Rustic receipts, archive checksums and an
external schema-6 release receipt when those gates have completed. That receipt
identifies the exact source, successful jobs, artifact hashes and verified live Wiki
commit. Source code or a queued workflow alone does not establish publication.

The runtime fixes above are retained with regression tests; no functional checks
were disabled and no cleanup/restore test was replaced by a compile-only check.
