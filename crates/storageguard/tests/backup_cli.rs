use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    time::Instant,
};
use storageguard::{
    backup,
    config::{BackupConfig, Config, ToolBinding},
    hash_file, tools,
};

struct Fixture {
    _temporary: tempfile::TempDir,
    config: Config,
}

fn fixture() -> Fixture {
    let temporary = tempfile::tempdir().unwrap();
    let base = fs::canonicalize(temporary.path()).unwrap();
    let dev = base.join("dev");
    fs::create_dir(&dev).unwrap();
    let password = base.join("fixture-password");
    fs::write(&password, "fixture-password-not-for-real-data").unwrap();
    let mut config = Config::new(
        "backup-contract-fixture".into(),
        &dev,
        Some(&base.join("backup")),
    )
    .unwrap();
    let executable = fs::canonicalize(std::env::current_exe().unwrap()).unwrap();
    let binding = ToolBinding {
        sha256: hash_file(&executable).unwrap(),
        executable,
    };
    config.tools.insert("rustic".into(), binding.clone());
    config.tools.insert("restic".into(), binding);
    config.backup = Some(BackupConfig {
        engine: "rustic".into(),
        password_file: password,
        compression: "auto".into(),
    });
    Fixture {
        _temporary: temporary,
        config,
    }
}

#[test]
fn builds_only_explicit_non_pruning_workflows() {
    let f = fixture();
    for action in ["init", "create", "snapshots", "check", "retention-preview"] {
        let spec = backup::build_command(&f.config, action, None, None).unwrap();
        assert_eq!(spec.tool, "rustic");
        assert_eq!(spec.cwd, f.config.dev_root);
        assert!(
            !spec
                .args
                .iter()
                .any(|s| s == "--prune" || s == "prune" || s == "--password")
        );
        assert!(
            !spec
                .args
                .iter()
                .any(|s| s.contains("fixture-password-not-for-real-data"))
        );
        if action == "retention-preview" {
            assert!(spec.args.iter().any(|s| s == "--dry-run"));
        }
        if action == "check" {
            assert!(spec.args.iter().any(|s| s == "--read-data"));
        }
    }
    for action in ["prune", "forget", "repair", "self-update"] {
        assert!(backup::build_command(&f.config, action, None, None).is_err());
    }
}

#[test]
fn restore_requires_fresh_in_root_unprotected_path_and_full_id() {
    let mut f = fixture();
    let id = "a".repeat(64);
    let target = f.config.dev_root.join("fresh-restore");
    assert!(backup::build_command(&f.config, "restore", Some(&id), Some(&target)).is_ok());
    for bad in ["latest", "abc123", "--delete", "../outside", ""] {
        assert!(backup::build_command(&f.config, "restore", Some(bad), Some(&target)).is_err());
    }
    for bad in [
        f.config.dev_root.clone(),
        f.config.dev_root.join("../outside"),
        f.config.dev_root.join(".git/restore"),
    ] {
        assert!(backup::build_command(&f.config, "restore", Some(&id), Some(&bad)).is_err());
    }
    fs::create_dir(&target).unwrap();
    assert!(backup::build_command(&f.config, "restore", Some(&id), Some(&target)).is_err());
    f.config
        .exclusions
        .push(f.config.dev_root.join("protected"));
    assert!(
        backup::build_command(
            &f.config,
            "restore",
            Some(&id),
            Some(&f.config.dev_root.join("protected/fresh"))
        )
        .is_err()
    );
}

#[test]
fn refuses_implicit_profile_hooks_and_invalid_compression() {
    let mut f = fixture();
    fs::create_dir(f.config.state_dir()).unwrap();
    fs::write(
        f.config.state_dir().join("rustic-managed-profile.toml"),
        "[global.hooks]\nrun-before = ['unsafe']\n",
    )
    .unwrap();
    assert!(
        backup::build_command(&f.config, "check", None, None)
            .unwrap_err()
            .to_string()
            .contains("profile")
    );
    fs::remove_file(f.config.state_dir().join("rustic-managed-profile.toml")).unwrap();
    f.config.backup.as_mut().unwrap().compression = "99".into();
    assert!(backup::build_command(&f.config, "init", None, None).is_err());
    f.config.backup.as_mut().unwrap().compression = "-3".into();
    let spec = backup::build_command(&f.config, "init", None, None).unwrap();
    assert!(spec.args.iter().any(|s| s == "--set-compression=-3"));
    let spec = backup::build_command(&f.config, "configure", None, None).unwrap();
    assert!(
        spec.args
            .ends_with(&["config".into(), "--set-compression=-3".into()])
    );
}

#[test]
fn protected_descendant_prevents_silent_backup_omission() {
    let mut f = fixture();
    f.config
        .disposable_roots
        .push(f.config.dev_root.join("target"));
    f.config
        .exclusions
        .push(f.config.dev_root.join("target/unique-asset"));
    let spec = backup::build_command(&f.config, "create", None, None).unwrap();
    assert!(!spec.args.iter().any(|s| s == "!/target"));
}

#[cfg(unix)]
#[test]
fn refuses_symlink_cache_credentials_and_restore_ancestors() {
    use std::os::unix::fs::symlink;
    let mut f = fixture();
    fs::create_dir(f.config.state_dir()).unwrap();
    symlink(
        f.config.dev_root.parent().unwrap(),
        f.config.state_dir().join("cache"),
    )
    .unwrap();
    assert!(backup::build_command(&f.config, "check", None, None).is_err());
    fs::remove_file(f.config.state_dir().join("cache")).unwrap();
    symlink(
        f.config.dev_root.parent().unwrap(),
        f.config.dev_root.join("link"),
    )
    .unwrap();
    let id = "b".repeat(64);
    assert!(
        backup::build_command(
            &f.config,
            "restore",
            Some(&id),
            Some(&f.config.dev_root.join("link/fresh"))
        )
        .is_err()
    );
    let original = f.config.backup.as_ref().unwrap().password_file.clone();
    let link = original.with_extension("link");
    symlink(&original, &link).unwrap();
    f.config.backup.as_mut().unwrap().password_file = link;
    assert!(backup::build_command(&f.config, "check", None, None).is_err());
}

#[test]
fn restic_is_explicit_and_restore_requests_verification() {
    let mut f = fixture();
    f.config.backup.as_mut().unwrap().engine = "restic".into();
    let id = "c".repeat(64);
    let spec = backup::build_command(
        &f.config,
        "restore",
        Some(&id),
        Some(&f.config.dev_root.join("fresh")),
    )
    .unwrap();
    assert_eq!(spec.tool, "restic");
    assert!(spec.args.iter().any(|s| s == "--verify"));
    assert!(spec.args.iter().any(|s| s == "--json"));
}

fn run(
    config: &Config,
    action: &str,
    snapshot: Option<&str>,
    destination: Option<&Path>,
) -> tools::CommandResult {
    let _lock = config.lock().unwrap();
    let spec = backup::build_command(config, action, snapshot, destination).unwrap();
    let result = tools::run(&spec, config.tools.get(&spec.tool).unwrap(), 120).unwrap();
    assert!(result.success, "{action} failed: {}", result.stderr);
    result
}

fn tree_hashes(root: &Path) -> BTreeMap<PathBuf, String> {
    fn walk(root: &Path, here: &Path, out: &mut BTreeMap<PathBuf, String>) {
        for item in fs::read_dir(here).unwrap() {
            let item = item.unwrap();
            let path = item.path();
            let meta = fs::symlink_metadata(&path).unwrap();
            if meta.is_dir() {
                walk(root, &path, out)
            } else if meta.is_file() {
                out.insert(
                    path.strip_prefix(root).unwrap().to_owned(),
                    hash_file(&path).unwrap(),
                );
            } else {
                panic!("unexpected special file in ordinary-file test corpus");
            }
        }
    }
    let mut hashes = BTreeMap::new();
    walk(root, root, &mut hashes);
    hashes
}

/// Runs the real upstream binary on a disposable generated corpus. CI must
/// supply a checksum-verified native Rustic binary; absence is a failure when
/// this test is explicitly selected, never a silent pass.
#[test]
#[ignore = "requires checksum-verified STORAGEGUARD_RUSTIC_BIN; exercised in native CI"]
fn rustic_round_trip() {
    let executable = PathBuf::from(
        std::env::var_os("STORAGEGUARD_RUSTIC_BIN").expect("set STORAGEGUARD_RUSTIC_BIN"),
    );
    let executable = fs::canonicalize(executable).unwrap();
    let mut f = fixture();
    let source = f.config.dev_root.join("source");
    fs::create_dir(&source).unwrap();
    for i in 0..16 {
        fs::write(
            source.join(format!("small-{i:02}.txt")),
            format!("small source fixture {i}\n"),
        )
        .unwrap();
    }
    fs::write(
        source.join("unicode-λ-文件.txt"),
        "Unicode names and literal data\n",
    )
    .unwrap();
    let repeated = b"source-text-block\n".repeat(65536);
    fs::write(source.join("repeated.txt"), &repeated).unwrap();
    let mut pseudo_random = vec![0u8; 1024 * 1024];
    let mut x = 0x12345678_u32;
    for b in &mut pseudo_random {
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        *b = x as u8;
    }
    fs::write(source.join("binary.bin"), &pseudo_random).unwrap();
    fs::write(source.join("binary-copy.bin"), &pseudo_random).unwrap();
    fs::create_dir(source.join("empty-directory")).unwrap();
    let disposable = f.config.dev_root.join("target");
    fs::create_dir(&disposable).unwrap();
    fs::write(disposable.join("must-not-back-up"), "disposable sentinel").unwrap();
    f.config.disposable_roots.push(disposable);
    f.config.exclusions.push(source.join("unicode-λ-文件.txt")); // cleanup protection must not exclude recovery.
    fs::create_dir_all(f.config.state_dir().join("credentials")).unwrap();
    fs::write(
        f.config.state_dir().join("credentials/state-sentinel"),
        "must never reach repository",
    )
    .unwrap();
    let portable_password = f.config.state_dir().join("credentials/fixture-password");
    fs::rename(
        &f.config.backup.as_ref().unwrap().password_file,
        &portable_password,
    )
    .unwrap();
    f.config.backup.as_mut().unwrap().password_file = portable_password;
    fs::write(
        f.config.dev_root.join(".storageguard.json"),
        "local policy sentinel",
    )
    .unwrap();
    f.config.tools.insert(
        "rustic".into(),
        ToolBinding {
            sha256: hash_file(&executable).unwrap(),
            executable: executable.clone(),
        },
    );
    let before = tree_hashes(&source);
    let fixture_bytes: u64 = fs::read_dir(&source)
        .unwrap()
        .map(|e| e.unwrap().metadata().unwrap())
        .filter(|m| m.is_file())
        .map(|m| m.len())
        .sum();
    let started = Instant::now();
    let version = tools::run(
        &tools::probe(&f.config, "rustic").unwrap(),
        &f.config.tools["rustic"],
        15,
    )
    .unwrap();
    assert!(version.success);
    let init = run(&f.config, "init", None, None);
    let first = run(&f.config, "create", None, None);
    let first_snapshot: Value = serde_json::from_str(&first.stdout).unwrap();
    let first_id = first_snapshot["id"].as_str().unwrap();
    assert_eq!(first_id.len(), 64);
    assert_eq!(
        first_snapshot["summary"]["total_files_processed"]
            .as_u64()
            .unwrap(),
        before.len() as u64
    );
    let unchanged = run(&f.config, "create", None, None);
    let unchanged_snapshot: Value = serde_json::from_str(&unchanged.stdout).unwrap();
    assert_eq!(
        unchanged_snapshot["summary"]["files_unmodified"]
            .as_u64()
            .unwrap(),
        before.len() as u64
    );
    assert_eq!(
        unchanged_snapshot["summary"]["data_added_files"]
            .as_u64()
            .unwrap(),
        0
    );
    let check = run(&f.config, "check", None, None);
    let list = run(&f.config, "snapshots", None, None);
    let list_value: Value = serde_json::from_str(&list.stdout).unwrap();
    let preview = run(&f.config, "retention-preview", None, None);
    assert!(serde_json::from_str::<Value>(&preview.stdout).is_ok());
    let after_preview: Value =
        serde_json::from_str(&run(&f.config, "snapshots", None, None).stdout).unwrap();
    assert_eq!(
        list_value, after_preview,
        "retention preview must not remove snapshots"
    );
    f.config.backup.as_mut().unwrap().compression = "3".into();
    let configure = run(&f.config, "configure", None, None);
    f.config.backup.as_mut().unwrap().compression = "auto".into();
    let destination = f.config.state_dir().join("restore-test");
    let restore = run(&f.config, "restore", Some(first_id), Some(&destination));
    let after = tree_hashes(&destination.join("source"));
    assert_eq!(before, after);
    assert!(destination.join("source/empty-directory").is_dir());
    assert!(!destination.join("target").exists());
    assert!(!destination.join(".storageguard").exists());
    assert!(!destination.join(".storageguard.json").exists());
    assert_eq!(
        tree_hashes(&source),
        before,
        "backup and restore must not modify original source"
    );
    let password = f.config.backup.as_ref().unwrap().password_file.clone();
    fs::write(&password, "incorrect-fixture-password").unwrap();
    let spec = backup::build_command(&f.config, "check", None, None).unwrap();
    let wrong_password = tools::run(&spec, &f.config.tools["rustic"], 30).unwrap();
    assert!(!wrong_password.command_succeeded && !wrong_password.success);
    let receipt = json!({
        "schema_version":1,"test":"rustic_round_trip","platform":std::env::consts::OS,
        "architecture":std::env::consts::ARCH,"rustic_version":version.stdout.trim(),
        "rustic_executable_sha256":f.config.tools["rustic"].sha256,
        "generated_fixture_files":before.len(),"generated_fixture_bytes":fixture_bytes,
        "independent_sha256_round_trip":true,"empty_directory_restored":true,
        "cleanup_protected_file_backed_up":true,"state_credentials_and_policy_excluded":true,
        "disposable_root_excluded":true,"unchanged_snapshot_new_file_bytes":0,
        "retention_preview_preserved_snapshots":true,"wrong_password_rejected":true,
        "explicit_compression_configuration":configure.success,
        "full_repository_read_data_check":true,"metadata_fidelity_verified":false,
        "elapsed_ms":{"init":init.elapsed_ms,"initial_backup":first.elapsed_ms,"unchanged_backup":unchanged.elapsed_ms,
            "full_check":check.elapsed_ms,"restore":restore.elapsed_ms,"total_fixture":started.elapsed().as_millis()},
        "limits":"Synthetic small fixture; not a user-data benchmark, ACL/ADS/system-image proof, or Windows validation when platform is not windows."
    });
    println!("{}", serde_json::to_string_pretty(&receipt).unwrap());
    if let Some(path) = std::env::var_os("STORAGEGUARD_BACKUP_EVIDENCE") {
        storageguard::write_new_json(Path::new(&path), &receipt).unwrap();
    }
}
