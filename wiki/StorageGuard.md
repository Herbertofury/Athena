# StorageGuard: development storage and recovery CLI

StorageGuard is Athena's reusable Rust library and standalone CLI for configurable
development storage policy. Rustic is the selected default recovery backend.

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

No cleanup, backup, hook installation or user-machine deployment happens simply
because these rules or this package exist. Project Constellation can consume the
JSON CLI; a graphical integration is separate work. Cleanup protection does not
block otherwise authorized development, deployment or testing.
