# StorageGuard: development storage and recovery CLI

StorageGuard is Athena's reusable Rust library and standalone CLI for configurable
development storage policy. Rustic is the selected default recovery backend.

[StorageGuard 0.2.0 portable release](https://github.com/Herbertofury/Athena/releases/tag/storageguard-v0.2.0)
adds measured complete-inventory improvements, stale-edit protection, confined
state I/O, stricter recovery receipts, literal backup exclusions and clearer CLI
failures. The same configured roots and cleanup approval model remain in place.

The second pass also protects the selected custom policy and current raw-output
files during backup, rejects restore/output collisions before creating files,
and rescues remaining files after an unlink/checkpoint interruption. Missing
entries have an explicit `unavailable` state without invented reclaimed-byte
totals. Receipts using that state require this 0.2 restorer or a compatible later
version; older 0.1 receipts remain readable.

Command-specific help explains action effects, preview defaults, restore
destinations, timeout consequences and recovery before execution. Exclusions are
editable; no installation location or deployment target is assumed.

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

Both native release jobs run the optimized release-profile tests and real Rustic
workflow through the executable that is packaged. Publication checks its SHA-256
against the native recovery receipt, validates the exact source-input assessment,
and reads back this live Wiki. The versioned release receipt records actual results.

No cleanup, backup, hook installation or user-machine deployment happens simply
because these rules or this package exist. Project Constellation can consume the
JSON CLI; a graphical integration is separate work. Cleanup protection does not
block otherwise authorized development, deployment or testing.
