use crate::{
    SCHEMA_VERSION, STATE_DIR,
    config::{Config, overlaps, safe_relative},
    fsutil::{EntryKind, FileIdentity, SafeRoot, Snapshot},
    hash_json, now, read_json_file,
    scan::{self, Entry, Issue},
};
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeSet,
    io::{Read, Write},
    path::{Path, PathBuf},
};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Lease {
    pub id: String,
    pub owner: String,
    #[serde(with = "crate::native_path::vec")]
    pub paths: Vec<PathBuf>,
    pub created_unix: u64,
}

pub fn leases(c: &Config) -> Result<Vec<Lease>> {
    let root = SafeRoot::open(&c.dev_root)?;
    let path = Path::new(STATE_DIR).join("leases.json");
    let file = match root.read_regular_file(&path) {
        Ok(file) => file,
        Err(error) if is_missing(&error) => return Ok(vec![]),
        Err(error) => return Err(error).context("invalid lease state; cleanup refused"),
    };
    ensure!(
        crate::fsutil::snapshot_std_file(&file)?.nlink == 1,
        "lease state must not be hardlinked"
    );
    let list: Vec<Lease> = read_json_file(file)?;
    let mut ids = BTreeSet::new();
    for lease in &list {
        ensure!(
            !lease.id.trim().is_empty()
                && !lease.owner.trim().is_empty()
                && !lease.paths.is_empty()
                && ids.insert(&lease.id),
            "invalid or duplicate lease; repair lease state before cleanup"
        );
        for path in &lease.paths {
            safe_relative(path)?;
        }
    }
    Ok(list)
}

pub fn acquire(c: &Config, id: String, owner: String, paths: Vec<PathBuf>) -> Result<Lease> {
    ensure!(
        !id.trim().is_empty() && !owner.trim().is_empty() && !paths.is_empty(),
        "lease id, owner and paths are required"
    );
    for p in &paths {
        safe_relative(p)?;
    }
    let _lock = c.lock()?;
    let mut list = leases(c)?;
    ensure!(
        !list.iter().any(|l| l.id == id),
        "lease ID already exists; leases require explicit release"
    );
    let lease = Lease {
        id,
        owner,
        paths,
        created_unix: now(),
    };
    list.push(lease.clone());
    persist(
        &SafeRoot::open(&c.dev_root)?,
        &Path::new(STATE_DIR).join("leases.json"),
        &list,
    )?;
    Ok(lease)
}

pub fn release(c: &Config, id: &str, owner: &str) -> Result<()> {
    let _lock = c.lock()?;
    let mut list = leases(c)?;
    ensure!(
        list.iter().any(|l| l.id == id && l.owner == owner),
        "lease id/owner does not match"
    );
    list.retain(|l| l.id != id);
    persist(
        &SafeRoot::open(&c.dev_root)?,
        &Path::new(STATE_DIR).join("leases.json"),
        &list,
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, clap::ValueEnum)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    Quarantine,
    Delete,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Payload {
    pub policy_sha256: String,
    pub root_identity: FileIdentity,
    pub created_unix: u64,
    pub expires_unix: u64,
    pub action: Action,
    pub owner: String,
    pub reason: String,
    #[serde(with = "crate::native_path::vec")]
    pub requested_paths: Vec<PathBuf>,
    pub entries: Vec<Entry>,
    pub skipped: Vec<Issue>,
    pub estimated_file_allocation_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Plan {
    pub schema_version: u32,
    pub id: String,
    pub payload: Payload,
}

pub fn create(
    c: &Config,
    paths: Vec<PathBuf>,
    action: Action,
    owner: String,
    reason: String,
    max_entries: usize,
) -> Result<Plan> {
    let _lock = c.lock()?;
    ensure!(
        !paths.is_empty(),
        "select at least one explicit disposable path"
    );
    ensure!(
        !owner.trim().is_empty() && !reason.trim().is_empty(),
        "owner and disposal/recovery reason are required"
    );
    for p in &paths {
        safe_relative(p)?;
        ensure!(
            c.disposable(p),
            "path is not a configured disposable output or is protected: {}",
            p.display()
        );
    }
    check_leases(c, &paths)?;
    let report = scan::audit(c, &paths, true, max_entries)?;
    ensure!(
        report.complete,
        "selected tree could not be fully inspected: {}",
        serde_json::to_string(&report.errors)?
    );
    ensure!(
        report
            .entries
            .iter()
            .any(|e| e.snapshot.kind == EntryKind::File),
        "selection contains no files"
    );
    let mut file_identities = BTreeSet::new();
    for e in &report.entries {
        ensure!(
            c.disposable(&e.path),
            "selection includes reserved/unowned data: {}",
            e.path.display()
        );
        if e.snapshot.kind == EntryKind::File {
            ensure!(
                file_identities.insert(&e.snapshot.identity),
                "the same file is selected through multiple paths; use one unambiguous selection"
            );
            ensure!(
                e.snapshot.nlink == 1,
                "hardlinked files are audit-only in v1: {}",
                e.path.display()
            );
            ensure!(e.snapshot.sha256.is_some(), "missing file content digest");
        }
    }
    let time = now();
    let payload = Payload {
        policy_sha256: c.digest()?,
        root_identity: report.root_identity,
        created_unix: time,
        expires_unix: time + 3600,
        action,
        owner,
        reason,
        requested_paths: paths,
        entries: report.entries,
        skipped: report.skipped,
        estimated_file_allocation_bytes: report.estimated_disposable_file_allocation_bytes,
    };
    Ok(Plan {
        schema_version: SCHEMA_VERSION,
        id: hash_json(&payload)?,
        payload,
    })
}

fn check_leases(c: &Config, paths: &[PathBuf]) -> Result<()> {
    for l in leases(c)? {
        ensure!(
            !l.paths.iter().any(|p| paths.iter().any(|q| overlaps(p, q))),
            "active lease {} held by {} overlaps selection; explicit release is required",
            l.id,
            l.owner
        );
    }
    Ok(())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct JournalEntry {
    #[serde(with = "crate::native_path")]
    pub source: PathBuf,
    #[serde(with = "crate::native_path")]
    pub staged: PathBuf,
    pub expected: Snapshot,
    pub staged_snapshot: Option<Snapshot>,
    pub state: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Journal {
    pub schema_version: u32,
    pub plan_id: String,
    pub action: Action,
    #[serde(with = "crate::native_path")]
    pub dev_root: PathBuf,
    pub root_identity: FileIdentity,
    pub policy_sha256: String,
    pub approval_reference: String,
    pub started_unix: u64,
    pub status: String,
    pub entries: Vec<JournalEntry>,
    pub error: Option<String>,
    pub removed_file_allocation_bytes: u64,
    pub actual_reclaimed_bytes: Option<u64>,
    pub note: String,
}

// Only active, checkpoint-backed deletion receipts use schema 2. The complete
// materialized receipt still uses schema 1, preserving existing completed and
// legacy recovery records. Old readers must reject the active schema before
// moving files instead of silently ignoring progress kept outside that JSON.
const DELETE_PROGRESS_RECEIPT_SCHEMA: u32 = 2;
const DELETE_PROGRESS_BYTES: usize = 120;
const DELETE_PROGRESS_MAGIC: &[u8; 8] = b"SGDEL\0\0\x01";

#[derive(Debug, Clone, PartialEq, Eq)]
struct DeleteProgress {
    plan_sha256: [u8; 32],
    receipt_sha256: [u8; 32],
    deleted_entries: u64,
    removed_file_allocation_bytes: u64,
}

impl DeleteProgress {
    fn encode(&self) -> [u8; DELETE_PROGRESS_BYTES] {
        // Private fixed-size record: versioned magic, raw plan/base digests,
        // two little-endian counters, then SHA-256 of all preceding bytes.
        // No public receipt fields or recovery entries are omitted.
        let mut bytes = [0; DELETE_PROGRESS_BYTES];
        bytes[..8].copy_from_slice(DELETE_PROGRESS_MAGIC);
        bytes[8..40].copy_from_slice(&self.plan_sha256);
        bytes[40..72].copy_from_slice(&self.receipt_sha256);
        bytes[72..80].copy_from_slice(&self.deleted_entries.to_le_bytes());
        bytes[80..88].copy_from_slice(&self.removed_file_allocation_bytes.to_le_bytes());
        let checksum = Sha256::digest(&bytes[..88]);
        bytes[88..].copy_from_slice(&checksum);
        bytes
    }

    fn decode(bytes: &[u8; DELETE_PROGRESS_BYTES]) -> Result<Self> {
        ensure!(
            &bytes[..8] == DELETE_PROGRESS_MAGIC,
            "unsupported deletion checkpoint format/version"
        );
        ensure!(
            bytes[88..] == Sha256::digest(&bytes[..88])[..],
            "deletion checkpoint checksum mismatch"
        );
        let mut plan_sha256 = [0; 32];
        plan_sha256.copy_from_slice(&bytes[8..40]);
        let mut receipt_sha256 = [0; 32];
        receipt_sha256.copy_from_slice(&bytes[40..72]);
        let mut deleted_entries = [0; 8];
        deleted_entries.copy_from_slice(&bytes[72..80]);
        let mut allocation = [0; 8];
        allocation.copy_from_slice(&bytes[80..88]);
        Ok(Self {
            plan_sha256,
            receipt_sha256,
            deleted_entries: u64::from_le_bytes(deleted_entries),
            removed_file_allocation_bytes: u64::from_le_bytes(allocation),
        })
    }
}

fn plan_digest(plan_id: &str) -> Result<[u8; 32]> {
    let mut digest = [0; 32];
    hex::decode_to_slice(plan_id, &mut digest).context("invalid deletion checkpoint plan ID")?;
    Ok(digest)
}

fn receipt_digest(value: &impl Serialize) -> Result<[u8; 32]> {
    // Match hash_json's canonical bytes without allocating another full copy
    // of a potentially large staged receipt solely to hash it.
    struct HashWriter(Sha256);
    impl Write for HashWriter {
        // Serde emits many small fields; keep one shared SHA update path
        // instead of duplicating it at every inlined serialization call site.
        #[inline(never)]
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0.update(bytes);
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let mut writer = HashWriter(Sha256::new());
    serde_json::to_writer(&mut writer, value)?;
    Ok(writer.0.finalize().into())
}

fn deletion_progress_path(plan_id: &str) -> PathBuf {
    Path::new(STATE_DIR)
        .join("receipts")
        .join(format!("{plan_id}.delete-progress.bin"))
}

fn read_delete_progress(root: &SafeRoot, plan_id: &str) -> Result<DeleteProgress> {
    let mut file = root.read_regular_file(&deletion_progress_path(plan_id))?;
    let before = crate::fsutil::snapshot_std_file(&file)?;
    ensure!(
        before.nlink == 1 && before.len == DELETE_PROGRESS_BYTES as u64,
        "deletion checkpoint must be a singly-linked file of exactly 120 bytes"
    );
    ensure!(!crate::cancelled(), "deletion checkpoint read cancelled");
    let mut bytes = [0; DELETE_PROGRESS_BYTES];
    file.read_exact(&mut bytes)?;
    // Fixed stack storage plus one growth probe bounds even a concurrent appender.
    let mut probe = [0];
    ensure!(
        file.read(&mut probe)? == 0
            && !crate::cancelled()
            && before == crate::fsutil::snapshot_std_file(&file)?,
        "deletion checkpoint changed while reading or read was cancelled"
    );
    DeleteProgress::decode(&bytes)
}

fn materialize_delete_progress(root: &SafeRoot, journal: &mut Journal) -> Result<()> {
    ensure!(
        journal.schema_version == DELETE_PROGRESS_RECEIPT_SCHEMA
            && journal.action == Action::Delete
            && journal.status == "deleting"
            && journal.error.is_none()
            && journal.removed_file_allocation_bytes == 0
            && journal.entries.iter().all(|entry| entry.state == "staged"),
        "checkpoint-backed receipt must describe the complete staged deletion barrier"
    );
    let progress = read_delete_progress(root, &journal.plan_id).context(
        "active deletion checkpoint is unavailable or invalid; recovery state preserved",
    )?;
    ensure!(
        progress.plan_sha256 == plan_digest(&journal.plan_id)?
            && progress.receipt_sha256 == receipt_digest(journal)?,
        "deletion checkpoint does not match its original receipt"
    );
    let count =
        usize::try_from(progress.deleted_entries).context("deletion prefix is too large")?;
    ensure!(
        count <= journal.entries.len(),
        "deletion checkpoint exceeds the approved entry count"
    );
    let removed = journal.entries[..count].iter().fold(0u64, |sum, entry| {
        sum.saturating_add(
            entry
                .staged_snapshot
                .as_ref()
                .and_then(|snapshot| snapshot.allocated_bytes)
                .unwrap_or(0),
        )
    });
    ensure!(
        progress.removed_file_allocation_bytes == removed,
        "deletion checkpoint allocation does not match its exact deleted prefix"
    );
    for entry in &mut journal.entries[..count] {
        entry.state = "deleted".into();
    }
    journal.removed_file_allocation_bytes = removed;
    journal.schema_version = SCHEMA_VERSION;
    Ok(())
}

fn is_missing(error: &anyhow::Error) -> bool {
    error.chain().any(|cause| {
        cause
            .downcast_ref::<std::io::Error>()
            .is_some_and(|e| e.kind() == std::io::ErrorKind::NotFound)
    })
}

fn write_new(root: &SafeRoot, path: &Path, bytes: &[u8]) -> Result<()> {
    let mut file = root.create_file_new(path)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    root.sync_parent(path)
}

fn json_bytes(value: &impl Serialize) -> Result<Vec<u8>> {
    json_bytes_limited(value, crate::MAX_JSON_BYTES)
}

fn json_bytes_limited(value: &impl Serialize, limit: u64) -> Result<Vec<u8>> {
    // Private state retains every field, while avoiding indentation overhead on
    // each durable checkpoint. CLI responses and review plans remain pretty JSON.
    // Never replace a readable recovery receipt with one its parser cannot read.
    struct StateWriter {
        bytes: Vec<u8>,
        limit: u64,
    }
    impl Write for StateWriter {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            if bytes.len() as u64 > self.limit.saturating_sub(self.bytes.len() as u64) {
                return Err(std::io::Error::other(
                    "state JSON exceeds the 64 MiB recovery-read limit; existing state preserved",
                ));
            }
            self.bytes.extend_from_slice(bytes);
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let mut writer = StateWriter {
        bytes: Vec::new(),
        limit,
    };
    serde_json::to_writer(&mut writer, value)?;
    writer.write_all(b"\n")?;
    Ok(writer.bytes)
}

fn json_size(value: &impl Serialize) -> Result<u64> {
    struct Counter(u64);
    impl Write for Counter {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0 = self
                .0
                .checked_add(bytes.len() as u64)
                .ok_or_else(|| std::io::Error::other("serialized size overflow"))?;
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let mut counter = Counter(0);
    serde_json::to_writer(&mut counter, value)?;
    Ok(counter.0)
}

/// Bound completed and recoverable journal states without allocating a second
/// full journal. Rename preserves every field checked by same_contents; only
/// allocation and change-time need their widest numeric representations.
fn receipt_capacity_required(journal: &Journal) -> Result<u64> {
    #[derive(Serialize)]
    struct CompletedEntry<'a> {
        #[serde(serialize_with = "crate::native_path::serialize")]
        source: &'a Path,
        #[serde(serialize_with = "crate::native_path::serialize")]
        staged: &'a Path,
        expected: &'a Snapshot,
        staged_snapshot: &'a Snapshot,
        state: &'static str,
    }
    let mut bound = json_size(journal)?
        .checked_add(1)
        .context("receipt capacity overflow")?; // newline
    for entry in &journal.entries {
        let mut staged = entry.expected.clone();
        staged.allocated_bytes = Some(u64::MAX);
        staged.changed_ns = Some(i128::MIN);
        let completed = CompletedEntry {
            source: &entry.source,
            staged: &entry.staged,
            expected: &entry.expected,
            staged_snapshot: &staged,
            state: "unavailable", // longest supported per-file recovery state
        };
        let original_size = json_size(entry)?;
        let completed_size = json_size(&completed)?;
        bound = bound
            .checked_sub(original_size)
            .and_then(|value| value.checked_add(completed_size))
            .context("receipt capacity overflow")?;
    }
    let status = "partially_restored_deleted_files_unavailable";
    let status_size = json_size(&status)?;
    bound = bound
        .checked_sub(json_size(&journal.status)?)
        .and_then(|value| value.checked_add(status_size))
        .context("receipt capacity overflow")?;
    bound = bound
        .checked_sub(json_size(&journal.removed_file_allocation_bytes)?)
        .and_then(|value| value.checked_add(20)) // u64::MAX decimal length
        .context("receipt capacity overflow")?;
    // Leave room for detailed failure diagnostics. This is an explicit reserve,
    // not truncation: an even larger error is rejected by StateWriter before
    // replacement, preserving the preceding readable execution checkpoint.
    bound
        .checked_add(1024 * 1024)
        .context("receipt capacity overflow")
}

fn persist(root: &SafeRoot, path: &Path, value: &impl Serialize) -> Result<()> {
    let bytes = json_bytes(value)?;
    root.persist_file(path, &bytes)
        .context("state file cannot be persisted safely")
}

// The initial receipt records every source, staging path and expected hash.
// Recovery can reconstruct reversible moves after interruption even when their
// last per-entry state was not checkpointed. Bound that reconstruction work;
// phase transitions, errors and final results still receive complete durable
// checkpoints. Every irreversible deletion receives an immediate durable
// checkpoint, using a bounded prefix record for batches larger than this size.
const REVERSIBLE_CHECKPOINT_FILES: usize = 16;

#[cfg(test)]
thread_local! {
    static EXIT_AFTER_MOVES: std::cell::Cell<Option<usize>> = const { std::cell::Cell::new(None) };
    static EXIT_AFTER_UNLINKS: std::cell::Cell<Option<usize>> = const { std::cell::Cell::new(None) };
    static EXIT_AFTER_DELETE_CHECKPOINTS: std::cell::Cell<Option<usize>> = const { std::cell::Cell::new(None) };
    static EXIT_BEFORE_DELETION: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static EXIT_BEFORE_PROGRESS_BASE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static EXIT_BEFORE_COMPACTION: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static EXIT_AFTER_COMPACTION: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[cfg(test)]
fn after_reversible_move() {
    EXIT_AFTER_MOVES.with(|remaining| {
        if let Some(count) = remaining.get() {
            if count == 1 {
                std::process::exit(91);
            }
            remaining.set(Some(count - 1));
        }
    });
}

#[cfg(test)]
fn after_irreversible_unlink() {
    EXIT_AFTER_UNLINKS.with(|remaining| {
        if let Some(count) = remaining.get() {
            if count == 1 {
                std::process::exit(91);
            }
            remaining.set(Some(count - 1));
        }
    });
}

#[cfg(test)]
fn after_delete_checkpoint() {
    EXIT_AFTER_DELETE_CHECKPOINTS.with(|remaining| {
        if let Some(count) = remaining.get() {
            if count == 1 {
                std::process::exit(91);
            }
            remaining.set(Some(count - 1));
        }
    });
}

/// Only the caller that received genuine approval may supply the exact plan
/// digest and reference. A digest binds content; it is not proof of a human.
pub fn apply(
    c: &Config,
    policy_path: &Path,
    plan: &Plan,
    approval: &str,
    reference: &str,
) -> Result<Journal> {
    apply_with_receipt_limit(
        c,
        policy_path,
        plan,
        approval,
        reference,
        crate::MAX_JSON_BYTES,
    )
}

fn apply_with_receipt_limit(
    c: &Config,
    policy_path: &Path,
    plan: &Plan,
    approval: &str,
    reference: &str,
    receipt_limit: u64,
) -> Result<Journal> {
    let _lock = c.lock()?;
    ensure!(
        plan.schema_version == SCHEMA_VERSION,
        "unsupported plan schema"
    );
    ensure!(
        plan.id == hash_json(&plan.payload)? && approval == plan.id,
        "plan changed or approval digest does not match"
    );
    ensure!(
        !reference.trim().is_empty(),
        "genuine approval reference is required"
    );
    ensure!(
        plan.payload.created_unix <= now() && now() <= plan.payload.expires_unix,
        "plan is expired or from the future; audit and review again"
    );
    ensure!(
        plan.payload
            .expires_unix
            .checked_sub(plan.payload.created_unix)
            .is_some_and(|ttl| ttl <= 3600),
        "plan validity cannot exceed one hour"
    );
    ensure!(
        !plan.payload.owner.trim().is_empty() && !plan.payload.reason.trim().is_empty(),
        "plan owner and disposal/recovery reason are required"
    );
    ensure!(
        plan.payload.policy_sha256 == c.digest()?,
        "policy changed; review a new plan"
    );
    ensure!(
        Config::load(policy_path)?.digest()? == plan.payload.policy_sha256,
        "policy file changed; review a new plan"
    );
    ensure!(
        plan.payload
            .entries
            .iter()
            .any(|entry| entry.snapshot.kind == EntryKind::File),
        "plan contains no regular files"
    );
    ensure!(
        !plan.payload.requested_paths.is_empty(),
        "plan selection is empty"
    );
    for path in &plan.payload.requested_paths {
        safe_relative(path)?;
        ensure!(
            c.disposable(path),
            "plan selection is not disposable or is protected"
        );
    }
    check_leases(c, &plan.payload.requested_paths)?;
    let root = SafeRoot::open(&c.dev_root)?;
    ensure!(
        root.root_identity() == &plan.payload.root_identity,
        "development root identity changed"
    );
    // Audits count protected selections as visited paths too. Reserve one
    // extra path to detect growth beyond the complete reviewed inventory.
    let fresh_limit = plan
        .payload
        .entries
        .len()
        .checked_add(plan.payload.skipped.len())
        .and_then(|count| count.checked_add(1))
        .context("plan entry count overflow")?;
    let fresh = scan::audit(c, &plan.payload.requested_paths, true, fresh_limit)?;
    ensure!(
        fresh.complete
            && fresh.entries.len() == plan.payload.entries.len()
            && fresh
                .entries
                .iter()
                .zip(&plan.payload.entries)
                .all(|(a, b)| {
                    // Literal spelling is part of the approved payload. Path's
                    // component equality would normalize some distinct spellings.
                    a.path.as_os_str() == b.path.as_os_str()
                        && a.snapshot == b.snapshot
                        && a.classification == b.classification
                })
            && fresh.skipped.len() == plan.payload.skipped.len()
            && fresh
                .skipped
                .iter()
                .zip(&plan.payload.skipped)
                .all(|(a, b)| { a.path.as_os_str() == b.path.as_os_str() && a.reason == b.reason }),
        "selected tree changed; review a new plan"
    );
    let mut file_identities = BTreeSet::new();
    for e in &plan.payload.entries {
        safe_relative(&e.path)?;
        ensure!(
            c.disposable(&e.path),
            "entry is protected or not disposable"
        );
        ensure!(
            plan.payload
                .requested_paths
                .iter()
                .any(|p| crate::config::within(&e.path, p)),
            "entry outside selection"
        );
        if e.snapshot.kind == EntryKind::File {
            ensure!(
                file_identities.insert(&e.snapshot.identity),
                "the same file is selected through multiple paths; review one unambiguous selection"
            );
            ensure!(
                e.snapshot.nlink == 1 && e.snapshot.sha256.is_some(),
                "unverified file"
            );
        }
    }
    let stage = PathBuf::from(STATE_DIR).join("quarantine").join(&plan.id);
    let receipt_path = Path::new(STATE_DIR)
        .join("receipts")
        .join(format!("{}.json", plan.id));
    let mut journal=Journal{schema_version:SCHEMA_VERSION,plan_id:plan.id.clone(),action:plan.payload.action,dev_root:c.dev_root.clone(),root_identity:plan.payload.root_identity.clone(),
        policy_sha256:plan.payload.policy_sha256.clone(),approval_reference:reference.into(),started_unix:now(),status:"staging".into(),entries:vec![],error:None,removed_file_allocation_bytes:0,actual_reclaimed_bytes:None,
        note:"Exact regular files only. No recursive deletion. Unregistered writers must be quiescent; leases coordinate participating agents, not arbitrary processes. Allocation removed is not a measurement of volume free-space recovery.".into()};
    for e in &plan.payload.entries {
        if e.snapshot.kind != EntryKind::File {
            continue;
        }
        journal.entries.push(JournalEntry {
            source: e.path.clone(),
            staged: stage.join(hash_json(&crate::native_path::PathRef(&e.path))?),
            expected: e.snapshot.clone(),
            staged_snapshot: None,
            state: "pending".into(),
        });
    }
    let required = receipt_capacity_required(&journal)?;
    ensure!(
        required <= receipt_limit,
        "cleanup would require a recovery receipt capacity of at least {required} bytes (including a 1 MiB diagnostic reserve), exceeding the {receipt_limit}-byte JSON read limit; no files were moved or deleted; review a smaller explicit selection"
    );
    root.create_dir_all(Path::new(STATE_DIR))?;
    root.create_dir_all(&PathBuf::from(STATE_DIR).join("quarantine"))?;
    // Never replay a previously applied approval, even after all files were purged.
    root.create_dir_all(&PathBuf::from(STATE_DIR).join("receipts"))?;
    root.create_dir_all(&stage)?;
    write_new(&root, &receipt_path, &json_bytes(&journal)?)
        .context("plan receipt must be new; an existing receipt cannot authorize replay")?;
    let outcome = (|| -> Result<()> {
        for i in 0..journal.entries.len() {
            ensure!(
                !crate::cancelled(),
                "cleanup cancelled; staged files remain recoverable"
            );
            ensure!(
                Config::load(policy_path)?.digest()? == plan.payload.policy_sha256,
                "policy file changed during execution; remaining files preserved"
            );
            check_leases(c, &plan.payload.requested_paths)?;
            let entry = &journal.entries[i];
            let staged = root.stage_file(&entry.source, &entry.staged, &entry.expected)?;
            journal.entries[i].staged_snapshot = Some(staged);
            journal.entries[i].state = "staged".into();
            #[cfg(test)]
            after_reversible_move();
            if (i + 1) % REVERSIBLE_CHECKPOINT_FILES == 0 {
                persist(&root, &receipt_path, &journal)?;
            }
        }
        // Verify every staged file before starting the irreversible phase.
        for e in &journal.entries {
            ensure!(
                Some(root.inspect(&e.staged, true)?) == e.staged_snapshot,
                "staged file changed; preserved for recovery"
            );
        }
        if plan.payload.action == Action::Delete {
            journal.status = "deleting".into();
            let mut progress = if journal.entries.len() > REVERSIBLE_CHECKPOINT_FILES {
                journal.schema_version = DELETE_PROGRESS_RECEIPT_SCHEMA;
                let checkpoint = DeleteProgress {
                    plan_sha256: plan_digest(&journal.plan_id)?,
                    receipt_sha256: receipt_digest(&journal)?,
                    deleted_entries: 0,
                    removed_file_allocation_bytes: 0,
                };
                let checkpoint_path = deletion_progress_path(&journal.plan_id);
                // Publish a durable zero-prefix checkpoint before the base
                // receipt can require it. An interruption here leaves the old
                // standalone receipt authoritative; the orphan is harmless.
                write_new(&root, &checkpoint_path, &checkpoint.encode())?;
                #[cfg(test)]
                if EXIT_BEFORE_PROGRESS_BASE.get() {
                    std::process::exit(91);
                }
                Some((checkpoint_path, checkpoint))
            } else {
                None
            };
            persist(&root, &receipt_path, &journal)?;
            #[cfg(test)]
            if EXIT_BEFORE_DELETION.get() {
                std::process::exit(91);
            }
            for i in 0..journal.entries.len() {
                ensure!(
                    !crate::cancelled(),
                    "deletion cancelled; remaining staged files preserved"
                );
                ensure!(
                    Config::load(policy_path)?.digest()? == plan.payload.policy_sha256,
                    "policy file changed before deletion; remaining files preserved"
                );
                check_leases(c, &plan.payload.requested_paths)?;
                let e = &journal.entries[i];
                root.remove_staged_file(
                    &e.staged,
                    e.staged_snapshot
                        .as_ref()
                        .context("missing staged verification")?,
                )?;
                #[cfg(test)]
                after_irreversible_unlink();
                journal.removed_file_allocation_bytes =
                    journal.removed_file_allocation_bytes.saturating_add(
                        e.staged_snapshot
                            .as_ref()
                            .and_then(|snapshot| snapshot.allocated_bytes)
                            .unwrap_or(0),
                    );
                journal.entries[i].state = "deleted".into();
                if let Some((checkpoint_path, checkpoint)) = &mut progress {
                    checkpoint.deleted_entries = (i + 1) as u64;
                    checkpoint.removed_file_allocation_bytes =
                        journal.removed_file_allocation_bytes;
                    root.persist_file(checkpoint_path, &checkpoint.encode())
                        .context("deletion progress could not be checkpointed safely")?;
                } else {
                    persist(&root, &receipt_path, &journal)?;
                }
                #[cfg(test)]
                after_delete_checkpoint();
            }
        }
        Ok(())
    })();
    match outcome {
        Ok(()) => {
            journal.status = if plan.payload.action == Action::Delete {
                "deleted"
            } else {
                "quarantined"
            }
            .into()
        }
        Err(e) => {
            journal.status = "partial_failure".into();
            journal.error = Some(format!("{e:#}"));
        }
    }
    // The complete result makes the old progress checkpoint irrelevant. Keep
    // that small diagnostic record rather than adding a second deletion and
    // failure surface to the successful operation. Schema-1 readers ignore it.
    journal.schema_version = SCHEMA_VERSION;
    #[cfg(test)]
    if EXIT_BEFORE_COMPACTION.get() {
        std::process::exit(91);
    }
    persist(&root, &receipt_path, &journal)?;
    #[cfg(test)]
    if EXIT_AFTER_COMPACTION.get() {
        std::process::exit(91);
    }
    Ok(journal)
}

pub fn restore(c: &Config, receipt: &Path) -> Result<Journal> {
    restore_inner(c, None, receipt)
}

/// CLI recovery also binds the current policy file throughout the operation.
/// The original policy need not be unchanged since quarantine, but each restore
/// destination must remain disposable and unprotected under the current policy.
pub fn restore_checked(c: &Config, policy_path: &Path, receipt: &Path) -> Result<Journal> {
    restore_inner(c, Some(policy_path), receipt)
}

/// Read a complete logical receipt without creating state or moving files.
/// Active schema-2 deletion progress is materialized into the same schema-1
/// result as a completed receipt. This is recorded progress, not a fresh audit
/// of every source or staged file; restoration performs those content checks.
pub fn read_receipt(c: &Config, receipt: &Path) -> Result<Journal> {
    let root = SafeRoot::open(&c.dev_root)?;
    read_receipt_inner(c, &root, receipt)
}

fn read_receipt_inner(c: &Config, root: &SafeRoot, receipt: &Path) -> Result<Journal> {
    let receipt = crate::config::normalize(receipt, &std::env::current_dir()?)?;
    let relative_receipt = receipt
        .strip_prefix(&c.dev_root)
        .context("restore must use the original local execution receipt")?;
    ensure!(
        relative_receipt.parent() == Some(Path::new(STATE_DIR).join("receipts").as_path()),
        "receipt must be in the project's original receipts directory"
    );
    let receipt_file = root.read_regular_file(relative_receipt)?;
    ensure!(
        crate::fsutil::snapshot_std_file(&receipt_file)?.nlink == 1,
        "receipt must not be hardlinked"
    );
    let mut journal: Journal = read_json_file(receipt_file)?;
    ensure!(
        matches!(
            journal.schema_version,
            SCHEMA_VERSION | DELETE_PROGRESS_RECEIPT_SCHEMA
        ) && journal.dev_root == c.dev_root,
        "receipt belongs to another project/schema"
    );
    ensure!(
        root.root_identity() == &journal.root_identity,
        "root identity changed"
    );
    ensure!(valid_digest(&journal.plan_id), "invalid receipt plan ID");
    let expected_receipt = Path::new(STATE_DIR)
        .join("receipts")
        .join(format!("{}.json", journal.plan_id));
    ensure!(
        relative_receipt == expected_receipt,
        "restore must use the original local execution receipt"
    );
    validate_journal(&journal)?;
    if journal.schema_version == DELETE_PROGRESS_RECEIPT_SCHEMA {
        materialize_delete_progress(root, &mut journal)?;
        validate_journal(&journal)?;
    }
    let stage = PathBuf::from(STATE_DIR)
        .join("quarantine")
        .join(&journal.plan_id);
    for entry in &journal.entries {
        safe_relative(&entry.source)?;
        safe_relative(&entry.staged)?;
        ensure!(
            entry.staged == stage.join(hash_json(&crate::native_path::PathRef(&entry.source))?),
            "invalid staged path in receipt"
        );
    }
    Ok(journal)
}

fn restore_inner(c: &Config, policy_path: Option<&Path>, receipt: &Path) -> Result<Journal> {
    let _lock = c.lock()?;
    let root = SafeRoot::open(&c.dev_root)?;
    let mut journal = read_receipt_inner(c, &root, receipt)?;
    let expected_receipt = Path::new(STATE_DIR)
        .join("receipts")
        .join(format!("{}.json", journal.plan_id));
    for entry in &journal.entries {
        ensure!(
            c.disposable(&entry.source),
            "restore destination is no longer approved; review policy first"
        );
    }
    let paths = journal
        .entries
        .iter()
        .map(|e| e.source.clone())
        .collect::<Vec<_>>();
    let policy_digest = c.digest()?;
    let mut pending_updates = 0;
    let mut attempted_move = false;
    let outcome = (|| -> Result<()> {
        for i in 0..journal.entries.len() {
            ensure!(
                !crate::cancelled(),
                "restore cancelled; remaining files stay recoverable"
            );
            if let Some(path) = policy_path {
                ensure!(
                    Config::load(path)?.digest()? == policy_digest,
                    "policy changed during restore; remaining files preserved"
                );
            }
            check_leases(c, &paths)?;
            let e = &journal.entries[i];
            if e.state == "deleted" {
                ensure!(
                    root.inspect(&e.staged, false)
                        .is_err_and(|error| is_missing(&error)),
                    "deleted receipt entry still has staged data; inspect the receipt before recovery"
                );
                continue;
            }
            if e.state == "restored" {
                ensure!(
                    root.inspect(&e.source, true)
                        .is_ok_and(|s| same_contents(&s, &e.expected)),
                    "previously restored file is missing or changed; cannot reconfirm restoration"
                );
                ensure!(
                    root.inspect(&e.staged, false)
                        .is_err_and(|error| is_missing(&error)),
                    "restored receipt entry still has staged data; inspect the receipt before recovery"
                );
                continue;
            }
            let observed = match root.inspect(&e.staged, true) {
                Ok(s) => s,
                Err(err) => {
                    // Recovery can be interrupted after the no-overwrite rename
                    // but before the updated receipt is persisted. An unchanged
                    // file at its original location proves that entry recovered;
                    // rename changes ctime, so compare identity and file contents.
                    // Permission, link, and changed-file errors are never absence.
                    if is_missing(&err) {
                        let original = root.inspect(&e.source, true);
                        let recovered =
                            matches!(e.state.as_str(), "pending" | "staged" | "unavailable")
                                && original
                                    .as_ref()
                                    .is_ok_and(|snapshot| same_contents(snapshot, &e.expected));
                        // An authorized delete may be interrupted after unlink
                        // but before its durable receipt update. Absence proves
                        // neither deletion nor reclaimed space. Record unknown
                        // whereabouts explicitly and rescue the other verified
                        // entries instead of blocking all remaining recovery.
                        let unavailable = journal.action == Action::Delete
                            && matches!(e.state.as_str(), "staged" | "unavailable")
                            && original.as_ref().is_err_and(is_missing);
                        if recovered || unavailable {
                            journal.entries[i].state =
                                if recovered { "restored" } else { "unavailable" }.into();
                            let phase_changed = journal.status != "restoring";
                            journal.status = "restoring".into();
                            pending_updates += 1;
                            if phase_changed || pending_updates >= REVERSIBLE_CHECKPOINT_FILES {
                                persist(&root, &expected_receipt, &journal)?;
                                pending_updates = 0;
                            }
                            continue;
                        }
                    }
                    bail!("staged file unavailable; remaining data preserved: {err:#}")
                }
            };
            ensure!(
                same_contents(&observed, &e.expected),
                "quarantined identity or content changed; cannot restore automatically"
            );
            if journal.status != "restoring" {
                journal.status = "restoring".into();
                persist(&root, &expected_receipt, &journal)?;
                pending_updates = 0;
            }
            let e = &journal.entries[i];
            attempted_move = true;
            root.stage_file(&e.staged, &e.source, &observed).context(
                "restore refused (destination must remain absent); quarantine preserved",
            )?;
            journal.entries[i].state = "restored".into();
            pending_updates += 1;
            #[cfg(test)]
            after_reversible_move();
            if pending_updates >= REVERSIBLE_CHECKPOINT_FILES {
                persist(&root, &expected_receipt, &journal)?;
                pending_updates = 0;
            }
        }
        Ok(())
    })();
    if let Err(error) = outcome {
        // Preserve untouched rejected receipts exactly. Once recovery has made
        // or attempted progress, persist its complete current state before
        // returning a handled error; abrupt process exit uses reconciliation.
        if pending_updates != 0 || attempted_move {
            journal.status = "partial_failure".into();
            journal.error = Some(format!("{error:#}"));
            persist(&root, &expected_receipt, &journal)
                .with_context(|| format!("restore failed ({error:#}); checkpoint also failed"))?;
        }
        return Err(error);
    }
    journal.status = if journal
        .entries
        .iter()
        .any(|e| matches!(e.state.as_str(), "deleted" | "unavailable"))
    {
        "partially_restored_deleted_files_unavailable"
    } else {
        "restored"
    }
    .into();
    persist(&root, &expected_receipt, &journal)?;
    Ok(journal)
}

fn valid_digest(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

fn validate_journal(journal: &Journal) -> Result<()> {
    ensure!(!journal.entries.is_empty(), "receipt contains no files");
    ensure!(
        valid_digest(&journal.policy_sha256) && !journal.approval_reference.trim().is_empty(),
        "receipt is missing its policy or approval reference"
    );
    ensure!(
        journal.actual_reclaimed_bytes.is_none(),
        "receipt cannot assert unmeasured free-space recovery"
    );
    ensure!(
        matches!(
            journal.status.as_str(),
            "staging"
                | "deleting"
                | "quarantined"
                | "deleted"
                | "partial_failure"
                | "restoring"
                | "restored"
                | "partially_restored_deleted_files_unavailable"
        ),
        "unknown receipt status"
    );
    let mut sources = BTreeSet::new();
    let mut identities = BTreeSet::new();
    let mut removed_allocation = 0u64;
    let mut legacy_removed_allocation = 0u64;
    for entry in &journal.entries {
        ensure!(
            sources.insert(&entry.source) && identities.insert(&entry.expected.identity),
            "duplicate source or file identity in receipt"
        );
        ensure!(
            entry.expected.kind == EntryKind::File
                && entry.expected.nlink == 1
                && entry.expected.identity.volume == journal.root_identity.volume
                && entry.expected.sha256.as_deref().is_some_and(valid_digest),
            "receipt does not describe a verified regular file"
        );
        ensure!(
            matches!(
                entry.state.as_str(),
                "pending" | "staged" | "deleted" | "restored" | "unavailable"
            ),
            "unknown receipt entry state"
        );
        if let Some(staged) = &entry.staged_snapshot {
            ensure!(
                same_contents(staged, &entry.expected),
                "staged snapshot differs from the original approved file"
            );
        }
        match entry.state.as_str() {
            "pending" => ensure!(
                entry.staged_snapshot.is_none(),
                "pending receipt entry already has a staged snapshot"
            ),
            "staged" | "deleted" | "unavailable" => ensure!(
                entry.staged_snapshot.is_some(),
                "receipt entry lacks its staged snapshot"
            ),
            _ => {}
        }
        if matches!(entry.state.as_str(), "deleted" | "unavailable") {
            ensure!(
                journal.action == Action::Delete,
                "quarantine receipt cannot declare deleted or unavailable files"
            );
        }
        if entry.state == "deleted" {
            removed_allocation = removed_allocation.saturating_add(
                entry
                    .staged_snapshot
                    .as_ref()
                    .and_then(|snapshot| snapshot.allocated_bytes)
                    .unwrap_or(0),
            );
            // Schema-1 receipts produced by 0.1 recorded the approved source
            // allocation rather than the post-rename allocation. Both exact
            // documented sums are valid; arbitrary totals are not.
            legacy_removed_allocation = legacy_removed_allocation
                .saturating_add(entry.expected.allocated_bytes.unwrap_or(0));
        }
    }
    ensure!(
        journal.removed_file_allocation_bytes == removed_allocation
            || journal.removed_file_allocation_bytes == legacy_removed_allocation,
        "receipt removed-file allocation does not match its recorded deletions"
    );
    match journal.status.as_str() {
        "quarantined" => ensure!(
            journal.action == Action::Quarantine
                && journal
                    .entries
                    .iter()
                    .all(|entry| matches!(entry.state.as_str(), "staged" | "restored")),
            "invalid completed quarantine receipt"
        ),
        "deleted" => ensure!(
            journal.action == Action::Delete
                && journal.entries.iter().all(|entry| entry.state == "deleted"),
            "invalid completed deletion receipt"
        ),
        "restored" => ensure!(
            journal
                .entries
                .iter()
                .all(|entry| entry.state == "restored"),
            "invalid completed restore receipt"
        ),
        "partially_restored_deleted_files_unavailable" => ensure!(
            journal.entries.iter().all(|entry| matches!(
                entry.state.as_str(),
                "restored" | "deleted" | "unavailable"
            )) && journal
                .entries
                .iter()
                .any(|entry| matches!(entry.state.as_str(), "deleted" | "unavailable")),
            "invalid partial restore receipt"
        ),
        "deleting" => ensure!(
            journal.action == Action::Delete
                && journal
                    .entries
                    .iter()
                    .all(|entry| matches!(entry.state.as_str(), "staged" | "deleted")),
            "invalid in-progress deletion receipt"
        ),
        _ => {}
    }
    Ok(())
}

pub fn same_contents(a: &Snapshot, b: &Snapshot) -> bool {
    a.identity == b.identity
        && a.kind == b.kind
        && a.len == b.len
        && a.nlink == b.nlink
        && a.sha256 == b.sha256
        && a.modified_ns == b.modified_ns
}

#[cfg(test)]
mod checkpoint_tests {
    use super::*;
    use std::{fs, process::Command};

    struct Fixture {
        _temporary: tempfile::TempDir,
        config: Config,
        policy: PathBuf,
        plan: PathBuf,
        receipt: PathBuf,
        expected: Vec<(PathBuf, Vec<u8>)>,
    }

    impl Fixture {
        fn new(action: Action) -> Self {
            let temporary = tempfile::tempdir().unwrap();
            let dev = temporary.path().join("development");
            fs::create_dir_all(dev.join("output/protected")).unwrap();
            fs::write(dev.join("output/protected/keep"), b"protected sentinel").unwrap();
            fs::write(dev.join("source"), b"unselected sentinel").unwrap();
            let mut expected = Vec::new();
            for index in 0..(REVERSIBLE_CHECKPOINT_FILES * 2 + 1) {
                let path = PathBuf::from(format!("output/item-{index:03}"));
                let bytes =
                    format!("complete synthetic recoverable bytes for item {index}").into_bytes();
                fs::write(dev.join(&path), &bytes).unwrap();
                expected.push((path, bytes));
            }
            let mut config = Config::new("checkpoint-fixture".into(), &dev, None).unwrap();
            crate::config::set_path_list(&mut config, "disposable", true, &dev.join("output"))
                .unwrap();
            crate::config::set_path_list(
                &mut config,
                "exclusion",
                true,
                &dev.join("output/protected"),
            )
            .unwrap();
            let policy = dev.join(".storageguard.json");
            config.save_new(&policy).unwrap();
            let plan = create(
                &config,
                vec!["output".into()],
                action,
                "checkpoint-test".into(),
                "task-owned synthetic crash recovery proof".into(),
                100,
            )
            .unwrap();
            let receipt = config
                .state_dir()
                .join("receipts")
                .join(format!("{}.json", plan.id));
            let plan_path = dev.join("reviewed-plan.json");
            crate::write_new_json(&plan_path, &plan).unwrap();
            Self {
                _temporary: temporary,
                config,
                policy,
                plan: plan_path,
                receipt,
                expected,
            }
        }

        fn child(&self, action: &str, exit_after: Option<usize>) -> std::process::Output {
            let mut command = Command::new(std::env::current_exe().unwrap());
            command
                .args([
                    "--exact",
                    "plan::checkpoint_tests::checkpoint_child",
                    "--nocapture",
                    "--test-threads=1",
                ])
                .env("STORAGEGUARD_CHECKPOINT_TEST_POLICY", &self.policy)
                .env("STORAGEGUARD_CHECKPOINT_TEST_PLAN", &self.plan)
                .env("STORAGEGUARD_CHECKPOINT_TEST_RECEIPT", &self.receipt)
                .env("STORAGEGUARD_CHECKPOINT_TEST_ACTION", action)
                .env(
                    "STORAGEGUARD_CHECKPOINT_TEST_EXIT",
                    exit_after.unwrap_or(0).to_string(),
                );
            command.output().unwrap()
        }

        fn journal(&self) -> Journal {
            read_receipt(&self.config, &self.receipt).unwrap()
        }

        fn raw_journal(&self) -> Journal {
            crate::read_json(&self.receipt).unwrap()
        }

        fn progress_path(&self) -> PathBuf {
            self.config
                .dev_root
                .join(deletion_progress_path(&self.raw_journal().plan_id))
        }

        fn progress(&self) -> DeleteProgress {
            read_delete_progress(
                &SafeRoot::open(&self.config.dev_root).unwrap(),
                &self.raw_journal().plan_id,
            )
            .unwrap()
        }

        fn sentinels_unchanged(&self) {
            assert_eq!(
                fs::read(self.config.dev_root.join("output/protected/keep")).unwrap(),
                b"protected sentinel"
            );
            assert_eq!(
                fs::read(self.config.dev_root.join("source")).unwrap(),
                b"unselected sentinel"
            );
        }

        fn all_bytes_present(&self, journal: &Journal) {
            assert_eq!(journal.entries.len(), self.expected.len());
            for ((relative, bytes), entry) in self.expected.iter().zip(&journal.entries) {
                assert_eq!(relative, &entry.source);
                let source = self.config.dev_root.join(relative);
                let staged = self.config.dev_root.join(&entry.staged);
                assert_ne!(
                    source.exists(),
                    staged.exists(),
                    "exactly one recovery location must exist"
                );
                assert_eq!(
                    fs::read(if source.exists() { source } else { staged }).unwrap(),
                    *bytes
                );
            }
            self.sentinels_unchanged();
        }

        fn restored(&self) {
            let journal = self.journal();
            assert_eq!(journal.status, "restored");
            assert!(
                journal
                    .entries
                    .iter()
                    .all(|entry| entry.state == "restored")
            );
            self.all_bytes_present(&journal);
            for (relative, bytes) in &self.expected {
                assert_eq!(
                    fs::read(self.config.dev_root.join(relative)).unwrap(),
                    *bytes
                );
            }
        }
    }

    fn expect_code(output: std::process::Output, code: i32) {
        assert_eq!(
            output.status.code(),
            Some(code),
            "child stdout={} stderr={}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
    }

    // Only the test executable contains this entry point and the private crash
    // hooks. process::exit bypasses Drop and every normal error/final checkpoint;
    // recovery always runs in a different fresh process with no injected exit.
    #[test]
    fn checkpoint_child() {
        let Some(policy) = std::env::var_os("STORAGEGUARD_CHECKPOINT_TEST_POLICY") else {
            return;
        };
        let config = Config::load(Path::new(&policy)).unwrap();
        let exit_after: usize = std::env::var("STORAGEGUARD_CHECKPOINT_TEST_EXIT")
            .unwrap()
            .parse()
            .unwrap();
        let action = std::env::var("STORAGEGUARD_CHECKPOINT_TEST_ACTION").unwrap();
        if exit_after != 0 {
            if action == "delete-after-unlink" {
                EXIT_AFTER_UNLINKS.set(Some(exit_after));
            } else if action == "delete-after-checkpoint" {
                EXIT_AFTER_DELETE_CHECKPOINTS.set(Some(exit_after));
            } else {
                EXIT_AFTER_MOVES.set(Some(exit_after));
            }
        }
        let result = if action == "restore" {
            let receipt = std::env::var_os("STORAGEGUARD_CHECKPOINT_TEST_RECEIPT").unwrap();
            restore_checked(&config, Path::new(&policy), Path::new(&receipt))
        } else {
            EXIT_BEFORE_DELETION.set(action == "delete-barrier");
            EXIT_BEFORE_PROGRESS_BASE.set(action == "delete-before-progress-base");
            EXIT_BEFORE_COMPACTION.set(action == "delete-before-compaction");
            EXIT_AFTER_COMPACTION.set(action == "delete-after-compaction");
            let path = std::env::var_os("STORAGEGUARD_CHECKPOINT_TEST_PLAN").unwrap();
            let plan: Plan = crate::read_json(Path::new(&path)).unwrap();
            apply(
                &config,
                Path::new(&policy),
                &plan,
                &plan.id,
                "authorized synthetic checkpoint fixture",
            )
        };
        match result {
            Ok(journal) => assert!(
                matches!(
                    journal.status.as_str(),
                    "quarantined"
                        | "deleted"
                        | "restored"
                        | "partially_restored_deleted_files_unavailable"
                ),
                "unexpected result {journal:#?}"
            ),
            Err(error) => {
                eprintln!("expected or unexpected test worker failure: {error:#}");
                std::process::exit(92);
            }
        }
    }

    #[test]
    fn staging_crashes_reconcile_first_boundary_and_later_moves_before_any_deletion() {
        for count in [
            1,
            REVERSIBLE_CHECKPOINT_FILES,
            REVERSIBLE_CHECKPOINT_FILES + 1,
            REVERSIBLE_CHECKPOINT_FILES * 2 + 1,
        ] {
            let fixture = Fixture::new(Action::Delete);
            expect_code(fixture.child("apply", Some(count)), 91);
            let journal = fixture.journal();
            assert_eq!(journal.status, "staging");
            assert_eq!(
                journal
                    .entries
                    .iter()
                    .filter(|entry| entry.state == "staged")
                    .count(),
                (count - 1) / REVERSIBLE_CHECKPOINT_FILES * REVERSIBLE_CHECKPOINT_FILES
            );
            assert_eq!(
                journal
                    .entries
                    .iter()
                    .filter(|entry| fixture.config.dev_root.join(&entry.staged).exists())
                    .count(),
                count
            );
            assert!(journal.entries.iter().all(|entry| entry.state != "deleted"));
            fixture.all_bytes_present(&journal);
            expect_code(fixture.child("restore", None), 0);
            fixture.restored();
        }
    }

    #[test]
    fn deleting_phase_persists_every_staged_snapshot_before_the_first_unlink() {
        let fixture = Fixture::new(Action::Delete);
        expect_code(fixture.child("delete-barrier", None), 91);
        let journal = fixture.journal();
        assert_eq!(journal.status, "deleting");
        assert!(
            journal
                .entries
                .iter()
                .all(|entry| entry.state == "staged" && entry.staged_snapshot.is_some())
        );
        fixture.all_bytes_present(&journal);
        expect_code(fixture.child("restore", None), 0);
        fixture.restored();
    }

    #[test]
    fn deletion_progress_layout_is_fixed_endian_and_checksums_every_byte() {
        let progress = DeleteProgress {
            plan_sha256: [0x11; 32],
            receipt_sha256: [0x22; 32],
            deleted_entries: 0x0807_0605_0403_0201,
            removed_file_allocation_bytes: 0x100f_0e0d_0c0b_0a09,
        };
        let bytes = progress.encode();
        assert_eq!(bytes.len(), 120);
        assert_eq!(&bytes[..8], b"SGDEL\0\0\x01");
        assert_eq!(&bytes[8..40], &[0x11; 32]);
        assert_eq!(&bytes[40..72], &[0x22; 32]);
        assert_eq!(&bytes[72..88], &(1..=16).collect::<Vec<_>>());
        assert_eq!(DeleteProgress::decode(&bytes).unwrap(), progress);
        for index in 0..bytes.len() {
            let mut changed = bytes;
            changed[index] ^= 1;
            assert!(
                DeleteProgress::decode(&changed).is_err(),
                "corruption at offset {index} was accepted"
            );
        }
    }

    #[test]
    fn streaming_receipt_digest_matches_canonical_complete_and_escaped_fields() {
        let fixture = Fixture::new(Action::Delete);
        expect_code(fixture.child("delete-barrier", None), 91);
        let mut journal = fixture.raw_journal();
        assert_eq!(
            hex::encode(receipt_digest(&journal).unwrap()),
            hash_json(&journal).unwrap()
        );
        journal.dev_root = PathBuf::from("native-保留/quote\"/back\\slash/é");
        journal.approval_reference = "literal \"quote\", \\ slash, tab\t, LF\n and NUL\0".into();
        journal.note = "all bytes retained: \u{1f4be}\u{2003}".into();
        journal.error = Some("escaped diagnostic\r\n\t\u{0001}".into());
        journal.started_unix = u64::MAX;
        journal.entries[0].source = PathBuf::from("output/escaped\"-é-保留\n");
        journal.entries[0].expected.modified_ns = i128::MIN;
        journal.entries[0].expected.changed_ns = Some(i128::MAX);
        journal.entries[0].expected.allocated_bytes = None;
        journal.entries[0].staged_snapshot = None;
        assert_eq!(
            hex::encode(receipt_digest(&journal).unwrap()),
            hash_json(&journal).unwrap()
        );
    }

    #[test]
    fn streaming_receipt_digest_preserves_lossless_native_path_encoding() {
        #[cfg(unix)]
        let native = {
            use std::{ffi::OsString, os::unix::ffi::OsStringExt};
            PathBuf::from(OsString::from_vec(b"output/native-\xff".to_vec()))
        };
        #[cfg(windows)]
        let native = {
            use std::{ffi::OsString, os::windows::ffi::OsStringExt};
            PathBuf::from(OsString::from_wide(&[b'n' as u16, 0xd800]))
        };
        let fixture = Fixture::new(Action::Delete);
        expect_code(fixture.child("delete-barrier", None), 91);
        let mut journal = fixture.raw_journal();
        journal.entries[0].source = native;
        // Every current receipt path uses the lossless native serializer.
        // Both canonical digest implementations must succeed on exact bytes.
        assert_eq!(
            hex::encode(receipt_digest(&journal).unwrap()),
            hash_json(&journal).unwrap()
        );
    }

    #[test]
    fn delete_progress_is_bounded_and_read_only_inspection_materializes_every_record() {
        let fixture = Fixture::new(Action::Delete);
        expect_code(fixture.child("delete-after-checkpoint", Some(17)), 91);
        let base = fixture.raw_journal();
        assert_eq!(base.schema_version, DELETE_PROGRESS_RECEIPT_SCHEMA);
        assert_eq!(base.status, "deleting");
        assert_eq!(base.removed_file_allocation_bytes, 0);
        assert!(base.entries.iter().all(|entry| entry.state == "staged"));
        let receipt_bytes = fs::read(&fixture.receipt).unwrap();
        let checkpoint_path = fixture.progress_path();
        let checkpoint_bytes = fs::read(&checkpoint_path).unwrap();
        assert_eq!(checkpoint_bytes.len(), DELETE_PROGRESS_BYTES);
        let checkpoint = fixture.progress();
        assert_eq!(checkpoint.deleted_entries, 17);
        assert_eq!(
            hex::encode(checkpoint.receipt_sha256),
            hash_json(&base).unwrap()
        );
        assert_eq!(hex::encode(checkpoint.plan_sha256), base.plan_id);
        let lock_path = fixture.config.state_dir().join("operation.lock");
        fs::remove_file(&lock_path).unwrap();
        let journal = fixture.journal();
        assert_eq!(journal.schema_version, SCHEMA_VERSION);
        assert_eq!(journal.entries.len(), fixture.expected.len());
        for (index, entry) in journal.entries.iter().enumerate() {
            assert_eq!(entry.state, if index < 17 { "deleted" } else { "staged" });
        }
        assert_eq!(
            journal.removed_file_allocation_bytes,
            checkpoint.removed_file_allocation_bytes
        );
        assert!(
            !lock_path.exists(),
            "read-only inspection must not create a lock"
        );
        assert_eq!(fs::read(&fixture.receipt).unwrap(), receipt_bytes);
        assert_eq!(fs::read(&checkpoint_path).unwrap(), checkpoint_bytes);
        {
            let _writer_lock = fixture.config.lock().unwrap();
            assert_eq!(fixture.journal().entries.len(), fixture.expected.len());
        }
        expect_code(fixture.child("restore", None), 0);
        let recovered = fixture.journal();
        assert_eq!(
            recovered.status,
            "partially_restored_deleted_files_unavailable"
        );
        for (index, entry) in recovered.entries.iter().enumerate() {
            assert_eq!(entry.state, if index < 17 { "deleted" } else { "restored" });
        }
        fixture.sentinels_unchanged();
    }

    #[test]
    fn deletion_checkpoint_publication_orders_preserve_complete_recovery() {
        for action in ["delete-before-progress-base", "delete-barrier"] {
            let fixture = Fixture::new(Action::Delete);
            expect_code(fixture.child(action, None), 91);
            let raw = fixture.raw_journal();
            assert_eq!(
                raw.schema_version,
                if action == "delete-before-progress-base" {
                    SCHEMA_VERSION
                } else {
                    DELETE_PROGRESS_RECEIPT_SCHEMA
                }
            );
            let progress = fixture.progress();
            assert_eq!(progress.deleted_entries, 0);
            fixture.all_bytes_present(&fixture.journal());
            expect_code(fixture.child("restore", None), 0);
            fixture.restored();
        }
    }

    #[test]
    fn deletion_checkpoint_compaction_crashes_and_stale_sidecars_preserve_accounting() {
        for action in ["delete-before-compaction", "delete-after-compaction"] {
            let fixture = Fixture::new(Action::Delete);
            expect_code(fixture.child(action, None), 91);
            let raw = fixture.raw_journal();
            assert_eq!(
                raw.schema_version,
                if action == "delete-before-compaction" {
                    DELETE_PROGRESS_RECEIPT_SCHEMA
                } else {
                    SCHEMA_VERSION
                }
            );
            let before = fixture.journal();
            assert!(before.entries.iter().all(|entry| entry.state == "deleted"));
            assert_eq!(before.actual_reclaimed_bytes, None);
            if action == "delete-after-compaction" {
                // Once the complete schema-1 receipt is durable, an orphaned
                // progress file is never authoritative, even if damaged later.
                fs::write(fixture.progress_path(), b"stale damaged progress").unwrap();
            }
            expect_code(fixture.child("restore", None), 0);
            let recovered = fixture.journal();
            assert_eq!(
                recovered.status,
                "partially_restored_deleted_files_unavailable"
            );
            assert_eq!(
                recovered.removed_file_allocation_bytes,
                before.removed_file_allocation_bytes
            );
            assert!(
                recovered
                    .entries
                    .iter()
                    .all(|entry| entry.state == "deleted")
            );
            for entry in &recovered.entries {
                assert!(!fixture.config.dev_root.join(&entry.source).exists());
                assert!(!fixture.config.dev_root.join(&entry.staged).exists());
            }
            fixture.sentinels_unchanged();
        }
    }

    #[test]
    fn invalid_deletion_checkpoints_refuse_without_changing_receipt_or_recoverable_files() {
        let fixture = Fixture::new(Action::Delete);
        expect_code(fixture.child("delete-barrier", None), 91);
        let base = fixture.raw_journal();
        let receipt_bytes = fs::read(&fixture.receipt).unwrap();
        let checkpoint_path = fixture.progress_path();
        let original = fs::read(&checkpoint_path).unwrap();
        let original_value = fixture.progress();
        let mut cases = vec![
            vec![],
            b"{".to_vec(),
            original[..original.len() / 2].to_vec(),
            original[..original.len() - 1].to_vec(),
            [original.as_slice(), b"\0"].concat(),
        ];
        for index in [0, 7] {
            let mut changed = original_value.encode();
            changed[index] ^= 1;
            // A valid checksum cannot authorize an unknown format/version.
            let checksum = Sha256::digest(&changed[..88]);
            changed[88..].copy_from_slice(&checksum);
            cases.push(changed.to_vec());
        }
        for field in [
            "plan",
            "receipt",
            "count_max",
            "count_exceeded",
            "allocation",
        ] {
            let mut value_copy = original_value.clone();
            match field {
                "plan" => value_copy.plan_sha256[0] ^= 1,
                "receipt" => value_copy.receipt_sha256[0] ^= 1,
                "count_max" => value_copy.deleted_entries = u64::MAX,
                "count_exceeded" => value_copy.deleted_entries = base.entries.len() as u64 + 1,
                "allocation" => value_copy.removed_file_allocation_bytes = 1,
                _ => unreachable!(),
            }
            cases.push(value_copy.encode().to_vec());
        }
        for index in [8, 40, 72, 80, 88] {
            let mut changed = original.clone();
            changed[index] ^= 1;
            cases.push(changed);
        }
        for bytes in cases {
            fs::write(&checkpoint_path, &bytes).unwrap();
            assert!(read_receipt(&fixture.config, &fixture.receipt).is_err());
            expect_code(fixture.child("restore", None), 92);
            assert_eq!(fs::read(&checkpoint_path).unwrap(), bytes);
            assert_eq!(fs::read(&fixture.receipt).unwrap(), receipt_bytes);
            fixture.all_bytes_present(&base);
        }
        fs::remove_file(&checkpoint_path).unwrap();
        assert!(read_receipt(&fixture.config, &fixture.receipt).is_err());
        expect_code(fixture.child("restore", None), 92);
        assert!(!checkpoint_path.exists());
        assert_eq!(fs::read(&fixture.receipt).unwrap(), receipt_bytes);
        fixture.all_bytes_present(&base);
        fs::write(&checkpoint_path, original).unwrap();
        expect_code(fixture.child("restore", None), 0);
        fixture.restored();
    }

    #[test]
    fn changed_or_unsupported_checkpoint_base_is_rejected_before_recovery() {
        let fixture = Fixture::new(Action::Delete);
        expect_code(fixture.child("delete-barrier", None), 91);
        let base = fixture.raw_journal();
        let receipt_bytes = fs::read(&fixture.receipt).unwrap();
        let original: serde_json::Value = serde_json::from_slice(&receipt_bytes).unwrap();
        for (field, value) in [
            ("approval_reference", serde_json::json!("changed reference")),
            ("schema_version", serde_json::json!(3)),
            ("status", serde_json::json!("partial_failure")),
        ] {
            let mut changed = original.clone();
            changed[field] = value;
            let changed_bytes = serde_json::to_vec(&changed).unwrap();
            fs::write(&fixture.receipt, &changed_bytes).unwrap();
            assert!(read_receipt(&fixture.config, &fixture.receipt).is_err());
            expect_code(fixture.child("restore", None), 92);
            assert_eq!(fs::read(&fixture.receipt).unwrap(), changed_bytes);
            fixture.all_bytes_present(&base);
        }
        fs::write(&fixture.receipt, receipt_bytes).unwrap();
        expect_code(fixture.child("restore", None), 0);
        fixture.restored();
    }

    #[test]
    #[ignore = "requires an independently preserved 0.2.0 CLI in STORAGEGUARD_LEGACY_BIN"]
    fn previous_cli_rejects_active_progress_and_accepts_compacted_receipts() {
        let executable = std::env::var_os("STORAGEGUARD_LEGACY_BIN")
            .expect("set STORAGEGUARD_LEGACY_BIN to the verified 0.2.0 executable");
        let version = Command::new(&executable).arg("--version").output().unwrap();
        assert!(version.status.success());
        assert_eq!(
            String::from_utf8(version.stdout).unwrap().trim(),
            "storageguard 0.2.0"
        );
        let fixture = Fixture::new(Action::Delete);
        expect_code(fixture.child("delete-barrier", None), 91);
        let base = fixture.raw_journal();
        let receipt_bytes = fs::read(&fixture.receipt).unwrap();
        let progress_bytes = fs::read(fixture.progress_path()).unwrap();
        let result = Command::new(&executable)
            .arg("--config")
            .arg(&fixture.policy)
            .arg("restore")
            .arg("--receipt")
            .arg(&fixture.receipt)
            .output()
            .unwrap();
        assert_eq!(result.status.code(), Some(2));
        assert!(String::from_utf8_lossy(&result.stderr).contains("schema"));
        assert_eq!(fs::read(&fixture.receipt).unwrap(), receipt_bytes);
        assert_eq!(fs::read(fixture.progress_path()).unwrap(), progress_bytes);
        fixture.all_bytes_present(&base);
        expect_code(fixture.child("restore", None), 0);
        fixture.restored();

        let fixture = Fixture::new(Action::Delete);
        expect_code(fixture.child("delete-after-compaction", None), 91);
        assert_eq!(fixture.raw_journal().schema_version, SCHEMA_VERSION);
        let before = fixture.journal();
        let result = Command::new(&executable)
            .arg("--config")
            .arg(&fixture.policy)
            .arg("restore")
            .arg("--receipt")
            .arg(&fixture.receipt)
            .output()
            .unwrap();
        assert_eq!(result.status.code(), Some(5));
        let after: Journal = serde_json::from_slice(&result.stdout).unwrap();
        assert_eq!(after.status, "partially_restored_deleted_files_unavailable");
        assert_eq!(
            after.removed_file_allocation_bytes,
            before.removed_file_allocation_bytes
        );
        assert!(after.entries.iter().all(|entry| entry.state == "deleted"));
        fixture.sentinels_unchanged();
    }

    #[test]
    fn forged_consistent_deletion_prefix_cannot_hide_still_present_staged_files() {
        let fixture = Fixture::new(Action::Delete);
        expect_code(fixture.child("delete-barrier", None), 91);
        let base = fixture.raw_journal();
        let checkpoint_path = fixture.progress_path();
        let mut progress = fixture.progress();
        progress.deleted_entries = 1;
        progress.removed_file_allocation_bytes = base.entries[0]
            .staged_snapshot
            .as_ref()
            .unwrap()
            .allocated_bytes
            .unwrap_or(0);
        fs::write(&checkpoint_path, progress.encode()).unwrap();
        let before = fs::read(&fixture.receipt).unwrap();
        expect_code(fixture.child("restore", None), 92);
        assert_eq!(fs::read(&fixture.receipt).unwrap(), before);
        fixture.all_bytes_present(&base);
    }

    #[test]
    fn linked_deletion_checkpoint_is_rejected_without_touching_its_alias() {
        let fixture = Fixture::new(Action::Delete);
        expect_code(fixture.child("delete-barrier", None), 91);
        let base = fixture.raw_journal();
        let path = fixture.progress_path();
        let alias = fixture.config.dev_root.join("retained-checkpoint-alias");
        fs::hard_link(&path, &alias).unwrap();
        let original = fs::read(&alias).unwrap();
        assert!(read_receipt(&fixture.config, &fixture.receipt).is_err());
        expect_code(fixture.child("restore", None), 92);
        assert_eq!(fs::read(&alias).unwrap(), original);
        fixture.all_bytes_present(&base);
        fs::remove_file(alias).unwrap();
        expect_code(fixture.child("restore", None), 0);
        fixture.restored();
    }

    #[cfg(unix)]
    #[test]
    fn symlinked_deletion_checkpoint_is_never_followed() {
        use std::os::unix::fs::symlink;
        let fixture = Fixture::new(Action::Delete);
        expect_code(fixture.child("delete-barrier", None), 91);
        let base = fixture.raw_journal();
        let path = fixture.progress_path();
        let held = fixture.config.dev_root.join("held-checkpoint");
        fs::rename(&path, &held).unwrap();
        let original = fs::read(&held).unwrap();
        symlink(&held, &path).unwrap();
        assert!(read_receipt(&fixture.config, &fixture.receipt).is_err());
        expect_code(fixture.child("restore", None), 92);
        assert_eq!(fs::read(&held).unwrap(), original);
        fixture.all_bytes_present(&base);
        fs::remove_file(&path).unwrap();
        fs::rename(&held, &path).unwrap();
        expect_code(fixture.child("restore", None), 0);
        fixture.restored();
    }

    #[test]
    fn crash_after_unlink_restores_remaining_files_and_reports_unknown_whereabouts() {
        for removed in [
            1,
            REVERSIBLE_CHECKPOINT_FILES + 1,
            REVERSIBLE_CHECKPOINT_FILES * 2 + 1,
        ] {
            let fixture = Fixture::new(Action::Delete);
            expect_code(fixture.child("delete-after-unlink", Some(removed)), 91);
            let before = fixture.journal();
            assert_eq!(before.status, "deleting");
            assert_eq!(before.entries[removed - 1].state, "staged");
            for (index, entry) in before.entries.iter().enumerate() {
                assert!(!fixture.config.dev_root.join(&entry.source).exists());
                assert_eq!(
                    fixture.config.dev_root.join(&entry.staged).exists(),
                    index >= removed
                );
            }
            expect_code(fixture.child("restore", None), 0);
            let recovered = fixture.journal();
            assert_eq!(
                recovered.status,
                "partially_restored_deleted_files_unavailable"
            );
            assert_eq!(recovered.entries[removed - 1].state, "unavailable");
            assert_eq!(
                recovered.removed_file_allocation_bytes, before.removed_file_allocation_bytes,
                "absence must not invent additional removed allocation"
            );
            assert_eq!(recovered.actual_reclaimed_bytes, None);
            for (index, entry) in recovered.entries.iter().enumerate() {
                assert!(!fixture.config.dev_root.join(&entry.staged).exists());
                if index < removed - 1 {
                    assert_eq!(entry.state, "deleted");
                } else if index >= removed {
                    assert_eq!(entry.state, "restored");
                    assert_eq!(
                        fs::read(fixture.config.dev_root.join(&entry.source)).unwrap(),
                        fixture.expected[index].1
                    );
                }
            }
            fixture.sentinels_unchanged();
            // Repeated recovery remains partial, validates all restored bytes,
            // and never converts unknown whereabouts into proven deletion.
            expect_code(fixture.child("restore", None), 0);
            let repeated = fixture.journal();
            assert_eq!(repeated.status, recovered.status);
            assert_eq!(repeated.entries[removed - 1].state, "unavailable");
            assert_eq!(
                repeated.removed_file_allocation_bytes,
                recovered.removed_file_allocation_bytes
            );
        }
    }

    #[test]
    fn unknown_whereabouts_does_not_mean_deleted_and_returned_bytes_can_be_recovered() {
        let fixture = Fixture::new(Action::Delete);
        expect_code(fixture.child("delete-barrier", None), 91);
        let entry = fixture.journal().entries[0].clone();
        let staged = fixture.config.dev_root.join(&entry.staged);
        let held = fixture.config.dev_root.join("retained-outside-receipt");
        fs::rename(&staged, &held).unwrap();
        expect_code(fixture.child("restore", None), 0);
        let missing = fixture.journal();
        assert_eq!(missing.entries[0].state, "unavailable");
        assert_eq!(missing.removed_file_allocation_bytes, 0);
        assert_eq!(fs::read(&held).unwrap(), fixture.expected[0].1);
        assert!(
            missing.entries[1..]
                .iter()
                .all(|item| item.state == "restored")
        );
        fs::rename(&held, &staged).unwrap();
        expect_code(fixture.child("restore", None), 0);
        fixture.restored();
        assert_eq!(fixture.journal().removed_file_allocation_bytes, 0);
    }

    #[test]
    fn interrupted_delete_recovery_preserves_conflicting_original_work() {
        let fixture = Fixture::new(Action::Delete);
        expect_code(fixture.child("delete-after-unlink", Some(1)), 91);
        let before = fs::read(&fixture.receipt).unwrap();
        let entry = fixture.journal().entries[0].clone();
        let conflict = fixture.config.dev_root.join(&entry.source);
        fs::write(&conflict, b"new independent original work").unwrap();
        expect_code(fixture.child("restore", None), 92);
        assert_eq!(
            fs::read(&conflict).unwrap(),
            b"new independent original work"
        );
        assert_eq!(fs::read(&fixture.receipt).unwrap(), before);
        for item in &fixture.journal().entries[1..] {
            assert!(fixture.config.dev_root.join(&item.staged).exists());
            assert!(!fixture.config.dev_root.join(&item.source).exists());
        }
        fixture.sentinels_unchanged();
    }

    #[test]
    fn restore_crashes_reconcile_first_boundary_and_later_moves_in_a_fresh_process() {
        for count in [
            1,
            REVERSIBLE_CHECKPOINT_FILES,
            REVERSIBLE_CHECKPOINT_FILES + 1,
        ] {
            let fixture = Fixture::new(Action::Quarantine);
            expect_code(fixture.child("apply", None), 0);
            expect_code(fixture.child("restore", Some(count)), 91);
            let journal = fixture.journal();
            assert_eq!(journal.status, "restoring");
            assert_eq!(
                journal
                    .entries
                    .iter()
                    .filter(|entry| entry.state == "restored")
                    .count(),
                (count - 1) / REVERSIBLE_CHECKPOINT_FILES * REVERSIBLE_CHECKPOINT_FILES
            );
            assert_eq!(
                fixture
                    .expected
                    .iter()
                    .filter(|(path, _)| fixture.config.dev_root.join(path).exists())
                    .count(),
                count
            );
            fixture.all_bytes_present(&journal);
            expect_code(fixture.child("restore", None), 0);
            fixture.restored();
        }
    }

    #[test]
    fn handled_midbatch_conflict_checkpoints_progress_without_overwriting_the_destination() {
        let fixture = Fixture::new(Action::Quarantine);
        expect_code(
            fixture.child("apply", Some(REVERSIBLE_CHECKPOINT_FILES + 1)),
            91,
        );
        let entry = fixture.journal().entries[1].clone();
        let source = fixture.config.dev_root.join(&entry.source);
        fs::write(&source, b"independent destination must survive").unwrap();
        expect_code(fixture.child("restore", None), 92);
        let journal = fixture.journal();
        assert_eq!(journal.status, "partial_failure");
        assert_eq!(journal.entries[0].state, "restored");
        assert_eq!(journal.entries[1].state, "staged");
        assert_eq!(
            fs::read(&source).unwrap(),
            b"independent destination must survive"
        );
        assert_eq!(
            fs::read(fixture.config.dev_root.join(&entry.staged)).unwrap(),
            fixture.expected[1].1
        );
        fixture.sentinels_unchanged();
        // Remove only the deliberately injected synthetic conflict. The same
        // durable receipt then finishes recovery without discarding any bytes.
        fs::remove_file(&source).unwrap();
        expect_code(fixture.child("restore", None), 0);
        fixture.restored();
    }

    #[test]
    fn crash_recovery_rejects_changed_staged_and_uncheckpointed_restored_contents() {
        for already_moved_back in [false, true] {
            let fixture = Fixture::new(Action::Quarantine);
            if already_moved_back {
                expect_code(fixture.child("apply", None), 0);
                expect_code(
                    fixture.child("restore", Some(REVERSIBLE_CHECKPOINT_FILES + 1)),
                    91,
                );
            } else {
                expect_code(
                    fixture.child("apply", Some(REVERSIBLE_CHECKPOINT_FILES + 1)),
                    91,
                );
            }
            let entry = fixture.journal().entries[REVERSIBLE_CHECKPOINT_FILES].clone();
            let changed = fixture.config.dev_root.join(if already_moved_back {
                &entry.source
            } else {
                &entry.staged
            });
            fs::write(
                &changed,
                b"changed bytes must be preserved for manual inspection",
            )
            .unwrap();
            expect_code(fixture.child("restore", None), 92);
            assert_eq!(
                fs::read(changed).unwrap(),
                b"changed bytes must be preserved for manual inspection"
            );
            assert!(
                !fixture
                    .config
                    .dev_root
                    .join(if already_moved_back {
                        &entry.staged
                    } else {
                        &entry.source
                    })
                    .exists()
            );
            fixture.sentinels_unchanged();
            let journal = fixture.journal();
            assert_ne!(journal.status, "restored");
        }
    }
}

#[cfg(test)]
mod capacity_tests {
    use super::*;
    use std::fs;

    fn fixture() -> (tempfile::TempDir, Config, PathBuf, Plan) {
        let temporary = tempfile::tempdir().unwrap();
        let dev = temporary.path().join("development");
        fs::create_dir_all(dev.join("output")).unwrap();
        fs::write(
            dev.join("output/space 日本語"),
            b"entire recoverable contents",
        )
        .unwrap();
        let mut config = Config::new("capacity-fixture".into(), &dev, None).unwrap();
        crate::config::set_path_list(&mut config, "disposable", true, &dev.join("output")).unwrap();
        let policy = dev.join(".storageguard.json");
        config.save_new(&policy).unwrap();
        let plan = create(
            &config,
            vec!["output".into()],
            Action::Quarantine,
            "fixture".into(),
            "synthetic disposable bytes".into(),
            100,
        )
        .unwrap();
        (temporary, config, policy, plan)
    }

    #[test]
    fn receipt_capacity_guard_refuses_before_creating_execution_state_or_moving_files() {
        let (_temporary, config, policy, plan) = fixture();
        let error = apply_with_receipt_limit(
            &config,
            &policy,
            &plan,
            &plan.id,
            "fixture authorization",
            1024,
        )
        .unwrap_err();
        assert!(error.to_string().contains("no files were moved or deleted"));
        assert!(!config.state_dir().join("receipts").exists());
        assert!(!config.state_dir().join("quarantine").exists());
        assert_eq!(
            fs::read(config.dev_root.join("output/space 日本語")).unwrap(),
            b"entire recoverable contents"
        );
    }

    #[test]
    fn capacity_bound_contains_all_real_completed_states_and_full_diagnostics_reserve() {
        let (_temporary, config, policy, plan) = fixture();
        let mut journal =
            apply(&config, &policy, &plan, &plan.id, "fixture authorization").unwrap();
        let bound = receipt_capacity_required(&journal).unwrap();
        for status in [
            "quarantined",
            "deleting",
            "deleted",
            "partial_failure",
            "restoring",
            "restored",
            "partially_restored_deleted_files_unavailable",
        ] {
            journal.status = status.into();
            journal.removed_file_allocation_bytes = u64::MAX;
            for entry in &mut journal.entries {
                entry.state = "unavailable".into();
                let mut staged = entry.expected.clone();
                staged.allocated_bytes = Some(u64::MAX);
                staged.changed_ns = Some(i128::MIN);
                entry.staged_snapshot = Some(staged);
            }
            // Account for string quotes replacing null, keeping total JSON
            // diagnostic expansion at exactly the reserved one MiB.
            journal.error = Some("x".repeat(1024 * 1024 + 2));
            let bytes = json_bytes(&journal).unwrap();
            assert!(bytes.len() as u64 <= bound);
            let parsed: Journal = serde_json::from_slice(&bytes).unwrap();
            assert_eq!(parsed.entries[0].source, journal.entries[0].source);
            assert_eq!(parsed.error, journal.error);
        }
    }

    #[test]
    fn compact_state_preserves_every_value_and_refuses_overflow_without_truncation() {
        let value = serde_json::json!({"unicode":"日本語", "escaped":"line\nquote\"", "entries":[{"id":1}, {"id":2}], "unbounded_status_text":"whole text"});
        let bytes = json_bytes(&value).unwrap();
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&bytes).unwrap(),
            value
        );
        assert!(bytes.len() < serde_json::to_vec_pretty(&value).unwrap().len());
        assert!(json_bytes_limited(&value, bytes.len() as u64 - 1).is_err());
        assert_eq!(
            json_bytes_limited(&value, bytes.len() as u64).unwrap(),
            bytes
        );
    }
}
