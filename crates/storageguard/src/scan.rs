use crate::{
    SCHEMA_VERSION,
    config::{Config, reserved, safe_relative},
    fsutil::{EntryKind, FileIdentity, SafeRoot, Snapshot},
};
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Entry {
    pub path: PathBuf,
    pub snapshot: Snapshot,
    pub classification: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Issue {
    pub path: PathBuf,
    pub reason: String,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Audit {
    pub schema_version: u32,
    pub root: PathBuf,
    pub root_identity: FileIdentity,
    pub complete: bool,
    pub logical_file_bytes: u64,
    pub unique_file_allocated_bytes: u64,
    pub allocation_unknown_files: u64,
    pub hardlinked_paths: u64,
    pub estimated_disposable_file_allocation_bytes: u64,
    pub actual_reclaimed_bytes: Option<u64>,
    pub budget_bytes: Option<u64>,
    pub budget_exceeded: bool,
    pub entries: Vec<Entry>,
    pub skipped: Vec<Issue>,
    pub errors: Vec<Issue>,
    pub accounting_note: String,
}

pub fn audit(config: &Config, paths: &[PathBuf], hash: bool, max_entries: usize) -> Result<Audit> {
    let root = SafeRoot::open(&config.dev_root)?;
    let mut output = Audit {schema_version:SCHEMA_VERSION,root:config.dev_root.clone(),root_identity:root.root_identity().clone(),
        complete:true,logical_file_bytes:0,unique_file_allocated_bytes:0,allocation_unknown_files:0,hardlinked_paths:0,
        estimated_disposable_file_allocation_bytes:0,actual_reclaimed_bytes:None,budget_bytes:config.budget_bytes,budget_exceeded:false,
        entries:vec![],skipped:vec![],errors:vec![],accounting_note:"File allocation only; excludes directory/filesystem overhead and skipped paths. Hardlinks counted once by identity. Reflinks, compression and snapshots can change physical sharing. Estimated disposable allocation is not guaranteed free-space recovery; unknown is never zero proof.".into()};
    let mut pending = if paths.is_empty() {
        root.list(Path::new(""))?
    } else {
        for p in paths {
            safe_relative(p)?;
        }
        paths.to_vec()
    };
    pending.sort();
    pending.reverse();
    let mut visited = BTreeSet::new();
    let mut identities = BTreeSet::new();
    while let Some(path) = pending.pop() {
        ensure!(!crate::cancelled(), "inventory cancelled");
        if !visited.insert(path.clone()) {
            continue;
        }
        if output.entries.len() >= max_entries {
            output.complete = false;
            output.errors.push(Issue {
                path,
                reason: "entry limit reached; inventory is incomplete and cannot authorize cleanup"
                    .into(),
            });
            break;
        }
        if config.protected(&config.dev_root.join(&path)) {
            output.skipped.push(Issue {
                path,
                reason: "excluded or deployment-protected path".into(),
            });
            continue;
        }
        let snapshot = match root.inspect(&path, hash) {
            Ok(s) => s,
            Err(e) => {
                output.complete = false;
                output.errors.push(Issue {
                    path,
                    reason: format!("{e:#}"),
                });
                continue;
            }
        };
        if snapshot.kind == EntryKind::Directory {
            match root.list(&path) {
                Ok(mut children) => {
                    children.sort();
                    children.reverse();
                    pending.extend(children)
                }
                Err(e) => {
                    output.complete = false;
                    output.errors.push(Issue {
                        path: path.clone(),
                        reason: format!("{e:#}"),
                    })
                }
            }
        } else {
            output.logical_file_bytes = output.logical_file_bytes.saturating_add(snapshot.len);
            if snapshot.nlink > 1 {
                output.hardlinked_paths += 1
            }
            if identities.insert(snapshot.identity.clone()) {
                match snapshot.allocated_bytes {
                    Some(bytes) => {
                        output.unique_file_allocated_bytes =
                            output.unique_file_allocated_bytes.saturating_add(bytes)
                    }
                    None => output.allocation_unknown_files += 1,
                }
                if config.disposable(&path) && snapshot.nlink == 1 {
                    output.estimated_disposable_file_allocation_bytes = output
                        .estimated_disposable_file_allocation_bytes
                        .saturating_add(snapshot.allocated_bytes.unwrap_or(0));
                }
            }
        }
        let classification = if reserved(&path) {
            "reserved"
        } else if config.disposable(&path) {
            "configured_disposable"
        } else {
            "retained"
        };
        output.entries.push(Entry {
            path,
            snapshot,
            classification: classification.into(),
        });
    }
    output.entries.sort_by(|a, b| a.path.cmp(&b.path));
    output.budget_exceeded = config
        .budget_bytes
        .is_some_and(|limit| output.unique_file_allocated_bytes > limit);
    Ok(output)
}

#[derive(Debug, Serialize)]
pub struct Comparison {
    pub schema_version: u32,
    pub source: PathBuf,
    pub restored: PathBuf,
    pub complete: bool,
    pub content_equal: bool,
    pub metadata_fidelity_verified: bool,
    pub matched_files: usize,
    pub differences: Vec<Issue>,
    pub note: String,
}

/// Compare complete selected trees by relative names, entry kind and SHA-256.
/// Identity differs after restore, and this is deliberately not an ACL/ADS audit.
pub fn compare(
    config: &Config,
    source: &Path,
    restored: &Path,
    max_entries: usize,
) -> Result<Comparison> {
    use crate::config::{overlaps, within};
    use std::collections::BTreeMap;
    let source = config.resolve(source)?;
    let restored = config.resolve(restored)?;
    ensure!(
        within(&source, &config.dev_root) && within(&restored, &config.dev_root),
        "comparison roots must be within the configured development root"
    );
    ensure!(
        !overlaps(&source, &restored),
        "select independent non-nested source and restored trees"
    );
    let scan_tree = |path: &Path| -> Result<Audit> {
        let mut scoped = config.clone();
        scoped.dev_root = path.to_path_buf();
        scoped.exclusions.clear();
        scoped.deployment_targets.clear();
        scoped.disposable_roots.clear();
        scoped.backup_root = None;
        audit(&scoped, &[], true, max_entries)
    };
    let a = scan_tree(&source)?;
    let b = scan_tree(&restored)?;
    let mut differences = vec![];
    let mut matched_files = 0;
    let left: BTreeMap<_, _> = a.entries.iter().map(|e| (&e.path, &e.snapshot)).collect();
    let right: BTreeMap<_, _> = b.entries.iter().map(|e| (&e.path, &e.snapshot)).collect();
    for (path, s) in &left {
        match right.get(path) {
            Some(t)
                if s.kind == t.kind
                    && (s.kind == EntryKind::Directory
                        || (s.len == t.len && s.sha256 == t.sha256)) =>
            {
                if s.kind == EntryKind::File {
                    matched_files += 1
                }
            }
            Some(_) => differences.push(Issue {
                path: (*path).clone(),
                reason: "entry kind or file content differs".into(),
            }),
            None => differences.push(Issue {
                path: (*path).clone(),
                reason: "missing from restored tree".into(),
            }),
        }
    }
    for path in right.keys() {
        if !left.contains_key(path) {
            differences.push(Issue {
                path: (*path).clone(),
                reason: "unexpected entry in restored tree".into(),
            });
        }
    }
    let complete = a.complete && b.complete;
    differences.extend(a.errors);
    differences.extend(b.errors);
    Ok(Comparison{schema_version:SCHEMA_VERSION,source,restored,complete,content_equal:complete&&differences.is_empty(),metadata_fidelity_verified:false,matched_files,differences,
        note:"Full names, regular-file bytes (SHA-256) and directory structure compared. Does not establish ACL/ADS/xattr/sparse-layout/timestamp/hardlink fidelity or snapshot consistency while writers are active; validate required metadata separately. No cleanup authorization is issued.".into()})
}
