//! Handle-relative filesystem operations for reviewed cleanup.
//!
//! Every descendant component is opened without following links. Linux mount IDs
//! include bind mounts; Windows rejects every reparse point. Only exact regular
//! files can be staged or removed. Participating workers must honor leases; Unix
//! does not provide an atomic conditional-unlink operation against arbitrary
//! concurrent writers, so unregistered writers must be quiescent.

use anyhow::{Context, Result, bail, ensure};
use cap_fs_ext::{DirExt, FollowSymlinks, OpenOptionsFollowExt, OpenOptionsMaybeDirExt};
use cap_std::fs::{Dir, File, Metadata, OpenOptions};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    ffi::OsString,
    io::{Read, Write},
    path::{Component, Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

static TEMP_SEQUENCE: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct FileIdentity {
    pub volume: u64,
    pub file_id: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EntryKind {
    File,
    Directory,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Snapshot {
    pub identity: FileIdentity,
    pub kind: EntryKind,
    pub len: u64,
    pub nlink: u64,
    pub allocated_bytes: Option<u64>,
    pub modified_ns: i128,
    pub changed_ns: Option<i128>,
    pub sha256: Option<String>,
}

pub struct SafeRoot {
    path: PathBuf,
    dir: Dir,
    identity: FileIdentity,
    #[cfg(target_os = "linux")]
    mount_id: u64,
}

fn components(path: &Path, allow_empty: bool) -> Result<Vec<OsString>> {
    ensure!(!path.is_absolute(), "expected a root-relative path");
    let mut names = Vec::new();
    for c in path.components() {
        match c {
            Component::Normal(_n) => {
                #[cfg(windows)]
                {
                    let n = _n.to_str().context("non-UTF-8 Windows path")?;
                    ensure!(
                        !n.contains(':') && !n.ends_with(['.', ' ']),
                        "ambiguous Windows path component"
                    );
                }
                names.push(c.as_os_str().to_owned());
            }
            _ => bail!("dot, parent, drive and root components are forbidden"),
        }
    }
    ensure!(
        allow_empty || !names.is_empty(),
        "empty path is not a file selection"
    );
    Ok(names)
}

fn regular_kind(meta: &Metadata) -> Result<EntryKind> {
    ensure!(
        !meta.file_type().is_symlink(),
        "symbolic links are excluded"
    );
    #[cfg(windows)]
    {
        use cap_std::fs::MetadataExt;
        use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;
        ensure!(
            meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0,
            "reparse points are excluded"
        );
    }
    if meta.is_file() {
        Ok(EntryKind::File)
    } else if meta.is_dir() {
        Ok(EntryKind::Directory)
    } else {
        bail!("special filesystem objects are excluded")
    }
}

impl SafeRoot {
    pub fn open(path: &Path) -> Result<Self> {
        Self::open_impl(path, false)
    }

    /// Pin the verified parent of an absolute file path, including files whose
    /// parent is a filesystem root. This does not relax development-root policy.
    pub fn open_parent(path: &Path) -> Result<(Self, PathBuf)> {
        ensure!(path.is_absolute(), "file path must be absolute");
        let leaf = path.file_name().context("file path has no leaf")?;
        let leaf = PathBuf::from(leaf);
        ensure!(components(&leaf, false)?.len() == 1, "invalid file leaf");
        let parent = path.parent().context("file path has no parent")?;
        Ok((Self::open_impl(parent, true)?, leaf))
    }

    fn open_impl(path: &Path, allow_filesystem_root: bool) -> Result<Self> {
        ensure!(path.is_absolute(), "development root must be absolute");
        let mut anchor = PathBuf::new();
        let mut names = Vec::new();
        for component in path.components() {
            match component {
                Component::Prefix(_) | Component::RootDir => anchor.push(component.as_os_str()),
                Component::Normal(n) => names.push(n.to_owned()),
                _ => bail!("development root must not contain dot or parent components"),
            }
        }
        ensure!(
            allow_filesystem_root || !names.is_empty(),
            "a filesystem root cannot be a development root"
        );
        let mut dir = Dir::open_ambient_dir(&anchor, cap_std::ambient_authority())
            .context("opening filesystem anchor")?;
        for name in names {
            ensure!(
                regular_kind(&dir.symlink_metadata(&name)?)? == EntryKind::Directory,
                "root ancestor is not a plain directory"
            );
            dir = dir
                .open_dir_nofollow(&name)
                .context("root ancestor link or access failure")?;
            regular_kind(&dir.dir_metadata()?)?;
        }
        let identity = snapshot_dir(&dir)?.identity;
        #[cfg(target_os = "linux")]
        let mount_id = mount_id(&dir)?;
        #[cfg(not(any(target_os = "linux", windows)))]
        bail!("this release requires Linux or Windows for verified filesystem confinement");
        Ok(Self {
            path: path.to_owned(),
            dir,
            identity,
            #[cfg(target_os = "linux")]
            mount_id,
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
    pub fn root_identity(&self) -> &FileIdentity {
        &self.identity
    }

    fn check_dir(&self, dir: &Dir) -> Result<()> {
        let s = snapshot_dir(dir)?;
        ensure!(
            s.identity.volume == self.identity.volume,
            "volume boundary is excluded"
        );
        #[cfg(target_os = "linux")]
        ensure!(
            mount_id(dir)? == self.mount_id,
            "mount boundary (including bind mount) is excluded"
        );
        Ok(())
    }

    fn check_file(&self, file: &File) -> Result<()> {
        let s = snapshot_file(file)?;
        ensure!(
            s.identity.volume == self.identity.volume,
            "volume boundary is excluded"
        );
        #[cfg(target_os = "linux")]
        ensure!(
            mount_id(file)? == self.mount_id,
            "mount boundary (including bind mount) is excluded"
        );
        Ok(())
    }

    pub fn open_dir(&self, relative: &Path) -> Result<Dir> {
        let mut dir = self.dir.try_clone()?;
        self.check_dir(&dir)?;
        for name in components(relative, true)? {
            ensure!(
                regular_kind(&dir.symlink_metadata(&name)?)? == EntryKind::Directory,
                "path ancestor is not a plain directory"
            );
            dir = dir
                .open_dir_nofollow(&name)
                .context("ancestor link or access failure")?;
            self.check_dir(&dir)?;
        }
        Ok(dir)
    }

    pub(crate) fn open_child_dir(&self, parent: &Dir, name: &Path) -> Result<Dir> {
        ensure!(
            components(name, false)?.len() == 1,
            "expected one child name"
        );
        ensure!(
            regular_kind(&parent.symlink_metadata(name)?)? == EntryKind::Directory,
            "child is not a plain directory"
        );
        let child = parent.open_dir_nofollow(name)?;
        self.check_dir(&child)?;
        Ok(child)
    }

    pub(crate) fn inspect_child(&self, parent: &Dir, name: &Path, hash: bool) -> Result<Snapshot> {
        ensure!(
            components(name, false)?.len() == 1,
            "expected one child name"
        );
        let mut file = self.open_leaf(parent, name, false)?;
        hash_snapshot(&mut file, hash)
    }

    pub(crate) fn inspect_dir(&self, dir: &Dir) -> Result<Snapshot> {
        self.check_dir(dir)?;
        snapshot_dir(dir)
    }

    pub(crate) fn list_dir(&self, dir: &Dir) -> Result<Vec<OsString>> {
        self.check_dir(dir)?;
        let mut names = Vec::new();
        for entry in dir.entries()? {
            ensure!(!crate::cancelled(), "directory enumeration cancelled");
            let name = entry?.file_name();
            #[cfg(windows)]
            {
                // Enumeration must retain an unsupported native name so the
                // audit can report that exact entry and continue with siblings.
                // Opening/inspection still applies every Windows name rule in
                // components(); only structural single-child checks belong here.
                let mut parts = Path::new(&name).components();
                ensure!(
                    matches!(parts.next(), Some(Component::Normal(part)) if part == name.as_os_str())
                        && parts.next().is_none(),
                    "invalid child name"
                );
            }
            #[cfg(not(windows))]
            ensure!(
                components(Path::new(&name), false)?.len() == 1,
                "invalid child name"
            );
            names.push(name);
        }
        names.sort();
        Ok(names)
    }

    /// Open a regular file through held, no-follow directory capabilities.
    pub fn read_regular_file(&self, relative: &Path) -> Result<std::fs::File> {
        let (parent, name) = self.parent(relative)?;
        let file = self.open_leaf(&parent, Path::new(&name), false)?;
        ensure!(
            snapshot_file(&file)?.kind == EntryKind::File,
            "expected a regular file"
        );
        Ok(file.into_std())
    }

    pub fn create_file_new(&self, relative: &Path) -> Result<std::fs::File> {
        let (parent, name) = self.parent(relative)?;
        let file = create_new_file(&parent, Path::new(&name), false)?;
        self.check_file(&file)?;
        Ok(file.into_std())
    }

    /// State directories are created one component at a time, and opened with
    /// no-follow semantics before they can become an ancestor of another write.
    pub fn create_dir_all(&self, relative: &Path) -> Result<()> {
        let mut dir = self.dir.try_clone()?;
        self.check_dir(&dir)?;
        for name in components(relative, true)? {
            match dir.create_dir(&name) {
                Ok(()) => sync_directory(&dir)?,
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(error) => return Err(error.into()),
            }
            dir = self.open_child_dir(&dir, Path::new(&name))?;
        }
        Ok(())
    }

    /// A lock must name one plain file, never an alias or special object. The
    /// caller acquires the advisory OS lock on this same returned handle.
    pub fn open_lock(&self, relative: &Path) -> Result<std::fs::File> {
        let (parent, name) = self.parent(relative)?;
        match parent.symlink_metadata(&name) {
            Ok(meta) => ensure!(
                regular_kind(&meta)? == EntryKind::File,
                "lock is not a plain file"
            ),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
        let mut options = OpenOptions::new();
        options
            .read(true)
            .write(true)
            .create(true)
            .follow(FollowSymlinks::No);
        #[cfg(unix)]
        {
            use cap_fs_ext::OpenOptionsSyncExt;
            use cap_std::fs::OpenOptionsExt;
            options.nonblock(true).mode(0o600);
        }
        #[cfg(windows)]
        {
            use cap_std::fs::OpenOptionsExt;
            use windows_sys::Win32::Storage::FileSystem::{FILE_SHARE_READ, FILE_SHARE_WRITE};
            options.share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE);
        }
        let file = parent.open_with(&name, &options)?;
        self.check_file(&file)?;
        let snapshot = snapshot_file(&file)?;
        ensure!(
            snapshot.kind == EntryKind::File && snapshot.nlink == 1,
            "lock must be a singly-linked regular file"
        );
        Ok(file.into_std())
    }

    /// Replace one existing, singly-linked state file atomically. All names
    /// remain relative to the held parent. Failed writes leave a distinguishable
    /// unique temporary file rather than blocking the next operation's temp name.
    pub fn atomic_replace(&self, relative: &Path, bytes: &[u8]) -> Result<()> {
        self.replace_state(relative, bytes, false)
    }

    /// Persist private state, creating only a genuinely absent leaf. Reuse the
    /// verified opening for replacement instead of inspecting and reopening the
    /// same file and all its ancestors before every checkpoint.
    pub(crate) fn persist_file(&self, relative: &Path, bytes: &[u8]) -> Result<()> {
        self.replace_state(relative, bytes, true)
    }

    fn replace_state(&self, relative: &Path, bytes: &[u8], create: bool) -> Result<()> {
        let (parent, name) = self.parent(relative)?;
        let existing = match self.open_leaf(&parent, Path::new(&name), false) {
            Ok(file) => file,
            Err(error)
                if create
                    && error.chain().any(|cause| {
                        cause
                            .downcast_ref::<std::io::Error>()
                            .is_some_and(|error| error.kind() == std::io::ErrorKind::NotFound)
                    }) =>
            {
                // An absent leaf may be created; a later replacement failure
                // must never fall back to creation. create_new also refuses a
                // leaf that appeared since the failed no-follow open.
                let mut file = create_new_file(&parent, Path::new(&name), false)?;
                self.check_file(&file)?;
                file.write_all(bytes)?;
                file.sync_all()?;
                return sync_directory(&parent);
            }
            Err(error) => return Err(error),
        };
        let expected = snapshot_file(&existing)?;
        ensure!(
            expected.kind == EntryKind::File && expected.nlink == 1,
            "state must be a singly-linked regular file"
        );
        #[cfg(windows)]
        {
            use cap_std::fs::MetadataExt;
            use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_READONLY;
            ensure!(
                existing.metadata()?.file_attributes() & FILE_ATTRIBUTE_READONLY == 0,
                "read-only state file cannot be replaced"
            );
        }
        let (temporary, mut file) = loop {
            let sequence = TEMP_SEQUENCE.fetch_add(1, Ordering::Relaxed);
            let temporary = PathBuf::from(format!(
                ".storageguard-write-{}-{sequence}.tmp",
                std::process::id()
            ));
            match create_new_file(&parent, &temporary, true) {
                Ok(file) => break (temporary, file),
                Err(error)
                    if error
                        .downcast_ref::<std::io::Error>()
                        .is_some_and(|e| e.kind() == std::io::ErrorKind::AlreadyExists) =>
                {
                    continue;
                }
                Err(error) => return Err(error),
            }
        };
        self.check_file(&file)?;
        file.set_permissions(existing.metadata()?.permissions())?;
        file.write_all(bytes)?;
        file.sync_all()?;
        let current = self.open_leaf(&parent, Path::new(&name), false)?;
        ensure!(
            snapshot_file(&current)? == expected,
            "state changed before atomic replacement"
        );
        // Legacy FileRenameInformation rejects replacing an open destination
        // even when its readers allow delete sharing. The project lock and
        // held parent provide coordination/confinement; these read handles do
        // not provide conditional replacement and must close before the rename.
        // Keep the newly written source handle open with DELETE access.
        drop(current);
        drop(existing);
        rename_file(&parent, &temporary, &parent, Path::new(&name), &file, true)?;
        sync_directory(&parent)
    }

    pub fn sync_parent(&self, relative: &Path) -> Result<()> {
        let (parent, _) = self.parent(relative)?;
        sync_directory(&parent)
    }

    fn parent(&self, relative: &Path) -> Result<(Dir, OsString)> {
        let mut names = components(relative, false)?;
        let leaf = names.pop().context("empty path")?;
        let parent: PathBuf = names.into_iter().collect();
        Ok((self.open_dir(&parent)?, leaf))
    }

    fn open_leaf(&self, parent: &Dir, name: &Path, mutation: bool) -> Result<File> {
        let metadata = parent.symlink_metadata(name)?;
        let kind = regular_kind(&metadata)?;
        #[cfg(windows)]
        if mutation {
            use cap_std::fs::MetadataExt;
            use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_READONLY;
            ensure!(
                metadata.file_attributes() & FILE_ATTRIBUTE_READONLY == 0,
                "read-only files are excluded from mutation"
            );
        }
        let mut options = OpenOptions::new();
        options
            .read(true)
            .follow(FollowSymlinks::No)
            // cap-primitives removes FILE_SHARE_DELETE for directory-capable
            // opens to pin ancestors. Regular-file readers must keep their
            // default sharing so they can inspect our held DELETE handle.
            // Mutation handles still explicitly deny write/delete sharing.
            .maybe_dir(kind == EntryKind::Directory);
        #[cfg(unix)]
        {
            use cap_fs_ext::OpenOptionsSyncExt;
            options.nonblock(true);
        }
        #[cfg(windows)]
        if mutation {
            use cap_std::fs::OpenOptionsExt;
            use windows_sys::Win32::Storage::FileSystem::{
                DELETE, FILE_GENERIC_READ, FILE_SHARE_READ,
            };
            // Existing writers or delete handles make the operation fail closed.
            options
                .access_mode(FILE_GENERIC_READ | DELETE)
                .share_mode(FILE_SHARE_READ);
        }
        let file = parent
            .open_with(name, &options)
            .context("nofollow file open")?;
        self.check_file(&file)?;
        #[cfg(unix)]
        if mutation {
            // The cloned descriptor shares the open-file description, so the
            // OS lock remains held until the original cap File also closes.
            file.try_clone()?
                .into_std()
                .try_lock()
                .context("file is locked by another cooperating process")?;
        }
        Ok(file)
    }

    pub fn inspect(&self, relative: &Path, hash: bool) -> Result<Snapshot> {
        if relative.as_os_str().is_empty() {
            return snapshot_dir(&self.dir);
        }
        let (parent, name) = self.parent(relative)?;
        let mut file = self.open_leaf(&parent, Path::new(&name), false)?;
        hash_snapshot(&mut file, hash)
    }

    pub fn list(&self, relative: &Path) -> Result<Vec<PathBuf>> {
        let dir = self.open_dir(relative)?;
        let mut result = Vec::new();
        for entry in dir.entries()? {
            ensure!(!crate::cancelled(), "directory enumeration cancelled");
            let name = entry?.file_name();
            components(Path::new(&name), false)?;
            result.push(relative.join(name));
        }
        result.sort();
        Ok(result)
    }

    pub fn stage_file(&self, from: &Path, to: &Path, expected: &Snapshot) -> Result<Snapshot> {
        ensure!(
            expected.kind == EntryKind::File && expected.nlink == 1 && expected.sha256.is_some(),
            "staging requires a verified singly-linked regular file"
        );
        let (source, source_name) = self.parent(from)?;
        let (target, target_name) = self.parent(to)?;
        let mut file = self.open_leaf(&source, Path::new(&source_name), true)?;
        ensure!(
            &hash_snapshot(&mut file, true)? == expected,
            "source changed after review"
        );
        rename_file(
            &source,
            Path::new(&source_name),
            &target,
            Path::new(&target_name),
            &file,
            false,
        )
        .context("atomic no-overwrite rename; no destination was replaced")?;
        #[cfg(target_os = "linux")]
        {
            source
                .open(".")?
                .sync_all()
                .context("sync source directory after staging")?;
            target
                .open(".")?
                .sync_all()
                .context("sync destination directory after staging")?;
        }
        // A racing Unix replacement can be captured by rename; it must never be purged.
        let staged = self
            .inspect(to, true)
            .context("staged entry could not be verified; preserve quarantine")?;
        ensure!(
            same_contents(&staged, expected),
            "staged identity/content changed; preserve quarantine for recovery"
        );
        Ok(staged)
    }

    pub fn remove_staged_file(&self, relative: &Path, expected: &Snapshot) -> Result<()> {
        ensure!(
            expected.kind == EntryKind::File && expected.nlink == 1 && expected.sha256.is_some(),
            "deletion requires a verified singly-linked regular file"
        );
        let (parent, name) = self.parent(relative)?;
        let mut file = self.open_leaf(&parent, Path::new(&name), true)?;
        ensure!(
            &hash_snapshot(&mut file, true)? == expected,
            "staged file changed; deletion refused"
        );
        #[cfg(windows)]
        delete_handle(&file)?;
        #[cfg(not(windows))]
        {
            // POSIX lacks compare-and-unlink. The held parent prevents path traversal;
            // participating workers are excluded by the caller's lock and lease gate.
            ensure!(
                &self.inspect(relative, true)? == expected,
                "staged entry changed before unlink"
            );
            parent.remove_file(&name)?;
            #[cfg(target_os = "linux")]
            parent
                .open(".")?
                .sync_all()
                .context("sync parent directory after unlink")?;
        }
        Ok(())
    }
}

fn create_new_file(parent: &Dir, name: &Path, _for_rename: bool) -> Result<File> {
    let mut options = OpenOptions::new();
    options
        .read(true)
        .write(true)
        .create_new(true)
        .follow(FollowSymlinks::No);
    #[cfg(unix)]
    {
        use cap_std::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    #[cfg(windows)]
    if _for_rename {
        use cap_std::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::{
            DELETE, FILE_GENERIC_READ, FILE_GENERIC_WRITE, FILE_SHARE_READ,
        };
        options
            .access_mode(FILE_GENERIC_READ | FILE_GENERIC_WRITE | DELETE)
            .share_mode(FILE_SHARE_READ);
    }
    Ok(parent.open_with(name, &options)?)
}

fn sync_directory(_dir: &Dir) -> Result<()> {
    #[cfg(target_os = "linux")]
    _dir.open(".")?
        .sync_all()
        .context("sync containing directory")?;
    Ok(())
}

/// Stable identity and mutation-sensitive metadata from the already opened
/// handle, so callers can reject files changed while reading or hashing them.
pub fn snapshot_std_file(file: &std::fs::File) -> Result<Snapshot> {
    #[cfg(windows)]
    {
        snapshot_handle(file)
    }
    #[cfg(unix)]
    {
        snapshot_file(&File::from_std(file.try_clone()?))
    }
}

fn same_contents(a: &Snapshot, b: &Snapshot) -> bool {
    a.identity == b.identity
        && a.kind == b.kind
        && a.len == b.len
        && a.nlink == b.nlink
        && a.modified_ns == b.modified_ns
        && a.sha256 == b.sha256
}

fn hash_snapshot(file: &mut File, hash: bool) -> Result<Snapshot> {
    let before = snapshot_file(file)?;
    if !hash || before.kind == EntryKind::Directory {
        return Ok(before);
    }
    let digest = hash_contents(file, before.len)?;
    let mut after = snapshot_file(file)?;
    ensure!(before == after, "file changed while hashing");
    after.sha256 = Some(digest);
    Ok(after)
}

fn hash_contents(file: &mut impl Read, expected_len: u64) -> Result<String> {
    let mut digest = Sha256::new();
    let mut buffer = [0u8; 64 * 1024];
    let mut remaining = expected_len;
    loop {
        ensure!(!crate::cancelled(), "file inspection cancelled");
        // Inspect only the size observed through the held handle, followed by
        // one byte to detect growth. A continuously appending writer must not
        // turn verification into an unbounded read-until-EOF operation.
        if remaining == 0 {
            ensure!(file.read(&mut buffer[..1])? == 0, "file grew while hashing");
            break;
        }
        let limit = remaining.min(buffer.len() as u64) as usize;
        let read = file.read(&mut buffer[..limit])?;
        ensure!(read != 0, "file truncated while hashing");
        remaining -= read as u64;
        digest.update(&buffer[..read]);
    }
    Ok(hex::encode(digest.finalize()))
}

#[cfg(unix)]
fn from_metadata(meta: &Metadata) -> Result<Snapshot> {
    use cap_std::fs::MetadataExt;
    let kind = regular_kind(meta)?;
    ensure!(
        meta.ino() != 0,
        "filesystem does not expose usable file identity"
    );
    Ok(Snapshot {
        identity: FileIdentity {
            volume: meta.dev(),
            file_id: meta.ino().to_string(),
        },
        kind,
        len: meta.len(),
        nlink: meta.nlink(),
        allocated_bytes: meta.blocks().checked_mul(512),
        modified_ns: i128::from(meta.mtime()) * 1_000_000_000 + i128::from(meta.mtime_nsec()),
        changed_ns: Some(i128::from(meta.ctime()) * 1_000_000_000 + i128::from(meta.ctime_nsec())),
        sha256: None,
    })
}

#[cfg(unix)]
fn snapshot_dir(dir: &Dir) -> Result<Snapshot> {
    from_metadata(&dir.dir_metadata()?)
}
#[cfg(unix)]
fn snapshot_file(file: &File) -> Result<Snapshot> {
    from_metadata(&file.metadata()?)
}

#[cfg(target_os = "linux")]
fn mount_id(handle: &impl std::os::fd::AsRawFd) -> Result<u64> {
    if let Some(id) = statx_mount_id(handle) {
        return Ok(id);
    }
    fdinfo_mount_id(handle)
        .context("Linux mount identity unavailable through statx and /proc/self/fdinfo")
}

#[cfg(target_os = "linux")]
fn statx_mount_id(handle: &impl std::os::fd::AsRawFd) -> Option<u64> {
    // STATX_MNT_ID uses the traditional mountinfo/fdinfo namespace, unlike
    // STATX_MNT_ID_UNIQUE. Both the fast path and fallback therefore compare
    // compatible IDs, including separate bind mounts on the same device.
    // SAFETY: the descriptor is borrowed and live, the empty C string is
    // static, and the kernel receives a correctly sized/aligned writable POD.
    let mut status: libc::statx = unsafe { std::mem::zeroed() };
    let result = unsafe {
        libc::statx(
            handle.as_raw_fd(),
            c"".as_ptr(),
            libc::AT_EMPTY_PATH | libc::AT_SYMLINK_NOFOLLOW,
            libc::STATX_MNT_ID,
            &mut status,
        )
    };
    (result == 0 && status.stx_mask & libc::STATX_MNT_ID != 0 && status.stx_mnt_id != 0)
        .then_some(status.stx_mnt_id)
}

#[cfg(target_os = "linux")]
fn fdinfo_mount_id(handle: &impl std::os::fd::AsRawFd) -> Result<u64> {
    let fd = handle.as_raw_fd();
    let info = std::fs::read_to_string(format!("/proc/self/fdinfo/{fd}"))
        .context("Linux mount confinement requires /proc/self/fdinfo")?;
    let id = info
        .lines()
        .find_map(|line| line.strip_prefix("mnt_id:"))
        .context("missing Linux mount identity")?
        .trim()
        .parse()
        .context("invalid Linux mount identity")?;
    ensure!(
        id != 0,
        "filesystem does not expose a usable mount identity"
    );
    Ok(id)
}

#[cfg(target_os = "linux")]
fn rename_file(
    source: &Dir,
    from: &Path,
    target: &Dir,
    to: &Path,
    _file: &File,
    replace: bool,
) -> Result<()> {
    use std::{
        ffi::CString,
        os::{fd::AsRawFd, unix::ffi::OsStrExt},
    };
    let from = CString::new(from.as_os_str().as_bytes())?;
    let to = CString::new(to.as_os_str().as_bytes())?;
    // SAFETY: owned CString pointers are live, descriptors belong to held dirs,
    // and both names are single normal components validated by parent().
    let status = unsafe {
        libc::renameat2(
            source.as_raw_fd(),
            from.as_ptr(),
            target.as_raw_fd(),
            to.as_ptr(),
            if replace { 0 } else { libc::RENAME_NOREPLACE },
        )
    };
    if status != 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    Ok(())
}

#[cfg(all(not(target_os = "linux"), not(windows)))]
fn rename_file(
    _source: &Dir,
    _from: &Path,
    _target: &Dir,
    _to: &Path,
    _file: &File,
    _replace: bool,
) -> Result<()> {
    bail!("verified no-overwrite rename is not implemented on this platform")
}

#[cfg(windows)]
fn snapshot_handle(handle: &impl std::os::windows::io::AsRawHandle) -> Result<Snapshot> {
    use std::mem::{size_of, zeroed};
    use windows_sys::Win32::Storage::FileSystem::*;
    let raw = handle.as_raw_handle();
    // SAFETY: the handle is borrowed and live; the OS writes the exact POD
    // structures associated with each information class and advertised size.
    let (id, standard, basic) = unsafe {
        let mut id: FILE_ID_INFO = zeroed();
        let mut standard: FILE_STANDARD_INFO = zeroed();
        let mut basic: FILE_BASIC_INFO = zeroed();
        for (class, ptr, size) in [
            (
                FileIdInfo,
                (&mut id as *mut FILE_ID_INFO).cast(),
                size_of::<FILE_ID_INFO>(),
            ),
            (
                FileStandardInfo,
                (&mut standard as *mut FILE_STANDARD_INFO).cast(),
                size_of::<FILE_STANDARD_INFO>(),
            ),
            (
                FileBasicInfo,
                (&mut basic as *mut FILE_BASIC_INFO).cast(),
                size_of::<FILE_BASIC_INFO>(),
            ),
        ] {
            if GetFileInformationByHandleEx(raw, class, ptr, size as u32) == 0 {
                return Err(std::io::Error::last_os_error().into());
            }
        }
        (id, standard, basic)
    };
    ensure!(
        basic.FileAttributes & FILE_ATTRIBUTE_REPARSE_POINT == 0,
        "reparse points are excluded"
    );
    ensure!(!standard.DeletePending, "file is pending deletion");
    ensure!(
        id.VolumeSerialNumber != 0 && id.FileId.Identifier.iter().any(|&b| b != 0),
        "filesystem does not expose usable file identity"
    );
    let epoch_ticks = 116_444_736_000_000_000i128;
    Ok(Snapshot {
        identity: FileIdentity {
            volume: id.VolumeSerialNumber,
            file_id: hex::encode(id.FileId.Identifier),
        },
        kind: if standard.Directory {
            EntryKind::Directory
        } else {
            EntryKind::File
        },
        len: u64::try_from(standard.EndOfFile).context("negative file size")?,
        nlink: u64::from(standard.NumberOfLinks),
        allocated_bytes: u64::try_from(standard.AllocationSize).ok(),
        modified_ns: (i128::from(basic.LastWriteTime) - epoch_ticks) * 100,
        changed_ns: Some((i128::from(basic.ChangeTime) - epoch_ticks) * 100),
        sha256: None,
    })
}

#[cfg(windows)]
fn snapshot_dir(dir: &Dir) -> Result<Snapshot> {
    snapshot_handle(dir)
}
#[cfg(windows)]
fn snapshot_file(file: &File) -> Result<Snapshot> {
    snapshot_handle(file)
}

#[cfg(windows)]
fn rename_file(
    _source: &Dir,
    _from: &Path,
    target: &Dir,
    to: &Path,
    file: &File,
    replace: bool,
) -> Result<()> {
    use std::{
        mem::{offset_of, size_of},
        os::windows::{ffi::OsStrExt, io::AsRawHandle},
    };
    use windows_sys::{
        Wdk::Storage::FileSystem::{
            FILE_RENAME_INFORMATION, FileRenameInformation, NtSetInformationFile,
        },
        Win32::{
            Foundation::{RtlNtStatusToDosError, STATUS_PENDING, STATUS_SUCCESS, WAIT_OBJECT_0},
            System::{
                IO::IO_STATUS_BLOCK,
                Threading::{INFINITE, WaitForSingleObject},
            },
        },
    };
    let name: Vec<u16> = to.as_os_str().encode_wide().collect();
    let name_bytes = name
        .len()
        .checked_mul(size_of::<u16>())
        .context("rename filename is too long")?;
    let name_length = u32::try_from(name_bytes).context("rename filename is too long")?;
    // The native contract requires sizeof(struct) plus the filename bytes,
    // including its padded fixed structure even for one-character names.
    // Reserve an additional terminator; FileNameLength excludes that zero.
    let bytes = size_of::<FILE_RENAME_INFORMATION>()
        .checked_add(name_bytes)
        .and_then(|bytes| bytes.checked_add(size_of::<u16>()))
        .context("rename buffer is too large")?;
    let buffer_length = u32::try_from(bytes).context("rename buffer is too large")?;
    // u64 storage supplies alignment for every FILE_RENAME_INFORMATION field.
    let mut storage = vec![0u64; bytes.div_ceil(size_of::<u64>())];
    let ptr = storage.as_mut_ptr().cast::<FILE_RENAME_INFORMATION>();
    let mut io_status = Box::new(IO_STATUS_BLOCK::default());
    // SAFETY: allocation is aligned and sized for the variable-length structure;
    // Names and directory handles are validated. Replacement is permitted only
    // by atomic state-file persistence, never by cleanup/restore staging.
    // The native API documents a held RootDirectory plus a simple relative name.
    // It avoids the Win32 wrapper's ERROR_INVALID_PARAMETER observed on CI,
    // without reconstructing an ambient path or reopening the source by name.
    let mut status = unsafe {
        (*ptr).Anonymous.ReplaceIfExists = replace;
        (*ptr).RootDirectory = target.as_raw_handle();
        (*ptr).FileNameLength = name_length;
        let filename = ptr
            .cast::<u8>()
            .add(offset_of!(FILE_RENAME_INFORMATION, FileName))
            .cast::<u16>();
        std::ptr::copy_nonoverlapping(name.as_ptr(), filename, name.len());
        NtSetInformationFile(
            file.as_raw_handle(),
            &mut *io_status,
            ptr.cast(),
            buffer_length,
            FileRenameInformation,
        )
    };
    // open_leaf never sets FILE_FLAG_OVERLAPPED, so cap-primitives opens a
    // synchronous handle with SYNCHRONIZE. Still retain both buffers until
    // completion if a provider unexpectedly reports STATUS_PENDING.
    if status == STATUS_PENDING {
        // SAFETY: the borrowed file handle remains live and has SYNCHRONIZE;
        // the native request's input/output buffers remain allocated.
        let wait = unsafe { WaitForSingleObject(file.as_raw_handle(), INFINITE) };
        if wait != WAIT_OBJECT_0 {
            // Do not release buffers that a pending kernel request may still
            // reference if waiting on a valid synchronous handle fails.
            let error = std::io::Error::last_os_error();
            std::mem::forget(storage);
            std::mem::forget(io_status);
            return Err(error).context("waiting for native rename completion failed");
        }
        // SAFETY: the completion wait returned successfully; Status is the
        // documented output member for the completed native request.
        status = unsafe { io_status.Anonymous.Status };
    }
    if status != STATUS_SUCCESS {
        // SAFETY: this API converts an NTSTATUS value and does not dereference
        // caller-owned memory. Native status must not be read via GetLastError.
        let code = unsafe { RtlNtStatusToDosError(status) };
        return Err(std::io::Error::from_raw_os_error(code as i32)).with_context(|| {
            format!("NtSetInformationFile(FileRenameInformation) returned NTSTATUS {status:#010x}")
        });
    }
    Ok(())
}

#[cfg(windows)]
fn delete_handle(file: &File) -> Result<()> {
    use std::{mem::size_of, os::windows::io::AsRawHandle};
    use windows_sys::Win32::Storage::FileSystem::*;
    let info = FILE_DISPOSITION_INFO { DeleteFile: true };
    // SAFETY: live DELETE-capable file handle, matching fixed-size POD structure.
    let ok = unsafe {
        SetFileInformationByHandle(
            file.as_raw_handle(),
            FileDispositionInfo,
            (&info as *const FILE_DISPOSITION_INFO).cast(),
            size_of::<FILE_DISPOSITION_INFO>() as u32,
        )
    };
    if ok == 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    Ok(())
}

#[cfg(test)]
mod hash_bound_tests {
    use super::*;
    use std::io::{self, Cursor};

    #[test]
    fn continuously_growing_input_is_rejected_after_one_extra_byte() {
        struct GrowingInput {
            consumed: usize,
        }
        impl Read for GrowingInput {
            fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
                self.consumed += buffer.len();
                // A test guard makes the old unbounded read loop fail instead
                // of hanging the test runner indefinitely.
                if self.consumed > 64 * 1024 + 1 {
                    return Err(io::Error::other("test guard: growth was not bounded"));
                }
                buffer.fill(0x5a);
                Ok(buffer.len())
            }
        }
        for expected_len in [0, 1, 64 * 1024] {
            let mut input = GrowingInput { consumed: 0 };
            let error = hash_contents(&mut input, expected_len).unwrap_err();
            assert!(error.to_string().contains("file grew while hashing"));
            assert_eq!(input.consumed as u64, expected_len + 1);
        }
    }

    #[test]
    fn bounded_hash_requires_the_complete_observed_length_and_preserves_digest() {
        for length in [0, 1, 65535, 65536, 65537] {
            let bytes = vec![0x91; length];
            let expected = crate::digest(&bytes);
            assert_eq!(
                hash_contents(&mut Cursor::new(&bytes), length as u64).unwrap(),
                expected
            );
            assert!(
                hash_contents(&mut Cursor::new(&bytes), length as u64 + 1)
                    .unwrap_err()
                    .to_string()
                    .contains("file truncated while hashing")
            );
        }
    }
}

#[cfg(test)]
mod enumeration_tests {
    use super::*;

    #[test]
    fn cancelled_enumeration_stops_both_directory_interfaces_in_an_isolated_process() {
        const CHILD: &str = "STORAGEGUARD_ENUMERATION_CANCELLATION_TEST";
        if std::env::var_os(CHILD).is_none() {
            let output = std::process::Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "fsutil::enumeration_tests::cancelled_enumeration_stops_both_directory_interfaces_in_an_isolated_process",
                    "--test-threads=1",
                ])
                .env(CHILD, "1")
                .output()
                .unwrap();
            assert!(
                output.status.success(),
                "child failed: stdout={} stderr={}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
            return;
        }
        let temporary = tempfile::tempdir().unwrap();
        std::fs::write(temporary.path().join("retained"), b"unchanged").unwrap();
        let root = SafeRoot::open(temporary.path()).unwrap();
        crate::CANCELLED.store(true, Ordering::Relaxed);
        for result in [
            root.list(Path::new("")).map(|_| ()),
            root.list_dir(&root.dir).map(|_| ()),
        ] {
            assert!(
                result
                    .unwrap_err()
                    .to_string()
                    .contains("directory enumeration cancelled")
            );
        }
        assert_eq!(
            std::fs::read(temporary.path().join("retained")).unwrap(),
            b"unchanged"
        );
    }
}

#[cfg(all(test, target_os = "linux"))]
mod mount_tests {
    use super::*;
    use std::{fs, os::fd::AsRawFd};

    #[test]
    fn statx_and_fdinfo_mount_identity_agree_for_held_file_and_directory_handles() {
        let temporary = tempfile::tempdir().unwrap();
        fs::write(temporary.path().join("file"), b"mount identity fixture").unwrap();
        let mut fast_path_verified = 0;
        for path in [
            temporary.path().to_path_buf(),
            temporary.path().join("file"),
        ] {
            let file = fs::File::open(path).unwrap();
            let fallback = fdinfo_mount_id(&file).unwrap();
            assert_ne!(fallback, 0);
            if let Some(fast) = statx_mount_id(&file) {
                assert_eq!(fast, fallback);
                fast_path_verified += 1;
            }
            assert_eq!(mount_id(&file).unwrap(), fallback);
        }
        eprintln!(
            "statx_mount_id_verified_handles={fast_path_verified}; fdinfo_verified_handles=2"
        );
    }

    #[test]
    fn missing_mount_identity_fails_closed_in_both_paths() {
        struct InvalidDescriptor;
        impl AsRawFd for InvalidDescriptor {
            fn as_raw_fd(&self) -> std::os::fd::RawFd {
                -1
            }
        }
        assert!(statx_mount_id(&InvalidDescriptor).is_none());
        assert!(mount_id(&InvalidDescriptor).is_err());
    }
}
