# StorageGuard 0.1.0

Portable Rust command-line storage governance and recovery orchestration, with
Rustic 0.12.0 as the selected default backend.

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

The native workflow requires Linux and Windows functional tests, strict lint,
release build, real Rustic backup/restore and binary smoke checks before attaching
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

This initial version requires quiescent nonparticipating writers for cleanup,
reports unknown physical free-space recovery honestly, and does not claim full
ACL/alternate-stream/xattr recovery verification, a graphical Constellation
integration, automatic backend pruning, or automatic fleet hook installation.
See docs/VALIDATION.md and the native CI receipt for measured scope and limitations.
