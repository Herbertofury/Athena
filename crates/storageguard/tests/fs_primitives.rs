use std::{fs, path::Path};
use storageguard::fsutil::{EntryKind, SafeRoot};
use tempfile::TempDir;

fn fixture() -> (TempDir, SafeRoot) {
    let temp = TempDir::new().unwrap();
    fs::create_dir(temp.path().join("stage")).unwrap();
    fs::write(temp.path().join("source"), b"reviewed bytes").unwrap();
    let root = SafeRoot::open(temp.path()).unwrap();
    (temp, root)
}

#[test]
fn atomic_staging_never_overwrites_an_existing_destination() {
    let (temp, root) = fixture();
    let expected = root.inspect(Path::new("source"), true).unwrap();
    fs::write(temp.path().join("stage/item"), b"independent data").unwrap();
    assert!(
        root.stage_file(Path::new("source"), Path::new("stage/item"), &expected)
            .is_err()
    );
    assert_eq!(
        fs::read(temp.path().join("source")).unwrap(),
        b"reviewed bytes"
    );
    assert_eq!(
        fs::read(temp.path().join("stage/item")).unwrap(),
        b"independent data"
    );
}

#[test]
fn state_replacement_is_atomic_and_preserves_permissions_and_unrelated_files() {
    use std::io::Write;
    let (temp, root) = fixture();
    root.create_dir_all(Path::new("state/nested")).unwrap();
    let relative = Path::new("state/nested/receipt.json");
    let mut file = root.create_file_new(relative).unwrap();
    file.write_all(b"original state").unwrap();
    file.sync_all().unwrap();
    drop(file);
    let path = temp.path().join(relative);
    let permissions = fs::metadata(&path).unwrap().permissions();
    // A temp name left by an older interrupted implementation must not lock
    // every later state update out of this process.
    let legacy_temporary = path.with_extension(format!("{}.tmp", std::process::id()));
    fs::write(&legacy_temporary, b"prior interruption evidence").unwrap();
    for bytes in [b"updated state".as_slice(), b"another complete update"] {
        root.atomic_replace(relative, bytes).unwrap();
        assert_eq!(fs::read(&path).unwrap(), bytes);
    }
    assert_eq!(fs::metadata(&path).unwrap().permissions(), permissions);
    assert_eq!(
        fs::read(&legacy_temporary).unwrap(),
        b"prior interruption evidence"
    );
    assert_eq!(
        fs::read(temp.path().join("source")).unwrap(),
        b"reviewed bytes"
    );
}

#[test]
fn hardlinked_state_and_lock_files_are_never_replaced_or_locked() {
    let (temp, root) = fixture();
    fs::hard_link(temp.path().join("source"), temp.path().join("alias")).unwrap();
    assert!(
        root.atomic_replace(Path::new("source"), b"replacement")
            .is_err()
    );
    assert!(root.open_lock(Path::new("alias")).is_err());
    assert_eq!(
        fs::read(temp.path().join("source")).unwrap(),
        b"reviewed bytes"
    );
    assert_eq!(
        fs::read(temp.path().join("alias")).unwrap(),
        b"reviewed bytes"
    );
    let lock = root.open_lock(Path::new("plain.lock")).unwrap();
    lock.try_lock().unwrap();
    lock.unlock().unwrap();
}

#[test]
fn file_parent_capability_can_pin_a_filesystem_root_without_making_it_a_dev_root() {
    let temp = TempDir::new().unwrap();
    let anchor = temp.path().ancestors().last().unwrap();
    let path = anchor.join("storageguard-parent-test-not-created");
    let (parent, leaf) = SafeRoot::open_parent(&path).unwrap();
    assert_eq!(parent.path(), anchor);
    assert_eq!(leaf, Path::new("storageguard-parent-test-not-created"));
    assert!(SafeRoot::open(anchor).is_err());
}

#[cfg(unix)]
#[test]
fn state_io_rejects_leaf_and_ancestor_symlinks_including_dangling_links() {
    use std::os::unix::fs::symlink;
    let (temp, root) = fixture();
    symlink("absent", temp.path().join("dangling")).unwrap();
    symlink("source", temp.path().join("linked-state")).unwrap();
    symlink("stage", temp.path().join("linked-parent")).unwrap();
    assert!(root.open_lock(Path::new("dangling")).is_err());
    assert!(root.read_regular_file(Path::new("linked-state")).is_err());
    assert!(
        root.atomic_replace(Path::new("linked-state"), b"bad")
            .is_err()
    );
    assert!(
        root.create_file_new(Path::new("linked-parent/new"))
            .is_err()
    );
    assert!(
        root.create_dir_all(Path::new("linked-parent/deep"))
            .is_err()
    );
    assert!(!temp.path().join("absent").exists());
    assert!(!temp.path().join("stage/new").exists());
    assert!(!temp.path().join("stage/deep").exists());
    assert_eq!(
        fs::read(temp.path().join("source")).unwrap(),
        b"reviewed bytes"
    );
}

#[test]
fn single_character_destinations_stage_and_restore_correctly() {
    let (temp, root) = fixture();
    let expected = root.inspect(Path::new("source"), true).unwrap();
    let staged = root
        .stage_file(Path::new("source"), Path::new("stage/a"), &expected)
        .unwrap();
    let restored = root
        .stage_file(Path::new("stage/a"), Path::new("x"), &staged)
        .unwrap();
    assert_eq!(restored.sha256, expected.sha256);
    assert_eq!(fs::read(temp.path().join("x")).unwrap(), b"reviewed bytes");
}

#[cfg(windows)]
#[test]
fn windows_rename_uses_the_selected_directory_and_utf16_filename() {
    let (temp, root) = fixture();
    let name = "\u{5907}\u{4efd}-\u{1f4e6}";
    let decoy = temp.path().join(name);
    fs::write(&decoy, b"unselected same-name file").unwrap();
    let expected = root.inspect(Path::new("source"), true).unwrap();
    let destination = Path::new("stage").join(name);
    let staged = root
        .stage_file(Path::new("source"), &destination, &expected)
        .unwrap();
    assert_eq!(staged.identity, expected.identity);
    assert_eq!(staged.sha256, expected.sha256);
    assert!(!temp.path().join("source").exists());
    assert_eq!(fs::read(&decoy).unwrap(), b"unselected same-name file");
    assert_eq!(
        fs::read(temp.path().join(&destination)).unwrap(),
        b"reviewed bytes"
    );
    let restored = root
        .stage_file(&destination, Path::new("source"), &staged)
        .unwrap();
    assert_eq!(restored.identity, expected.identity);
    root.remove_staged_file(Path::new("source"), &restored)
        .unwrap();
    assert!(!temp.path().join("source").exists());
    assert_eq!(fs::read(decoy).unwrap(), b"unselected same-name file");
}

#[test]
fn staged_modification_blocks_exact_file_removal() {
    let (temp, root) = fixture();
    let expected = root.inspect(Path::new("source"), true).unwrap();
    let staged = root
        .stage_file(Path::new("source"), Path::new("stage/item"), &expected)
        .unwrap();
    fs::write(temp.path().join("stage/item"), b"new data must survive").unwrap();
    assert!(
        root.remove_staged_file(Path::new("stage/item"), &staged)
            .is_err()
    );
    assert_eq!(
        fs::read(temp.path().join("stage/item")).unwrap(),
        b"new data must survive"
    );
}

#[test]
fn relative_api_refuses_escape_and_root_deletion() {
    let (temp, root) = fixture();
    for path in [
        temp.path().join("source"),
        "../source".into(),
        "stage/../source".into(),
    ] {
        assert!(root.inspect(&path, true).is_err());
    }
    let directory = root.inspect(Path::new("stage"), true).unwrap();
    assert_eq!(directory.kind, EntryKind::Directory);
    assert!(
        root.remove_staged_file(Path::new("stage"), &directory)
            .is_err()
    );
    assert!(
        root.stage_file(Path::new("stage"), Path::new("new-stage"), &directory)
            .is_err()
    );
}

#[test]
fn adding_a_hardlink_after_staging_blocks_deletion() {
    let (temp, root) = fixture();
    let expected = root.inspect(Path::new("source"), true).unwrap();
    let staged = root
        .stage_file(Path::new("source"), Path::new("stage/item"), &expected)
        .unwrap();
    fs::hard_link(temp.path().join("stage/item"), temp.path().join("new-link")).unwrap();
    assert!(
        root.remove_staged_file(Path::new("stage/item"), &staged)
            .is_err()
    );
    assert!(temp.path().join("stage/item").exists());
}

#[test]
fn an_os_locked_file_is_preserved_until_released() {
    let (temp, root) = fixture();
    let expected = root.inspect(Path::new("source"), true).unwrap();
    let held = fs::File::options()
        .read(true)
        .write(true)
        .open(temp.path().join("source"))
        .unwrap();
    held.try_lock().unwrap();
    assert!(
        root.stage_file(Path::new("source"), Path::new("stage/item"), &expected)
            .is_err()
    );
    assert!(temp.path().join("source").exists());
    held.unlock().unwrap();
    drop(held);
    let staged = root
        .stage_file(Path::new("source"), Path::new("stage/item"), &expected)
        .unwrap();
    let held = fs::File::options()
        .read(true)
        .write(true)
        .open(temp.path().join("stage/item"))
        .unwrap();
    held.try_lock().unwrap();
    assert!(
        root.remove_staged_file(Path::new("stage/item"), &staged)
            .is_err()
    );
    assert!(temp.path().join("stage/item").exists());
    held.unlock().unwrap();
}

#[cfg(windows)]
#[test]
fn readonly_windows_file_is_not_moved_or_unprotected() {
    let (temp, root) = fixture();
    let path = temp.path().join("source");
    let original_permissions = fs::metadata(&path).unwrap().permissions();
    let mut permissions = original_permissions.clone();
    permissions.set_readonly(true);
    fs::set_permissions(&path, permissions).unwrap();
    let expected = root.inspect(Path::new("source"), true).unwrap();
    assert!(
        root.stage_file(Path::new("source"), Path::new("stage/item"), &expected)
            .is_err()
    );
    assert!(fs::metadata(&path).unwrap().permissions().readonly());
    // Only restore the fixture's original permissions so TempDir can dispose it.
    fs::set_permissions(&path, original_permissions).unwrap();
}

#[cfg(windows)]
#[test]
fn verification_reads_share_our_delete_handle_without_allowing_writers() {
    use std::os::windows::fs::OpenOptionsExt;
    use windows_sys::Win32::Storage::FileSystem::{DELETE, FILE_GENERIC_READ, FILE_SHARE_READ};
    let (temp, root) = fixture();
    let expected = root.inspect(Path::new("source"), true).unwrap();
    let path = temp.path().join("source");
    // Match StorageGuard's mutation-handle permissions and sharing. Its
    // verification reader must coexist with DELETE access without permitting
    // another writer or deleter to acquire a conflicting handle.
    let held = fs::OpenOptions::new()
        .access_mode(FILE_GENERIC_READ | DELETE)
        .share_mode(FILE_SHARE_READ)
        .open(&path)
        .unwrap();
    assert_eq!(root.inspect(Path::new("source"), true).unwrap(), expected);
    assert!(fs::OpenOptions::new().write(true).open(&path).is_err());
    assert!(fs::remove_file(&path).is_err());
    assert_eq!(fs::read(&path).unwrap(), b"reviewed bytes");
    drop(held);
}

#[cfg(unix)]
#[test]
fn leaf_links_and_staging_parent_links_are_never_followed() {
    use std::os::unix::fs::symlink;
    let (temp, root) = fixture();
    symlink("source", temp.path().join("alias")).unwrap();
    assert!(root.inspect(Path::new("alias"), true).is_err());
    let expected = root.inspect(Path::new("source"), true).unwrap();
    symlink(temp.path(), temp.path().join("linked-stage")).unwrap();
    assert!(
        root.stage_file(
            Path::new("source"),
            Path::new("linked-stage/new"),
            &expected
        )
        .is_err()
    );
    assert!(temp.path().join("source").exists());
    assert!(!temp.path().join("new").exists());
}

#[cfg(unix)]
#[test]
fn configured_root_alias_is_rejected() {
    use std::os::unix::fs::symlink;
    let temp = TempDir::new().unwrap();
    fs::create_dir(temp.path().join("actual")).unwrap();
    symlink("actual", temp.path().join("alias")).unwrap();
    assert!(SafeRoot::open(&temp.path().join("alias")).is_err());
}

#[cfg(unix)]
#[test]
fn special_file_is_rejected_without_blocking_on_fifo() {
    use std::{ffi::CString, os::unix::ffi::OsStrExt};
    let (temp, root) = fixture();
    let name = CString::new(temp.path().join("pipe").as_os_str().as_bytes()).unwrap();
    // SAFETY: the path is a fresh task-owned temporary path with no nul bytes.
    assert_eq!(unsafe { libc::mkfifo(name.as_ptr(), 0o600) }, 0);
    assert!(root.inspect(Path::new("pipe"), true).is_err());
}

#[test]
fn policy_paths_remain_stable_when_missing_roots_are_created() {
    use storageguard::config::{Config, set_path_list};
    let temp = TempDir::new().unwrap();
    let dev = temp.path().join("Development");
    let backup = temp.path().join("Recovery");
    fs::create_dir(&dev).unwrap();
    let protected = dev.join("FutureProtected/Deep");
    let mut config = Config::new("path-stability".into(), &dev, Some(&backup)).unwrap();
    set_path_list(&mut config, "exclusion", true, &protected).unwrap();
    let policy = dev.join(".storageguard.json");
    config.save_new(&policy).unwrap();
    let before = config.digest().unwrap();
    assert_eq!(Config::load(&policy).unwrap().digest().unwrap(), before);
    fs::create_dir_all(&backup).unwrap();
    fs::create_dir_all(&protected).unwrap();
    let after = Config::load(&policy).unwrap();
    assert_eq!(after.digest().unwrap(), before);
    assert!(after.protected(&fs::canonicalize(&protected).unwrap().join("new-file")));
}

#[cfg(windows)]
#[test]
fn manually_edited_windows_prefix_and_case_aliases_cannot_weaken_protection() {
    use storageguard::config::{Config, set_path_list};
    let temp = TempDir::new().unwrap();
    let dev = temp.path().join("DevelopmentMixedCase");
    let backup = temp.path().join("RecoveryMixedCase");
    for path in [
        &dev,
        &backup,
        &dev.join("Disposable"),
        &dev.join("Disposable/Protected"),
        &dev.join("InstallTarget"),
    ] {
        fs::create_dir_all(path).unwrap();
    }
    let mut config = Config::new("windows-alias".into(), &dev, Some(&backup)).unwrap();
    set_path_list(
        &mut config,
        "exclusion",
        true,
        &dev.join("Disposable/Protected"),
    )
    .unwrap();
    set_path_list(&mut config, "deployment", true, &dev.join("InstallTarget")).unwrap();
    set_path_list(&mut config, "disposable", true, &dev.join("Disposable")).unwrap();
    let digest = config.digest().unwrap();
    let policy = dev.join(".storageguard.json");
    let mut document = serde_json::to_value(&config).unwrap();
    let alias = |value: &mut serde_json::Value| {
        let original = value.as_str().unwrap();
        let normal = original.strip_prefix(r"\\?\").unwrap_or(original);
        *value = normal.to_ascii_lowercase().into();
    };
    for name in ["dev_root", "backup_root"] {
        alias(&mut document[name]);
    }
    for name in ["exclusions", "deployment_targets", "disposable_roots"] {
        for path in document[name].as_array_mut().unwrap() {
            alias(path);
        }
    }
    fs::write(&policy, serde_json::to_vec(&document).unwrap()).unwrap();
    let loaded = Config::load(&policy).unwrap();
    assert_eq!(loaded.digest().unwrap(), digest);
    assert!(loaded.protected(&config.dev_root.join("Disposable/Protected/save.bin")));
    assert!(loaded.protected(&config.dev_root.join("InstallTarget/new-build")));
    assert!(!loaded.disposable(Path::new("Disposable/Protected/save.bin")));
    assert!(loaded.disposable(Path::new("Disposable/unprotected.bin")));
}

#[cfg(windows)]
#[test]
fn verbatim_windows_root_checks_descendant_junction_before_missing_tail() {
    use std::process::Command;
    use storageguard::config::normalize;
    let temp = TempDir::new().unwrap();
    fs::create_dir(temp.path().join("actual")).unwrap();
    fs::write(
        temp.path().join("actual/keep.txt"),
        b"protected junction target",
    )
    .unwrap();
    let base = fs::canonicalize(temp.path()).unwrap();
    assert!(base.to_str().unwrap().starts_with(r"\\?\"));
    assert_eq!(normalize(&base, &base).unwrap(), base);
    let future = base.join("future/deep");
    assert_eq!(normalize(&future, &base).unwrap(), future);

    // A junction requires no Developer Mode symbolic-link privilege. The
    // command is constant; paths are task-owned relative names under cwd.
    let output = Command::new("cmd.exe")
        .args(["/D", "/C", "mklink /J link actual"])
        .current_dir(temp.path())
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "junction fixture failed: {} {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    for path in [base.join("link/keep.txt"), base.join("link/missing-tail")] {
        let error = normalize(&path, &base).unwrap_err().to_string();
        assert!(
            error.contains("reparse point") || error.contains("link component"),
            "expected descendant junction rejection, got {error}"
        );
    }
    assert!(SafeRoot::open(&base.join("link")).is_err());
    fs::remove_dir(temp.path().join("link")).unwrap();
    assert_eq!(
        fs::read(temp.path().join("actual/keep.txt")).unwrap(),
        b"protected junction target"
    );
}

#[cfg(windows)]
#[test]
fn windows_drive_relative_paths_cannot_select_an_implicit_drive_directory() {
    use storageguard::config::normalize;
    let temp = TempDir::new().unwrap();
    for path in [r"C:relative", r"\root-relative", r"\\?\C:relative"] {
        assert!(normalize(Path::new(path), temp.path()).is_err());
    }
}
