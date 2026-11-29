use crate::{
    SCHEMA_VERSION, STATE_DIR,
    config::{Config, overlaps, safe_relative},
    fsutil::{EntryKind, FileIdentity, SafeRoot, Snapshot},
    hash_json, now, read_json,
    scan::{self, Entry, Issue},
    write_new_json,
};
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, OpenOptions},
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
    let path = c.state_dir().join("leases.json");
    if !path.exists() {
        return Ok(vec![]);
    }
    read_json(&path)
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
    persist(&c.state_dir().join("leases.json"), &list)?;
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
    persist(&c.state_dir().join("leases.json"), &list)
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
    for e in &report.entries {
        ensure!(
            c.disposable(&e.path),
            "selection includes reserved/unowned data: {}",
            e.path.display()
        );
        if e.snapshot.kind == EntryKind::File {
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
pub struct JournalEntry {
    pub source: PathBuf,
    pub staged: PathBuf,
    pub expected: Snapshot,
    pub staged_snapshot: Option<Snapshot>,
    pub state: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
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

fn persist(path: &Path, value: &impl Serialize) -> Result<()> {
    let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
    let mut f = OpenOptions::new().create_new(true).write(true).open(&tmp)?;
    f.write_all(&serde_json::to_vec_pretty(value)?)?;
    f.write_all(b"\n")?;
    f.sync_all()?;
    drop(f);
    fs::rename(&tmp, path)?;
    Ok(())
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
        plan.payload.policy_sha256 == c.digest()?,
        "policy changed; review a new plan"
    );
    ensure!(
        Config::load(policy_path)?.digest()? == plan.payload.policy_sha256,
        "policy file changed; review a new plan"
    );
    ensure!(!plan.payload.entries.is_empty(), "empty plan");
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
                e.snapshot.nlink == 1 && e.snapshot.sha256.is_some(),
                "unverified file"
            );
        }
    }
    let stage = PathBuf::from(STATE_DIR).join("quarantine").join(&plan.id);
    ensure_dir(&root, Path::new(STATE_DIR))?;
    ensure_dir(&root, &PathBuf::from(STATE_DIR).join("quarantine"))?;
    // Never replay a previously applied approval, even after all files were purged.
    root.open_dir(Path::new(STATE_DIR))?
        .create_dir("receipts")
        .or_else(|e| {
            if e.kind() == std::io::ErrorKind::AlreadyExists {
                Ok(())
            } else {
                Err(e)
            }
        })?;
    root.open_dir(&PathBuf::from(STATE_DIR).join("receipts"))?;
    let receipt_path = c
        .state_dir()
        .join("receipts")
        .join(format!("{}.json", plan.id));
    ensure!(
        !receipt_path.exists(),
        "this plan already has an execution receipt; inspect or restore it"
    );
    ensure_dir(&root, &stage)?;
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
    write_new_json(&receipt_path, &journal)?;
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
            persist(&receipt_path, &journal)?;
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
            persist(&receipt_path, &journal)?;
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
                journal.removed_file_allocation_bytes = journal
                    .removed_file_allocation_bytes
                    .saturating_add(e.expected.allocated_bytes.unwrap_or(0));
                journal.entries[i].state = "deleted".into();
                persist(&receipt_path, &journal)?;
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
    persist(&receipt_path, &journal)?;
    Ok(journal)
}

pub fn restore(c: &Config, receipt: &Path) -> Result<Journal> {
    let _lock = c.lock()?;
    let mut journal: Journal = read_json(receipt)?;
    ensure!(
        journal.schema_version == SCHEMA_VERSION && journal.dev_root == c.dev_root,
        "receipt belongs to another project/schema"
    );
    let root = SafeRoot::open(&c.dev_root)?;
    ensure!(
        root.root_identity() == &journal.root_identity,
        "root identity changed"
    );
    let expected_receipt = c
        .state_dir()
        .join("receipts")
        .join(format!("{}.json", journal.plan_id));
    ensure!(
        fs::canonicalize(receipt)? == fs::canonicalize(&expected_receipt)?,
        "restore must use the original local execution receipt"
    );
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
    check_leases(
        c,
        &journal
            .entries
            .iter()
            .map(|e| e.source.clone())
            .collect::<Vec<_>>(),
    )?;
    for i in 0..journal.entries.len() {
        if matches!(journal.entries[i].state.as_str(), "deleted" | "restored") {
            continue;
        }
        let e = &journal.entries[i];
        let observed = match root.inspect(&e.staged, true) {
            Ok(s) => s,
            Err(err) => {
                let missing = err.chain().any(|cause| {
                    cause
                        .downcast_ref::<std::io::Error>()
                        .is_some_and(|io| io.kind() == std::io::ErrorKind::NotFound)
                });
                // Recovery can be interrupted after the no-overwrite rename
                // but before the updated receipt is persisted. An unchanged
                // file at its original location proves that entry recovered;
                // rename changes ctime, so compare identity and file contents.
                // Permission, link, and changed-file errors are never absence.
                if missing
                    && matches!(e.state.as_str(), "pending" | "staged")
                    && root
                        .inspect(&e.source, true)
                        .is_ok_and(|s| same_contents(&s, &e.expected))
                {
                    journal.entries[i].state = "restored".into();
                    persist(&expected_receipt, &journal)?;
                    continue;
                }
                bail!("staged file unavailable; original receipt preserved: {err:#}")
            }
        };
        ensure!(
            same_contents(&observed, &e.expected),
            "quarantined identity or content changed; cannot restore automatically"
        );
        root.stage_file(&e.staged, &e.source, &observed)
            .context("restore refused (destination must remain absent); quarantine preserved")?;
        journal.entries[i].state = "restored".into();
        persist(&expected_receipt, &journal)?;
    }
    journal.status = if journal.entries.iter().any(|e| e.state == "deleted") {
        "partially_restored_deleted_files_unavailable"
    } else {
        "restored"
    }
    .into();
    persist(&expected_receipt, &journal)?;
    Ok(journal)
}

pub fn same_contents(a: &Snapshot, b: &Snapshot) -> bool {
    a.identity == b.identity
        && a.kind == b.kind
        && a.len == b.len
        && a.nlink == b.nlink
        && a.sha256 == b.sha256
        && a.modified_ns == b.modified_ns
}

fn ensure_dir(root: &SafeRoot, path: &Path) -> Result<()> {
    safe_relative(path)?;
    let mut parent = PathBuf::new();
    for component in path.components() {
        let dir = root.open_dir(&parent)?;
        match dir.create_dir(component.as_os_str()) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e.into()),
        }
        parent.push(component);
        root.open_dir(&parent)?;
    }
    Ok(())
}
