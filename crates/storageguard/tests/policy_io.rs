use serde_json::{Value, json};
use std::fs;
use storageguard::{config::Config, digest, hash_file, read_json, write_new_json};

fn fixture() -> (tempfile::TempDir, Config, std::path::PathBuf) {
    let temp = tempfile::tempdir().unwrap();
    let dev = temp.path().join("dev");
    fs::create_dir(&dev).unwrap();
    let policy = dev.join("policy.json");
    let config = Config::new("fixture".into(), &dev, None).unwrap();
    config.save_new(&policy).unwrap();
    (temp, config, policy)
}

#[test]
fn stale_policy_writer_cannot_erase_another_edit() {
    let (_temp, original, policy) = fixture();
    let expected = original.digest().unwrap();
    let mut first = original.clone();
    first.budget_bytes = Some(1234);
    first.replace_if_unchanged(&policy, &expected).unwrap();
    let mut stale = original;
    stale.keep_last = 17;
    assert!(stale.replace_if_unchanged(&policy, &expected).is_err());
    let retained = Config::load(&policy).unwrap();
    assert_eq!(retained.budget_bytes, Some(1234));
    assert_eq!(retained.keep_last, 3);
}

#[test]
fn policy_cannot_make_itself_disposable_or_change_its_root() {
    let (_temp, original, policy) = fixture();
    let original_bytes = fs::read(&policy).unwrap();
    let mut changed = original.clone();
    changed
        .disposable_roots
        .push(original.dev_root.join("policy.json"));
    assert!(
        format!("{:#}", changed.replace(&policy).unwrap_err())
            .contains("policy file must remain outside disposable outputs")
    );
    let other = original.dev_root.join("other");
    fs::create_dir(&other).unwrap();
    changed.disposable_roots.clear();
    changed.dev_root = other.clone();
    assert!(changed.replace(&policy).is_err());
    assert!(!other.join(".storageguard").exists());
    assert_eq!(fs::read(&policy).unwrap(), original_bytes);
}

#[test]
fn lock_excludes_other_cooperating_writers() {
    let (_temp, config, _policy) = fixture();
    let first = config.lock().unwrap();
    assert!(config.lock().is_err());
    drop(first);
    assert!(config.lock().is_ok());
}

#[test]
fn invalid_backup_compression_is_rejected_before_persisting() {
    let (_temp, mut config, policy) = fixture();
    let original = fs::read(&policy).unwrap();
    let password = config.dev_root.join(".storageguard/credentials/password");
    fs::create_dir_all(password.parent().unwrap()).unwrap();
    fs::write(&password, b"synthetic secret").unwrap();
    config.backup = Some(storageguard::config::BackupConfig {
        engine: "rustic".into(),
        password_file: password,
        compression: "not-a-level".into(),
    });
    assert!(config.replace(&policy).is_err());
    assert_eq!(fs::read(&policy).unwrap(), original);
}

#[test]
fn bounded_json_and_artifact_reads_preserve_full_contents() {
    let (_temp, config, _policy) = fixture();
    let path = config.dev_root.join("unicode-report.json");
    let value =
        json!({"name":"preserve é 世界", "values": [0, 1, 255], "nested":{"complete":true}});
    write_new_json(&path, &value).unwrap();
    assert_eq!(read_json::<Value>(&path).unwrap(), value);
    let bytes = fs::read(&path).unwrap();
    assert_eq!(hash_file(&path).unwrap(), digest(&bytes));
    assert!(write_new_json(&path, &json!({"overwrite":true})).is_err());
    assert_eq!(fs::read(&path).unwrap(), bytes);

    let oversized = config.dev_root.join("oversized.json");
    fs::File::create(&oversized)
        .unwrap()
        .set_len(64 * 1024 * 1024 + 1)
        .unwrap();
    assert!(read_json::<Value>(&oversized).is_err());
    assert!(hash_file(&config.dev_root).is_err());
    assert!(read_json::<Value>(&config.dev_root).is_err());
}

#[cfg(unix)]
#[test]
fn state_locks_reject_dangling_links_hardlinks_and_special_files() {
    use std::os::unix::{ffi::OsStrExt, fs::symlink};
    let (_temp, config, _policy) = fixture();
    fs::create_dir(config.state_dir()).unwrap();
    let lock = config.state_dir().join("operation.lock");
    let missing = config.dev_root.join("must-not-create");
    symlink(&missing, &lock).unwrap();
    assert!(config.lock().is_err());
    assert!(!missing.exists());
    fs::remove_file(&lock).unwrap();
    let source = config.dev_root.join("preserve");
    fs::write(&source, b"untouched").unwrap();
    fs::hard_link(&source, &lock).unwrap();
    assert!(config.lock().is_err());
    assert_eq!(fs::read(&source).unwrap(), b"untouched");
    fs::remove_file(&lock).unwrap();
    let name = std::ffi::CString::new(lock.as_os_str().as_bytes()).unwrap();
    // SAFETY: the CString is terminated and lives through this fixture-only call.
    assert_eq!(unsafe { libc::mkfifo(name.as_ptr(), 0o600) }, 0);
    assert!(config.lock().is_err());
    assert!(read_json::<Value>(&lock).is_err());
    assert!(hash_file(&lock).is_err());
}

#[cfg(unix)]
#[test]
fn evidence_reads_and_writes_reject_linked_ancestors_and_leaves() {
    use std::os::unix::fs::symlink;
    let (temp, config, policy) = fixture();
    let outside = temp.path().join("outside");
    fs::create_dir(&outside).unwrap();
    fs::write(outside.join("input.json"), b"{\"outside\":true}").unwrap();
    let alias = config.dev_root.join("alias");
    symlink(&outside, &alias).unwrap();
    assert!(read_json::<Value>(&alias.join("input.json")).is_err());
    assert!(hash_file(&alias.join("input.json")).is_err());
    assert!(write_new_json(&alias.join("new.json"), &json!({})).is_err());
    assert!(!outside.join("new.json").exists());
    let linked_policy = config.dev_root.join("linked-policy.json");
    symlink(&policy, &linked_policy).unwrap();
    assert!(Config::load(&linked_policy).is_err());
}

#[cfg(unix)]
#[test]
fn atomic_policy_replacement_preserves_private_permissions() {
    use std::os::unix::fs::PermissionsExt;
    let (_temp, mut config, policy) = fixture();
    fs::set_permissions(&policy, fs::Permissions::from_mode(0o600)).unwrap();
    config.budget_bytes = Some(99);
    config.replace(&policy).unwrap();
    assert_eq!(
        fs::metadata(&policy).unwrap().permissions().mode() & 0o777,
        0o600
    );
    assert_eq!(Config::load(&policy).unwrap().budget_bytes, Some(99));
    assert!(config.dev_root.read_dir().unwrap().all(|entry| {
        !entry
            .unwrap()
            .file_name()
            .to_string_lossy()
            .starts_with(".storageguard-write-")
    }));
}

#[test]
fn filesystem_root_cannot_become_the_development_root() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().ancestors().last().unwrap();
    assert!(Config::new("invalid-root".into(), root, None).is_err());
}
