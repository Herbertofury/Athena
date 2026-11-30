use crate::{
    SCHEMA_VERSION,
    config::{Config, reserved, safe_relative},
    fsutil::{EntryKind, FileIdentity, SafeRoot, Snapshot},
};
use anyhow::{Context, Result, ensure};
use cap_std::fs::Dir;
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeSet,
    ffi::OsString,
    path::{Path, PathBuf},
};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Entry {
    #[serde(with = "crate::native_path")]
    pub path: PathBuf,
    pub snapshot: Snapshot,
    pub classification: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Issue {
    #[serde(with = "crate::native_path")]
    pub path: PathBuf,
    pub reason: String,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Audit {
    pub schema_version: u32,
    #[serde(with = "crate::native_path")]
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

/// Validated directory handles are retained in a bounded traversal cache. Descendants are inspected
/// relative to these verified handles instead of reopening every ancestor for
/// every file. Paths remain the public inventory keys; mutation still reopens
/// and revalidates the exact approved selections independently.
const HELD_DIRECTORY_CACHE: usize = 64;

struct DirectoryFrame {
    path: PathBuf,
    dir: Option<Dir>,
    names: std::vec::IntoIter<OsString>,
    snapshot: Snapshot,
}

struct AuditWalk<'a> {
    config: &'a Config,
    root: &'a SafeRoot,
    output: Audit,
    visited: BTreeSet<PathBuf>,
    identities: BTreeSet<FileIdentity>,
    hash: bool,
    max_entries: usize,
    limit_reached: bool,
}

impl AuditWalk<'_> {
    fn directory_frame(
        &self,
        path: &Path,
        parent: Option<&Dir>,
        snapshot: &Snapshot,
    ) -> Result<DirectoryFrame> {
        let dir = match parent {
            Some(parent) => self.root.open_child_dir(
                parent,
                Path::new(
                    path.file_name()
                        .context("directory entry has no file name")?,
                ),
            )?,
            None => self.root.open_dir(path)?,
        };
        ensure!(
            self.root.inspect_dir(&dir)? == *snapshot,
            "directory changed before enumeration"
        );
        let names = self.root.list_dir(&dir)?;
        ensure!(
            self.root.inspect_dir(&dir)? == *snapshot,
            "directory changed during enumeration"
        );
        Ok(DirectoryFrame {
            path: path.to_owned(),
            dir: Some(dir),
            names: names.into_iter(),
            snapshot: snapshot.clone(),
        })
    }

    fn visit(&mut self, path: PathBuf, parent: Option<&Dir>) -> Result<Option<DirectoryFrame>> {
        ensure!(!crate::cancelled(), "inventory cancelled");
        if !self.visited.insert(path.clone()) {
            return Ok(None);
        }
        if self.visited.len() > self.max_entries {
            self.output.complete = false;
            self.output.errors.push(Issue {
                path,
                reason: "entry limit reached; inventory is incomplete and cannot authorize cleanup"
                    .into(),
            });
            self.limit_reached = true;
            return Ok(None);
        }
        if self.config.protected(&self.config.dev_root.join(&path)) {
            self.output.skipped.push(Issue {
                path,
                reason: "excluded or deployment-protected path".into(),
            });
            return Ok(None);
        }
        let inspected = match parent {
            Some(parent) => self.root.inspect_child(
                parent,
                Path::new(
                    path.file_name()
                        .context("directory entry has no file name")?,
                ),
                self.hash,
            ),
            None => self.root.inspect(&path, self.hash),
        };
        let snapshot = match inspected {
            Ok(s) => s,
            Err(e) => {
                self.output.complete = false;
                self.output.errors.push(Issue {
                    path,
                    reason: format!("{e:#}"),
                });
                return Ok(None);
            }
        };
        let disposable = self.config.disposable(&path);
        let frame = if snapshot.kind == EntryKind::Directory {
            match self.directory_frame(&path, parent, &snapshot) {
                Ok(frame) => Some(frame),
                Err(e) => {
                    self.output.complete = false;
                    self.output.errors.push(Issue {
                        path: path.clone(),
                        reason: format!("{e:#}"),
                    });
                    None
                }
            }
        } else {
            self.output.logical_file_bytes =
                self.output.logical_file_bytes.saturating_add(snapshot.len);
            if snapshot.nlink > 1 {
                self.output.hardlinked_paths += 1;
            }
            if self.identities.insert(snapshot.identity.clone()) {
                match snapshot.allocated_bytes {
                    Some(bytes) => {
                        self.output.unique_file_allocated_bytes = self
                            .output
                            .unique_file_allocated_bytes
                            .saturating_add(bytes)
                    }
                    None => self.output.allocation_unknown_files += 1,
                }
                if disposable && snapshot.nlink == 1 {
                    self.output.estimated_disposable_file_allocation_bytes = self
                        .output
                        .estimated_disposable_file_allocation_bytes
                        .saturating_add(snapshot.allocated_bytes.unwrap_or(0));
                }
            }
            None
        };
        let classification = if reserved(&path) {
            "reserved"
        } else if disposable {
            "configured_disposable"
        } else {
            "retained"
        };
        self.output.entries.push(Entry {
            path,
            snapshot,
            classification: classification.into(),
        });
        Ok(frame)
    }
}

#[cfg(windows)]
fn canonical_selection(config: &Config, root: &SafeRoot, path: &Path) -> PathBuf {
    // Inspect the original spelling first: canonicalization must not turn an
    // otherwise forbidden trailing-dot/ADS/link path into an accepted path.
    // Tying both spellings to the same snapshot also prevents a raced ambient
    // canonicalization from selecting a different file. Genuine hardlink names
    // and distinct names in case-sensitive directories retain their own paths.
    let resolved = (|| -> Result<PathBuf> {
        let before = root.inspect(path, false)?;
        let absolute = config.resolve(path)?;
        let relative = absolute.strip_prefix(&config.dev_root)?.to_path_buf();
        safe_relative(&relative)?;
        ensure!(
            root.inspect(&relative, false)? == before,
            "selection changed while resolving its canonical spelling"
        );
        Ok(relative)
    })();
    // Invalid/inaccessible selections still go through normal audit error
    // reporting; they cannot disappear merely because resolution failed.
    resolved.unwrap_or_else(|_| path.to_path_buf())
}

pub fn audit(config: &Config, paths: &[PathBuf], hash: bool, max_entries: usize) -> Result<Audit> {
    let root = SafeRoot::open(&config.dev_root)?;
    let output = Audit {schema_version:SCHEMA_VERSION,root:config.dev_root.clone(),root_identity:root.root_identity().clone(),
        complete:true,logical_file_bytes:0,unique_file_allocated_bytes:0,allocation_unknown_files:0,hardlinked_paths:0,
        estimated_disposable_file_allocation_bytes:0,actual_reclaimed_bytes:None,budget_bytes:config.budget_bytes,budget_exceeded:false,
        entries:vec![],skipped:vec![],errors:vec![],accounting_note:"File allocation only; excludes directory/filesystem overhead and skipped paths. Hardlinks counted once by identity. Reflinks, compression and snapshots can change physical sharing. Estimated disposable allocation is not guaranteed free-space recovery; unknown is never zero proof.".into()};
    let mut walk = AuditWalk {
        config,
        root: &root,
        output,
        visited: BTreeSet::new(),
        identities: BTreeSet::new(),
        hash,
        max_entries,
        limit_reached: false,
    };
    let mut selections = paths.to_vec();
    for path in &selections {
        safe_relative(path)?;
    }
    #[cfg(windows)]
    for path in &mut selections {
        *path = canonical_selection(config, &root, path);
    }
    selections.sort();
    selections.reverse();
    let mut frames = Vec::new();
    if paths.is_empty() {
        frames.push(walk.directory_frame(
            Path::new(""),
            None,
            &root.inspect(Path::new(""), false)?,
        )?);
    }
    loop {
        let next_frame = if let Some(frame) = frames.last_mut() {
            if frame.dir.is_none() {
                match root.open_dir(&frame.path).and_then(|dir| {
                    ensure!(
                        root.inspect_dir(&dir)? == frame.snapshot,
                        "directory changed while its handle was evicted"
                    );
                    Ok(dir)
                }) {
                    Ok(dir) => frame.dir = Some(dir),
                    Err(error) => {
                        walk.output.complete = false;
                        walk.output.errors.push(Issue {
                            path: frame.path.clone(),
                            reason: format!("{error:#}"),
                        });
                        frames.pop();
                        continue;
                    }
                }
            }
            match frame.names.next() {
                Some(name) => walk.visit(frame.path.join(name), frame.dir.as_ref())?,
                None => {
                    if let Err(error) = walk
                        .root
                        .inspect_dir(frame.dir.as_ref().context("directory handle missing")?)
                        .and_then(|snapshot| {
                            ensure!(
                                snapshot == frame.snapshot,
                                "directory changed while scanning descendants"
                            );
                            Ok(())
                        })
                    {
                        walk.output.complete = false;
                        walk.output.errors.push(Issue {
                            path: frame.path.clone(),
                            reason: format!("{error:#}"),
                        });
                    }
                    frames.pop();
                    continue;
                }
            }
        } else if let Some(path) = selections.pop() {
            walk.visit(path, None)?
        } else {
            break;
        };
        if walk.limit_reached {
            break;
        }
        if let Some(frame) = next_frame {
            if frames.len() >= HELD_DIRECTORY_CACHE {
                // Keep traversal depth independent of the process's descriptor
                // limit. Eviction releases only a handle, never an entry; the
                // unchanged directory is reopened and verified when resumed.
                let evict = frames.len() - HELD_DIRECTORY_CACHE;
                frames[evict].dir = None;
            }
            frames.push(frame);
        }
    }
    walk.output.entries.sort_by(|a, b| a.path.cmp(&b.path));
    walk.output.budget_exceeded = config
        .budget_bytes
        .is_some_and(|limit| walk.output.unique_file_allocated_bytes > limit);
    Ok(walk.output)
}

#[derive(Debug, Serialize)]
pub struct Comparison {
    pub schema_version: u32,
    #[serde(with = "crate::native_path")]
    pub source: PathBuf,
    #[serde(with = "crate::native_path")]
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
    // Audits already contain unique, sorted paths. Walk those slices directly
    // instead of allocating two additional indexes of the complete inventories.
    // Keep the established report order: source differences, unexpected restored
    // entries, then scan errors. Two linear passes need no auxiliary collection.
    let mut right = b.entries.iter().peekable();
    for entry in &a.entries {
        while right.peek().is_some_and(|other| other.path < entry.path) {
            right.next();
        }
        match right.peek().filter(|other| other.path == entry.path) {
            Some(other)
                if entry.snapshot.kind == other.snapshot.kind
                    && (entry.snapshot.kind == EntryKind::Directory
                        || (entry.snapshot.len == other.snapshot.len
                            && entry.snapshot.sha256 == other.snapshot.sha256)) =>
            {
                if entry.snapshot.kind == EntryKind::File {
                    matched_files += 1
                }
            }
            Some(_) => differences.push(Issue {
                path: entry.path.clone(),
                reason: "entry kind or file content differs".into(),
            }),
            None => differences.push(Issue {
                path: entry.path.clone(),
                reason: "missing from restored tree".into(),
            }),
        }
    }
    let mut left = a.entries.iter().peekable();
    for entry in &b.entries {
        while left.peek().is_some_and(|other| other.path < entry.path) {
            left.next();
        }
        if left.peek().is_none_or(|other| other.path != entry.path) {
            differences.push(Issue {
                path: entry.path.clone(),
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
