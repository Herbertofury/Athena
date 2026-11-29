use crate::{
    SCHEMA_VERSION, STATE_DIR,
    config::{Config, overlaps, safe_relative},
    fsutil::{EntryKind, FileIdentity, SafeRoot, Snapshot},
    hash_json, now, read_json_file,
    scan::{self, Entry, Issue},
};
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeSet,
    io::Write,
    path::{Path, PathBuf},
};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Lease {
    pub id: String,
    pub owner: String,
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
    pub source: PathBuf,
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
        source: &'a Path,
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
            state: "restored", // longest of pending, staged, deleted, restored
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
    match root.inspect(path, false) {
        Ok(_) => root.atomic_replace(path, &bytes),
        Err(error) if is_missing(&error) => write_new(root, path, &bytes),
        Err(error) => Err(error).context("state file cannot be replaced safely"),
    }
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
    let fresh = scan::audit(
        c,
        &plan.payload.requested_paths,
        true,
        plan.payload.entries.len() + 1,
    )?;
    ensure!(
        fresh.complete
            && hash_json(&fresh.entries)? == hash_json(&plan.payload.entries)?
            && hash_json(&fresh.skipped)? == hash_json(&plan.payload.skipped)?,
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
            staged: stage.join(hash_json(&e.path)?),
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
            persist(&root, &receipt_path, &journal)?;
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
            persist(&root, &receipt_path, &journal)?;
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
                journal.removed_file_allocation_bytes =
                    journal.removed_file_allocation_bytes.saturating_add(
                        e.staged_snapshot
                            .as_ref()
                            .and_then(|snapshot| snapshot.allocated_bytes)
                            .unwrap_or(0),
                    );
                journal.entries[i].state = "deleted".into();
                persist(&root, &receipt_path, &journal)?;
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
    persist(&root, &receipt_path, &journal)?;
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

fn restore_inner(c: &Config, policy_path: Option<&Path>, receipt: &Path) -> Result<Journal> {
    let _lock = c.lock()?;
    let root = SafeRoot::open(&c.dev_root)?;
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
        journal.schema_version == SCHEMA_VERSION && journal.dev_root == c.dev_root,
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
    let stage = PathBuf::from(STATE_DIR)
        .join("quarantine")
        .join(&journal.plan_id);
    for entry in &journal.entries {
        safe_relative(&entry.source)?;
        safe_relative(&entry.staged)?;
        ensure!(
            entry.staged == stage.join(hash_json(&entry.source)?),
            "invalid staged path in receipt"
        );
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
                if is_missing(&err)
                    && matches!(e.state.as_str(), "pending" | "staged")
                    && root
                        .inspect(&e.source, true)
                        .is_ok_and(|s| same_contents(&s, &e.expected))
                {
                    journal.entries[i].state = "restored".into();
                    journal.status = "restoring".into();
                    persist(&root, &expected_receipt, &journal)?;
                    continue;
                }
                bail!("staged file unavailable; original receipt preserved: {err:#}")
            }
        };
        ensure!(
            same_contents(&observed, &e.expected),
            "quarantined identity or content changed; cannot restore automatically"
        );
        if journal.status != "restoring" {
            journal.status = "restoring".into();
            persist(&root, &expected_receipt, &journal)?;
        }
        let e = &journal.entries[i];
        root.stage_file(&e.staged, &e.source, &observed)
            .context("restore refused (destination must remain absent); quarantine preserved")?;
        journal.entries[i].state = "restored".into();
        persist(&root, &expected_receipt, &journal)?;
    }
    journal.status = if journal.entries.iter().any(|e| e.state == "deleted") {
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
                "pending" | "staged" | "deleted" | "restored"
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
            "staged" | "deleted" => ensure!(
                entry.staged_snapshot.is_some(),
                "receipt entry lacks its staged snapshot"
            ),
            _ => {}
        }
        if entry.state == "deleted" {
            ensure!(
                journal.action == Action::Delete,
                "quarantine receipt cannot declare deleted files"
            );
        }
    }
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
            journal
                .entries
                .iter()
                .all(|entry| matches!(entry.state.as_str(), "restored" | "deleted"))
                && journal.entries.iter().any(|entry| entry.state == "deleted"),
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
                entry.state = "restored".into();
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
