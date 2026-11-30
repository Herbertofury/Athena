# StorageGuard 0.3.1

Patch release following 0.3.0. Executed restore operations now perform a full
repository data-integrity preflight and fail closed if the backend check fails,
times out, is cancelled or produces incomplete output. A failed preflight returns
a structured result with `restore_started: false`; no restore process is spawned.
This guards the known Rustic 0.12.0 damaged-pack panic path when corruption is
detectable by `check --read-data`.

The preflight reads the repository data and can add substantial time to restore
operations. It does not repair corruption or guarantee that restore will succeed
after a clean check. Native Linux and Windows acceptance and the actual published
release receipt are authoritative for this patch.

---

# StorageGuard 0.3.0

Portable Rust command-line storage governance and recovery orchestration, with
Rustic 0.12.0 as the selected default backend.

This version improves durable deletion progress, read-only command review and
lossless native-path reporting. It retains all existing commands, file entries,
hashes and cleanup authorization boundaries. These notes describe the 0.3.0
capabilities; the [validation record](https://github.com/Herbertofury/Athena/blob/main/crates/storageguard/docs/VALIDATION.md),
[performance evidence](https://github.com/Herbertofury/Athena/blob/main/crates/storageguard/docs/PERFORMANCE.md)
and actual native workflow run establish the tested scope and publication status.

## Changes from 0.2.0

- Add `storageguard --config <POLICY> receipt <RECEIPT>` to inspect every recorded
  entry and durable deletion progress without taking the operation lock or writing
  state. A valid inspection exits 0 even for partial or in-progress cleanup;
  restoration remains a separate operation that checks actual files and policy.
- For delete batches larger than 16 files, preserve a complete immutable schema-2
  barrier receipt and update a versioned, checksummed binary progress record after
  each unlink. The accompanying file is named `PLAN_ID.delete-progress.bin`.
  This avoids a full receipt rewrite per irreversible deletion while retaining
  every synchronization barrier, original identity, hash and recovery check.
  Handled-error and completed outcomes compact to a complete schema-1 receipt.
  Small batches retain standalone receipts. The full possible receipt must still
  fit the existing 64 MiB bound before any file moves.
- Allow `--stdout-file` and `--stderr-file` in `backup` and `tools run` previews.
  Preview validates the paths and shows the proposed destinations without creating
  them. Backup creation also previews the exact live-output exclusions; collisions,
  protected paths and active leases are checked before execution.
- Fix Rustic exclusions for literal Unicode whitespace. Selected policies and
  disposable names ending in whitespace stay out of snapshots while ordinary
  sibling names remain recoverable. The generated native fixture checks all 25
  Unix-supported White_Space suffixes and the 19 non-ASCII suffixes supported by
  ordinary Windows filenames, with exact restored membership and hashes.
- Reject selected policies inside controller-owned locks, leases, receipts,
  quarantine, caches, logs or the reserved Rustic profile; reject policies inside
  the recovery repository or occupying their configured password path. Legitimate
  custom policy locations and similarly named ordinary siblings remain supported.
- Preserve native Unix path bytes through configuration, audit, hash, gate, leases,
  plans and recovery. UTF-8 paths remain ordinary JSON strings; other native paths
  use strict platform-tagged hexadecimal objects. Windows unpaired-UTF-16 names
  are reported losslessly as unsupported audit errors. No replacement
  character is substituted for the filesystem identity.
- Serialize gate results directly so supported timestamps outside signed 64-bit
  nanoseconds remain valid JSON. Consumers must preserve integer precision.
  Public JSON/hash readers check cancellation, bound work to the observed length
  plus one growth-detection byte, and reject changed inputs.
- Extend native recovery acceptance with a deliberately corrupted synthetic pack.
  Official Rustic 0.12.0 returns a failed full-data check and aborts during the
  observed Linux restore; StorageGuard reports exit 6 and failed result flags,
  preserves original source and prior restoration, and successfully checks/restores
  after the deliberately modified fixture bytes are reverted. The upstream core
  fix in [PR #603](https://github.com/rustic-rs/rustic_core/pull/603) is not adopted
  into the pinned 0.12.0 backend. No automatic repair or backend switch is added.
- Require both native release jobs to use checksum-pinned public 0.2.0 executables
  for the previous-reader compatibility test. It checks rejection of active
  schema-2 state before changes and acceptance of compacted schema-1 receipts.
  The release verifier also requires all new Rustic proof fields and retains the
  exact packaged-executable hash binding.
- Bind the final optimizer assessment and its explicit performance qualifications
  into the external release receipt. Publication rechecks that binding, so the
  measured deletion benefit cannot silently replace unresolved cold wall/CPU
  costs or the executable-size increase with a blanket performance pass.

The existing 0.2.0 improvements remain: complete buffered inventory, verified
directory-handle reuse, stale-edit rejection, confined state I/O, bounded subprocess
execution, Unix proxy invocation names, interrupted-deletion recovery and truthful
partial-result exits. Its immutable
[release and source history](https://github.com/Herbertofury/Athena/releases/tag/storageguard-v0.2.0)
remain available alongside the earlier 0.1.0 baseline.

## Receipt and path compatibility

Use 0.3 or later to recover an interrupted schema-2 deletion. Keep its original
receipt and accompanying progress record together in the project's receipts
directory; `receipt` materializes the complete logical result without rewriting
either file. A completed schema-1 receipt is authoritative even when a small
diagnostic progress record remains. The previous 0.2 CLI rejects an active
schema-2 receipt rather than treating partially deleted files as merely staged.

Ordinary UTF-8 paths retain their previous representation. Encoded native-path
objects require a compatible 0.3-aware reader and are specific to their platform;
malformed, cross-platform and unsafe decoded paths are rejected. Older readers
cannot consume those objects even in a schema-1 policy or compacted receipt.
Completed receipts using ordinary paths and supported entry states retain the
existing compatibility. The `unavailable` recovery state introduced in 0.2 still
requires 0.2 or later; it never invents deleted-byte accounting.

External backend argument paths and exclusion patterns remain UTF-8-only, as do
raw-capture components relative to the development root. Native JSON support does
not establish backup fidelity for Windows names with unpaired UTF-16 units.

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
release proof tests, strict lint, actual previous-CLI compatibility, real Rustic
backup/restore and binary smoke checks before attaching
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

The existing 0.1.0 and 0.2.0 releases, source tags, assets and checksums remain available
as comparison/rollback baselines. No installed program or user policy is silently
replaced when this archive is downloaded. Unix `invoked_as` proxy metadata is an
additive policy field understood by 0.2.0; retain the earlier policy when reverting
a new proxy binding to 0.1.0. Active deletion progress and encoded native paths
have the separate reader requirements described above. Existing approval of an
exact batch and action remains sufficient; there are no new per-file prompts.
