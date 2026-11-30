use crate::fsutil::SafeRoot;
use crate::{SCHEMA_VERSION, STATE_DIR, hash_file, hash_json, read_json, write_new_json};
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs::{self, File},
    path::{Component, Path, PathBuf},
};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ToolBinding {
    #[serde(with = "crate::native_path")]
    pub executable: PathBuf,
    pub sha256: String,
    /// Preserve the caller-selected native proxy name while pinning the real
    /// executable's bytes. For example, rustup dispatches by argv[0] == cargo.
    #[serde(
        default,
        with = "crate::native_path::option",
        skip_serializing_if = "Option::is_none"
    )]
    pub invoked_as: Option<PathBuf>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BackupConfig {
    pub engine: String,
    #[serde(with = "crate::native_path")]
    pub password_file: PathBuf,
    pub compression: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub schema_version: u32,
    pub project: String,
    #[serde(with = "crate::native_path")]
    pub dev_root: PathBuf,
    #[serde(default, with = "crate::native_path::option")]
    pub backup_root: Option<PathBuf>,
    #[serde(default, with = "crate::native_path::vec")]
    pub exclusions: Vec<PathBuf>,
    #[serde(default, with = "crate::native_path::vec")]
    pub deployment_targets: Vec<PathBuf>,
    #[serde(default, with = "crate::native_path::vec")]
    pub disposable_roots: Vec<PathBuf>,
    pub budget_bytes: Option<u64>,
    pub keep_last: u32,
    #[serde(default)]
    pub tools: BTreeMap<String, ToolBinding>,
    pub backup: Option<BackupConfig>,
}

/// Component comparison, including Windows' case-insensitive ordinal comparison.
/// Prefix checks never confuse a sibling such as `cache-old` with `cache`.
pub fn within(path: &Path, root: &Path) -> bool {
    let mut p = path.components();
    root.components().all(|r| {
        p.next()
            .is_some_and(|v| component_eq(v.as_os_str(), r.as_os_str()))
    })
}

#[cfg(not(windows))]
fn component_eq(a: &std::ffi::OsStr, b: &std::ffi::OsStr) -> bool {
    a == b
}

#[cfg(windows)]
fn component_eq(a: &std::ffi::OsStr, b: &std::ffi::OsStr) -> bool {
    use std::os::windows::ffi::OsStrExt;
    let a: Vec<u16> = a.encode_wide().collect();
    let b: Vec<u16> = b.encode_wide().collect();
    // CompareStringOrdinal follows Windows ordinal case-insensitive semantics.
    unsafe {
        windows_sys::Win32::Globalization::CompareStringOrdinal(
            a.as_ptr(),
            a.len() as i32,
            b.as_ptr(),
            b.len() as i32,
            1,
        ) == 2
    }
}

pub fn overlaps(a: &Path, b: &Path) -> bool {
    within(a, b) || within(b, a)
}

pub fn safe_relative(path: &Path) -> Result<()> {
    ensure!(!path.as_os_str().is_empty(), "empty path");
    ensure!(
        path.components().all(|c| matches!(c, Component::Normal(_))),
        "expected a relative path without '.', '..' or a root"
    );
    Ok(())
}

/// Resolve existing ancestors without accepting links/reparse points. Missing
/// final components remain literal so exclusions can protect future outputs.
pub fn normalize(path: &Path, base: &Path) -> Result<PathBuf> {
    ensure!(
        !path.components().any(|c| matches!(c, Component::ParentDir)),
        "parent traversal is not allowed"
    );
    ensure!(
        path.is_absolute()
            || path
                .components()
                .all(|c| matches!(c, Component::Normal(_) | Component::CurDir)),
        "relative paths must not contain a drive prefix or root"
    );
    let absolute = if path.is_absolute() {
        path.to_path_buf()
    } else {
        base.join(path)
    };
    ensure!(absolute.is_absolute(), "path base must be absolute");
    let mut current = PathBuf::new();
    let mut missing = false;
    for component in absolute.components() {
        if component == Component::CurDir {
            continue;
        }
        current.push(component);
        // On Windows the Prefix is not a complete root: `C:` denotes the
        // drive's current directory and `\\?\C:` may be invalid. Query only
        // after RootDir has completed the anchor, otherwise a spurious missing
        // prefix could suppress every descendant reparse-point check.
        if matches!(component, Component::Prefix(_)) {
            continue;
        }
        if missing {
            continue;
        }
        match fs::symlink_metadata(&current) {
            Ok(meta) => {
                ensure!(
                    !meta.file_type().is_symlink(),
                    "link component is forbidden: {}",
                    current.display()
                );
                #[cfg(windows)]
                {
                    use std::os::windows::fs::MetadataExt;
                    ensure!(
                        meta.file_attributes() & 0x400 == 0,
                        "reparse point is forbidden: {}",
                        current.display()
                    );
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => missing = true,
            Err(e) => return Err(e.into()),
        }
    }
    if !missing {
        return Ok(fs::canonicalize(current)?);
    }
    // Canonicalize the existing ancestor as well, so a future Windows path
    // already uses the same volume/prefix spelling as it will after creation.
    let mut ancestor = current;
    let mut suffix = Vec::new();
    while !ancestor.try_exists()? {
        suffix.push(
            ancestor
                .file_name()
                .context("no existing path ancestor")?
                .to_owned(),
        );
        ensure!(ancestor.pop(), "no existing path ancestor");
    }
    let mut result = fs::canonicalize(ancestor)?;
    for name in suffix.into_iter().rev() {
        result.push(name);
    }
    Ok(result)
}

impl Config {
    pub fn new(project: String, dev_root: &Path, backup_root: Option<&Path>) -> Result<Self> {
        let base = std::env::current_dir()?;
        let dev_root = normalize(dev_root, &base)?;
        let backup_root = backup_root.map(|p| normalize(p, &base)).transpose()?;
        let c = Self {
            schema_version: SCHEMA_VERSION,
            project,
            dev_root,
            backup_root,
            exclusions: vec![],
            deployment_targets: vec![],
            disposable_roots: vec![],
            budget_bytes: None,
            keep_last: 3,
            tools: BTreeMap::new(),
            backup: None,
        };
        c.validate()?;
        Ok(c)
    }

    pub fn load(path: &Path) -> Result<Self> {
        let mut c: Self = read_json(path)?;
        let base = std::env::current_dir()?;
        ensure!(
            c.dev_root.is_absolute(),
            "development root must be absolute"
        );
        c.dev_root = normalize(&c.dev_root, &base)?;
        if let Some(root) = &mut c.backup_root {
            ensure!(root.is_absolute(), "backup root must be absolute");
            *root = normalize(root, &c.dev_root)?;
        }
        for p in c
            .exclusions
            .iter_mut()
            .chain(&mut c.deployment_targets)
            .chain(&mut c.disposable_roots)
        {
            ensure!(p.is_absolute(), "configured paths must be absolute");
            *p = normalize(p, &c.dev_root)?;
        }
        if let Some(b) = &mut c.backup {
            ensure!(
                b.password_file.is_absolute(),
                "password file must be absolute"
            );
            b.password_file = normalize(&b.password_file, &c.dev_root)?;
        }
        c.validate()?;
        c.validate_policy_location(path)?;
        Ok(c)
    }

    pub fn validate(&self) -> Result<()> {
        ensure!(
            self.schema_version == SCHEMA_VERSION,
            "unsupported policy schema"
        );
        ensure!(!self.project.trim().is_empty(), "project name is required");
        ensure!(
            self.keep_last > 0,
            "keep_last must preserve at least one recovery point"
        );
        ensure!(
            self.dev_root.is_absolute() && self.dev_root.parent().is_some(),
            "development root must be an absolute named directory"
        );
        ensure!(self.dev_root.is_dir(), "development root does not exist");
        ensure!(
            normalize(&self.dev_root, &self.dev_root)? == self.dev_root,
            "development root must be normalized and contain no links"
        );
        if let Some(backup) = &self.backup_root {
            ensure!(
                backup.is_absolute() && backup.parent().is_some(),
                "backup root must be an absolute named directory"
            );
            ensure!(
                !overlaps(backup, &self.dev_root),
                "development and backup roots must be separate, non-nested directories"
            );
            ensure!(
                normalize(backup, &self.dev_root)? == *backup,
                "backup root must use its normalized path"
            );
        }
        for p in self
            .exclusions
            .iter()
            .chain(&self.deployment_targets)
            .chain(&self.disposable_roots)
        {
            ensure!(
                p.is_absolute(),
                "configured paths must be absolute: {}",
                p.display()
            );
            ensure!(
                normalize(p, &self.dev_root)? == *p,
                "configured paths must use normalized spelling: {}",
                p.display()
            );
        }
        for p in &self.disposable_roots {
            ensure!(
                within(p, &self.dev_root) && p != &self.dev_root,
                "disposable outputs must be strictly within the development root"
            );
            let relative = p.strip_prefix(&self.dev_root)?;
            ensure!(
                !reserved(relative),
                "cannot register state or Git internals as disposable"
            );
            // Exclusions may be nested in disposable outputs. The scanner skips
            // those subtrees and execution binds that exact exclusion policy.
        }
        for (id, binding) in &self.tools {
            ensure!(
                crate::tools::catalog().iter().any(|tool| tool.id == id),
                "unknown configured tool id: {id}"
            );
            ensure!(
                binding.executable.is_absolute(),
                "tool path must be absolute"
            );
            if let Some(invoked_as) = &binding.invoked_as {
                ensure!(
                    cfg!(unix),
                    "native invocation-name overrides are supported only on Unix; bind the native Windows executable/proxy directly"
                );
                ensure!(
                    invoked_as.is_absolute()
                        && invoked_as.to_str().is_some()
                        && !invoked_as
                            .components()
                            .any(|c| matches!(c, Component::ParentDir)),
                    "tool invocation name must be an absolute normalized UTF-8 path"
                );
            }
            ensure!(
                binding.sha256.len() == 64 && binding.sha256.bytes().all(|b| b.is_ascii_hexdigit()),
                "invalid tool SHA-256"
            );
        }
        if let Some(b) = &self.backup {
            ensure!(
                matches!(b.engine.as_str(), "rustic" | "restic"),
                "backup engine must be rustic or restic"
            );
            crate::backup::validate_compression(&b.engine, &b.compression)?;
            ensure!(
                b.password_file.is_absolute(),
                "password file must be absolute"
            );
            ensure!(
                normalize(&b.password_file, &self.dev_root)? == b.password_file,
                "password file must use normalized path spelling"
            );
            ensure!(
                !within(&b.password_file, &self.dev_root)
                    || within(&b.password_file, &self.state_dir().join("credentials")),
                "password file must be outside backed-up source or inside .storageguard/credentials (excluded from backup)"
            );
            if let Some(root) = &self.backup_root {
                ensure!(
                    !within(&b.password_file, root),
                    "password file must be outside the recovery repository"
                );
            }
        }
        Ok(())
    }

    pub fn digest(&self) -> Result<String> {
        hash_json(self)
    }
    pub fn state_dir(&self) -> PathBuf {
        self.dev_root.join(STATE_DIR)
    }
    pub fn resolve(&self, p: &Path) -> Result<PathBuf> {
        normalize(p, &self.dev_root)
    }
    pub fn protected(&self, path: &Path) -> bool {
        self.exclusions
            .iter()
            .chain(&self.deployment_targets)
            .any(|p| within(path, p))
            || self.backup_root.as_ref().is_some_and(|p| within(path, p))
    }
    pub fn disposable(&self, relative: &Path) -> bool {
        if reserved(relative) {
            return false;
        }
        let full = self.dev_root.join(relative);
        !self.protected(&full) && self.disposable_roots.iter().any(|p| within(&full, p))
    }

    pub fn bind_tool(&mut self, id: &str, executable: &Path) -> Result<()> {
        ensure!(
            crate::tools::catalog().iter().any(|t| t.id == id),
            "unknown tool id: {id}"
        );
        #[cfg(unix)]
        let requested_name = {
            let absolute = std::path::absolute(executable)?;
            fs::canonicalize(absolute.parent().context("tool has no parent")?)?
                .join(absolute.file_name().context("tool has no filename")?)
        };
        let executable = fs::canonicalize(executable).context("tool executable must exist")?;
        #[cfg(unix)]
        let invoked_as = (requested_name != executable).then_some(requested_name);
        #[cfg(not(unix))]
        let invoked_as = None;
        ensure!(
            executable.is_file(),
            "tool executable is not a regular file"
        );
        self.tools.insert(
            id.into(),
            ToolBinding {
                sha256: hash_file(&executable)?,
                invoked_as,
                executable,
            },
        );
        Ok(())
    }

    pub fn save_new(&self, path: &Path) -> Result<()> {
        self.validate()?;
        self.validate_policy_location(path)?;
        write_new_json(path, self)
    }

    fn validate_policy_location(&self, path: &Path) -> Result<()> {
        let policy = normalize(path, &std::env::current_dir()?)?;
        // A custom policy may live beside controller state, but it must never
        // occupy a file or subtree that another operation owns. In particular,
        // atomically replacing a policy at operation.lock would replace the
        // inode whose lock is supposed to serialize that replacement.
        for name in [
            "operation.lock",
            "leases.json",
            "receipts",
            "quarantine",
            "cache",
            "logs",
            "rustic-managed-profile.toml",
        ] {
            ensure!(
                !overlaps(&policy, &self.state_dir().join(name)),
                "policy file must not overlap controller-owned state: {name}"
            );
        }
        ensure!(
            !self
                .backup_root
                .as_ref()
                .is_some_and(|root| within(&policy, root)),
            "policy file must remain outside the recovery repository"
        );
        ensure!(
            !self
                .backup
                .as_ref()
                .is_some_and(|backup| overlaps(&policy, &backup.password_file)),
            "policy file must not overlap the backup password file"
        );
        ensure!(
            !self
                .disposable_roots
                .iter()
                .any(|root| within(&policy, root)),
            "policy file must remain outside disposable outputs"
        );
        Ok(())
    }

    /// Policy writers take the project lock. Every cleanup plan includes the
    /// entire policy digest, so editing any field invalidates old approvals.
    pub fn replace(&self, path: &Path) -> Result<()> {
        let expected = Self::load(path)?.digest()?;
        self.replace_if_unchanged(path, &expected)
    }

    /// Edit a policy only if it is still the version the caller read. The
    /// project lock serializes writers; the digest also prevents lost updates
    /// from callers that prepared their edits before acquiring that lock.
    pub fn replace_if_unchanged(&self, path: &Path, expected: &str) -> Result<()> {
        self.validate()?;
        self.validate_policy_location(path)?;
        ensure!(
            Self::load(path)?.dev_root == self.dev_root,
            "an existing policy cannot switch development roots"
        );
        let _lock = self.lock()?;
        let existing = Self::load(path)?;
        ensure!(
            existing.dev_root == self.dev_root,
            "an existing policy cannot switch development roots"
        );
        ensure!(
            existing.digest()? == expected,
            "policy changed while preparing the edit; reload before retrying"
        );
        let (parent, leaf) = SafeRoot::open_parent(&std::path::absolute(path)?)?;
        let mut bytes = serde_json::to_vec_pretty(self)?;
        bytes.push(b'\n');
        parent
            .atomic_replace(&leaf, &bytes)
            .context("publish policy atomically")?;
        Ok(())
    }

    pub fn lock(&self) -> Result<File> {
        let root = SafeRoot::open(&self.dev_root)?;
        root.create_dir_all(Path::new(STATE_DIR))?;
        let file = root.open_lock(&Path::new(STATE_DIR).join("operation.lock"))?;
        file.try_lock()
            .context("another StorageGuard operation holds the project lock")?;
        Ok(file)
    }
}

pub fn reserved(relative: &Path) -> bool {
    relative.components().any(|c| {
        let n = c.as_os_str().to_string_lossy();
        n.eq_ignore_ascii_case(".git")
            || n.eq_ignore_ascii_case(STATE_DIR)
            || n.eq_ignore_ascii_case(".storageguard.json")
    })
}

pub fn set_path_list(c: &mut Config, kind: &str, add: bool, path: &Path) -> Result<()> {
    let path = c.resolve(path)?;
    let list = match kind {
        "exclusion" => &mut c.exclusions,
        "deployment" => &mut c.deployment_targets,
        "disposable" => &mut c.disposable_roots,
        _ => bail!("unknown path list"),
    };
    if add {
        if !list.iter().any(|p| within(p, &path) && within(&path, p)) {
            list.push(path);
            list.sort();
        }
    } else {
        list.retain(|p| !(within(p, &path) && within(&path, p)));
    }
    c.validate()
}
