# StorageGuard 0.2.0

Portable Rust command-line storage governance and recovery orchestration, with
Rustic 0.12.0 as the selected default backend.

This release improves complete native inventory and output performance while
retaining all entries, hashes and existing commands. It also repairs concrete
state, recovery, backup-exclusion and process-control defects found during the
adversarial review. See [performance evidence](https://github.com/Herbertofury/Athena/blob/main/crates/storageguard/docs/PERFORMANCE.md) and
[validation](https://github.com/Herbertofury/Athena/blob/main/crates/storageguard/docs/VALIDATION.md) for the exact comparison scope and tested outcomes.

## Changes from 0.1.0

- A second review bounds native file verification against continuously growing
  inputs and checks cancellation during directory enumeration. Receipt accounting
  rejects inconsistent removed-allocation totals while accepting authentic 0.1
  source-allocation accounting.
- Interrupted deletion can recover remaining verified entries when one unlink
  was not yet recorded. Its `unavailable` state means unknown whereabouts, adds
  no inferred removed bytes, and preserves partial-recovery exit 5 and conflicts.
- Backups exclude custom-named selected policies and their own live raw-output
  files. Restore/output collisions fail before file creation. Real native backend
  tests and the release verifier require these exact regression proofs.
- Command discovery lists valid backup actions; first-use policy errors provide
  a concrete initialization path; read-only `audit --path .` works without
  expanding the cleanup selector contract. Restore comparison avoids two
  redundant path-index allocations while preserving complete result ordering.
- Reuse verified directory handles, check directory stability and buffer complete
  JSON output. Explicit scan bounds count failed/protected paths as visited work.
- Reject stale policy edits, linked/special state files, malformed leases and
  inconsistent recovery receipts; preserve interrupted 0.1 restoration records.
- Keep complete private journals in compact JSON and refuse a batch before any
  mutation when its completed receipt would exceed the existing reader limit.
  Batch reversible-move checkpoints while keeping the complete initial manifest,
  phase/error/final barriers, per-file verification and filesystem synchronization;
  retain every irreversible-deletion checkpoint. Injected abrupt-process exits
  exercise recovery between persisted checkpoints.
  Report partial restoration of a deletion receipt with exit code 5 as well as
  the complete JSON record of unavailable files.
- Preserve nested state/policy templates in Rustic backups and match disposable
  paths literally even when names contain glob metacharacters. Keep cleanup
  protection separate from backup inclusion and authorized deployment.
- Pin native executable identity through process creation, preserve Unix native
  proxy invocation names, improve Linux process/pipe readiness handling, and
  validate all raw log destinations before creating files.
- Surface configured-tool failures through `doctor` exit code 6, return structured
  argument errors, and handle closed output pipes without a panic.
- Test real Rustic recovery through the exact release-profile CLI and require
  its binary hash to match the packaged executable. Retain release provenance
  rejection tests and exact input coverage for all optimization source files.

## Preserved capabilities

- Configurable development/backup roots, exclusions, deployment protections,
  disposable outputs, file-allocation budget, retention and executable bindings.
- Native JSON audit, hardlink-aware allocation accounting, no-follow traversal,
  task leases and CI/task gates.
- Exact, expiring, hash-bound reviewed batches; quarantine, verified exact-file
  deletion, local recovery journals and no-overwrite restoration.
- Rustic backup, full-data check, snapshot listing, fresh restore, retention
  preview and explicit compression configuration. Restic is an optional adapter.
- Optional CLI tool catalog, bounded process execution, cancellation and verified
  executable hashes. No GUI or continuously running service.

The native workflow requires Linux and Windows release-profile functional tests,
release proof tests, strict lint, real Rustic backup/restore and binary smoke checks before attaching
the archives. Each archive contains one top-level `StorageGuard` folder with the executable,
guide, first-party license, dependency notices, validation documentation and native Rustic test receipt. Archive
SHA-256 files are separate assets. Rustic itself is configured separately from
the official distribution; it is not silently installed or bundled.

## Publication and evidence

After both native jobs pass, a push to `main` may publish the first prerelease for
the version in `Cargo.toml`. An existing release or a version tag pointing to a
different commit is preserved and causes main-push publication to skip. An
unpublished tag at the exact candidate commit may resume publication without
changing that tag. A push of an explicit `storageguard-vVERSION`
tag may publish only when the tag matches the Cargo version and points to the
exact tested commit; an existing release is never replaced. A new version requires
a deliberate version bump. Tags and assets are never force-updated or overwritten.

Before publication, the release job independently reads back both native job
conclusions and requires a successful Athena learning checks push run for the
exact candidate commit, including generated-content freshness and its mandatory
browser checks. A successful feature-branch run at that same commit is valid;
an earlier commit's result is not. It verifies archive and bundled executable hashes, checks the packaged
exact package file set and guide/license/notices/docs/evidence, and clones the actual public Wiki. Its `StorageGuard.md`
must byte-match `wiki/StorageGuard.md` from the candidate and the live `Home.md`
must link to it. A missing or stale live Wiki blocks publication even when its
repository source exists. The existing Athena Wiki workflow publishes source
updates independently; it is not assumed to have succeeded.

The release attaches a schema-version-6 receipt generated outside the candidate
commit. It records the exact candidate and parent baseline, native job URLs,
artifact hashes, recorded optimization assessments and stack decisions, actual
published Wiki commit, and known limits. Athena's release receipt validator checks
its structure after the real evidence checks; structural validity alone does not
prove execution. If tag creation succeeds but later publication fails, the tag is
retained. A rerun can recover only while no release exists and the tag still
resolves to the exact tested candidate; the complete evidence gates run again.

Read README.md for setup and exact commands. No personal drive letters or
installation paths are compiled into the program. The tool never starts cleanup
just because it is launched. A cleanup plan digest binds data; the caller must
still obtain genuine user approval before supplying it to `apply`.

This version requires quiescent nonparticipating writers for cleanup,
reports unknown physical free-space recovery honestly, and does not claim full
ACL/alternate-stream/xattr recovery verification, a graphical Constellation
integration, automatic backend pruning, or automatic fleet hook installation.
See docs/VALIDATION.md and the native CI receipt for measured scope and limitations.

The existing 0.1.0 release, source tag, assets and checksums remain available as
the comparison/rollback baseline. No installed program or user policy is silently
replaced when this archive is downloaded. Unix `invoked_as` proxy metadata is an
additive policy field understood by 0.2.0; retain the earlier policy when reverting
a new proxy binding to 0.1.0.
