use std::{fs, path::PathBuf};
use storageguard::{
    config::{Config, set_path_list},
    plan::{self, Action},
    scan,
};
use tempfile::TempDir;

struct Fixture {
    _temp: TempDir,
    config: Config,
    policy: PathBuf,
}
impl Fixture {
    fn new() -> Self {
        let temp = TempDir::new().unwrap();
        let dev = temp.path().join("development");
        fs::create_dir(&dev).unwrap();
        fs::create_dir(dev.join("build-output")).unwrap();
        fs::write(dev.join("build-output/a.bin"), b"disposable fixture bytes").unwrap();
        fs::write(dev.join("keep.txt"), b"retained source").unwrap();
        let mut config =
            Config::new("fixture".into(), &dev, Some(&temp.path().join("recovery"))).unwrap();
        set_path_list(&mut config, "disposable", true, &dev.join("build-output")).unwrap();
        let policy = dev.join(".storageguard.json");
        config.save_new(&policy).unwrap();
        Self {
            _temp: temp,
            config,
            policy,
        }
    }
    fn make(&self, action: Action) -> plan::Plan {
        plan::create(
            &self.config,
            vec!["build-output".into()],
            action,
            "test-worker".into(),
            "Reproducible test fixture; no user data".into(),
            100,
        )
        .unwrap()
    }
    fn apply(&self, p: &plan::Plan) -> anyhow::Result<plan::Journal> {
        plan::apply(
            &self.config,
            &self.policy,
            p,
            &p.id,
            "synthetic fixture test authorization",
        )
    }
}

#[test]
fn quarantine_and_restore_preserve_bytes_and_unselected_source() {
    let f = Fixture::new();
    let p = f.make(Action::Quarantine);
    let j = f.apply(&p).unwrap();
    assert_eq!(j.status, "quarantined", "execution receipt: {j:#?}");
    assert!(!f.config.dev_root.join("build-output/a.bin").exists());
    assert_eq!(
        fs::read(f.config.dev_root.join(&j.entries[0].staged)).unwrap(),
        b"disposable fixture bytes"
    );
    assert_eq!(
        fs::read(f.config.dev_root.join("keep.txt")).unwrap(),
        b"retained source"
    );
    assert_eq!(j.actual_reclaimed_bytes, None);
    let receipt = f
        .config
        .state_dir()
        .join("receipts")
        .join(format!("{}.json", p.id));
    let restored = plan::restore(&f.config, &receipt).unwrap();
    assert_eq!(restored.status, "restored");
    assert_eq!(
        fs::read(f.config.dev_root.join("build-output/a.bin")).unwrap(),
        b"disposable fixture bytes"
    );
}

#[test]
fn approved_delete_removes_only_exact_files_and_reports_no_fictitious_free_space() {
    let f = Fixture::new();
    let p = f.make(Action::Delete);
    let j = f.apply(&p).unwrap();
    assert_eq!(j.status, "deleted", "execution receipt: {j:#?}");
    assert!(j.entries.iter().all(|e| e.state == "deleted"));
    assert!(!f.config.dev_root.join("build-output/a.bin").exists());
    assert!(f.config.dev_root.join("keep.txt").exists());
    assert_eq!(j.actual_reclaimed_bytes, None);
    assert!(f.apply(&p).is_err(), "approval is not replayable");
}

#[test]
fn changing_bytes_without_changing_length_invalidates_plan() {
    let f = Fixture::new();
    let p = f.make(Action::Delete);
    let path = f.config.dev_root.join("build-output/a.bin");
    let before = fs::metadata(&path).unwrap().modified().unwrap();
    fs::write(&path, b"DISPOSABLE FIXTURE BYTES").unwrap();
    fs::File::options()
        .write(true)
        .open(&path)
        .unwrap()
        .set_modified(before)
        .unwrap();
    assert!(f.apply(&p).is_err());
    assert!(path.exists());
}

#[test]
fn same_bytes_replacement_with_new_identity_is_rejected() {
    let f = Fixture::new();
    let p = f.make(Action::Delete);
    let original = f.config.dev_root.join("build-output/a.bin");
    fs::rename(&original, f.config.dev_root.join("original-kept")).unwrap();
    fs::write(&original, b"disposable fixture bytes").unwrap();
    assert!(f.apply(&p).is_err());
    assert!(original.exists());
}

#[test]
fn new_file_after_review_invalidates_whole_batch() {
    let f = Fixture::new();
    let p = f.make(Action::Delete);
    fs::write(f.config.dev_root.join("build-output/new.bin"), b"new work").unwrap();
    assert!(f.apply(&p).is_err());
    assert!(f.config.dev_root.join("build-output/a.bin").exists());
}

#[test]
fn changed_policy_and_wrong_approval_are_rejected() {
    let mut f = Fixture::new();
    let p = f.make(Action::Delete);
    assert!(plan::apply(&f.config, &f.policy, &p, "incorrect", "test").is_err());
    f.config.keep_last += 1;
    f.config.replace(&f.policy).unwrap();
    assert!(f.apply(&p).is_err());
    assert!(f.config.dev_root.join("build-output/a.bin").exists());
}

#[test]
fn approved_payload_must_match_literal_inventory_paths_and_classification() {
    let f = Fixture::new();
    for change_path in [true, false] {
        let mut p = f.make(Action::Quarantine);
        let entry = p
            .payload
            .entries
            .iter_mut()
            .find(|entry| entry.path == std::path::Path::new("build-output/a.bin"))
            .unwrap();
        if change_path {
            entry.path = "build-output/./a.bin".into();
        } else {
            entry.classification = "changed classification".into();
        }
        p.id = storageguard::hash_json(&p.payload).unwrap();
        assert!(f.apply(&p).is_err());
        assert!(f.config.dev_root.join("build-output/a.bin").exists());
        assert!(!f.config.state_dir().join("receipts").exists());
    }
}

#[test]
fn edited_policy_file_is_rechecked_even_if_callers_config_is_stale() {
    let f = Fixture::new();
    let p = f.make(Action::Delete);
    let mut changed = f.config.clone();
    changed.keep_last = 9;
    changed.replace(&f.policy).unwrap();
    assert!(f.apply(&p).is_err());
}

#[test]
fn exclusions_inside_disposable_roots_preserve_protected_files() {
    let mut f = Fixture::new();
    let protected = f.config.dev_root.join("build-output/protected");
    fs::create_dir(&protected).unwrap();
    fs::write(protected.join("save.dat"), b"unique data").unwrap();
    set_path_list(&mut f.config, "exclusion", true, &protected).unwrap();
    f.config.replace(&f.policy).unwrap();
    let p = f.make(Action::Delete);
    assert_eq!(p.payload.skipped.len(), 1);
    let j = f.apply(&p).unwrap();
    assert_eq!(j.status, "deleted", "execution receipt: {j:#?}");
    assert_eq!(
        fs::read(protected.join("save.dat")).unwrap(),
        b"unique data"
    );
}

#[test]
fn multiple_excluded_subtrees_allow_unchanged_plan_quarantine_and_restore() {
    let mut f = Fixture::new();
    for name in ["protected-a", "protected-b", "protected-c"] {
        let protected = f.config.dev_root.join("build-output").join(name);
        fs::create_dir(&protected).unwrap();
        fs::write(protected.join("save.dat"), name.as_bytes()).unwrap();
        set_path_list(&mut f.config, "exclusion", true, &protected).unwrap();
    }
    f.config.replace(&f.policy).unwrap();
    let p = f.make(Action::Quarantine);
    assert_eq!(p.payload.skipped.len(), 3);
    let j = f.apply(&p).unwrap();
    assert_eq!(j.status, "quarantined", "execution receipt: {j:#?}");
    assert!(!f.config.dev_root.join("build-output/a.bin").exists());
    let receipt = f
        .config
        .state_dir()
        .join("receipts")
        .join(format!("{}.json", p.id));
    let restored = plan::restore_checked(&f.config, &f.policy, &receipt).unwrap();
    assert_eq!(restored.status, "restored");
    assert_eq!(
        fs::read(f.config.dev_root.join("build-output/a.bin")).unwrap(),
        b"disposable fixture bytes"
    );
    for name in ["protected-a", "protected-b", "protected-c"] {
        assert_eq!(
            fs::read(
                f.config
                    .dev_root
                    .join("build-output")
                    .join(name)
                    .join("save.dat")
            )
            .unwrap(),
            name.as_bytes()
        );
    }
}

#[test]
fn active_lease_blocks_planning_and_late_lease_blocks_apply() {
    let f = Fixture::new();
    let p = f.make(Action::Delete);
    plan::acquire(
        &f.config,
        "worker-1".into(),
        "builder".into(),
        vec!["build-output".into()],
    )
    .unwrap();
    assert!(f.apply(&p).is_err());
    assert!(
        plan::create(
            &f.config,
            vec!["build-output".into()],
            Action::Delete,
            "me".into(),
            "fixture".into(),
            100
        )
        .is_err()
    );
    assert!(plan::release(&f.config, "worker-1", "wrong-owner").is_err());
    plan::release(&f.config, "worker-1", "builder").unwrap();
    assert!(plan::leases(&f.config).unwrap().is_empty());
}

#[test]
fn hardlinks_are_counted_once_and_never_cleanup_candidates() {
    let f = Fixture::new();
    fs::hard_link(
        f.config.dev_root.join("build-output/a.bin"),
        f.config.dev_root.join("outside-hardlink"),
    )
    .unwrap();
    let report = scan::audit(
        &f.config,
        &["build-output".into(), "outside-hardlink".into()],
        false,
        100,
    )
    .unwrap();
    assert_eq!(report.hardlinked_paths, 2);
    let bytes = report
        .entries
        .iter()
        .find(|e| e.path == std::path::Path::new("build-output/a.bin"))
        .unwrap()
        .snapshot
        .allocated_bytes
        .unwrap();
    assert_eq!(report.unique_file_allocated_bytes, bytes);
    assert!(
        plan::create(
            &f.config,
            vec!["build-output".into()],
            Action::Delete,
            "me".into(),
            "fixture".into(),
            100
        )
        .is_err()
    );
}

#[test]
fn state_git_and_unregistered_source_cannot_be_planned() {
    let f = Fixture::new();
    for path in ["keep.txt", ".storageguard", "build-output/../keep.txt"] {
        assert!(
            plan::create(
                &f.config,
                vec![path.into()],
                Action::Delete,
                "me".into(),
                "fixture".into(),
                100
            )
            .is_err()
        );
    }
    fs::create_dir(f.config.dev_root.join("build-output/.git")).unwrap();
    fs::write(
        f.config.dev_root.join("build-output/.git/index"),
        b"git state",
    )
    .unwrap();
    assert!(
        plan::create(
            &f.config,
            vec!["build-output".into()],
            Action::Delete,
            "me".into(),
            "fixture".into(),
            100
        )
        .is_err()
    );
}

#[test]
fn restore_never_overwrites_new_original_work() {
    let f = Fixture::new();
    let p = f.make(Action::Quarantine);
    f.apply(&p).unwrap();
    fs::write(f.config.dev_root.join("build-output/a.bin"), b"new build").unwrap();
    let receipt = f
        .config
        .state_dir()
        .join("receipts")
        .join(format!("{}.json", p.id));
    assert!(plan::restore(&f.config, &receipt).is_err());
    assert_eq!(
        fs::read(f.config.dev_root.join("build-output/a.bin")).unwrap(),
        b"new build"
    );
}

#[test]
fn nested_backup_and_development_roots_are_refused() {
    let f = Fixture::new();
    assert!(
        Config::new(
            "bad".into(),
            &f.config.dev_root,
            Some(&f.config.dev_root.join("backup"))
        )
        .is_err()
    );
}

#[cfg(unix)]
#[test]
fn symlink_and_replaced_parent_cannot_escape_selected_tree() {
    use std::os::unix::fs::symlink;
    let f = Fixture::new();
    let p = f.make(Action::Delete);
    fs::rename(
        f.config.dev_root.join("build-output"),
        f.config.dev_root.join("original-build"),
    )
    .unwrap();
    symlink(f._temp.path(), f.config.dev_root.join("build-output")).unwrap();
    assert!(f.apply(&p).is_err());
    assert!(f.config.dev_root.join("original-build/a.bin").exists());
    assert!(scan::audit(&f.config, &["build-output".into()], true, 100).is_ok_and(|r| !r.complete));
}

#[test]
fn json_policy_typo_is_an_error_instead_of_silent_ignored_protection() {
    let f = Fixture::new();
    let mut value = serde_json::to_value(&f.config).unwrap();
    value["exclusons"] = serde_json::json!(["secret"]);
    fs::write(&f.policy, serde_json::to_vec(&value).unwrap()).unwrap();
    assert!(Config::load(&f.policy).is_err());
}

#[test]
fn malformed_lease_state_blocks_cleanup_instead_of_silently_dropping_protection() {
    let f = Fixture::new();
    let p = f.make(Action::Delete);
    let path = f.config.state_dir().join("leases.json");
    for value in [
        serde_json::json!([{"id":"worker", "owner":"builder", "paths":[], "created_unix":0}]),
        serde_json::json!([{"id":"worker", "owner":"builder", "paths":["../outside"], "created_unix":0}]),
        serde_json::json!([
            {"id":"worker", "owner":"builder", "paths":["keep.txt"], "created_unix":0},
            {"id":"worker", "owner":"other", "paths":["another"], "created_unix":0}
        ]),
    ] {
        fs::write(&path, serde_json::to_vec(&value).unwrap()).unwrap();
        assert!(plan::leases(&f.config).is_err());
        assert!(f.apply(&p).is_err());
        assert_eq!(
            fs::read(f.config.dev_root.join("build-output/a.bin")).unwrap(),
            b"disposable fixture bytes"
        );
    }
}

#[test]
fn hardlinked_lease_state_blocks_cleanup() {
    let f = Fixture::new();
    let p = f.make(Action::Delete);
    let path = f.config.state_dir().join("leases.json");
    fs::write(&path, b"[]").unwrap();
    fs::hard_link(&path, f.config.dev_root.join("lease-alias")).unwrap();
    assert!(f.apply(&p).is_err());
    assert!(f.config.dev_root.join("build-output/a.bin").exists());
}

#[cfg(unix)]
#[test]
fn dangling_lease_file_is_not_treated_as_no_active_leases() {
    use std::os::unix::fs::symlink;
    let f = Fixture::new();
    let p = f.make(Action::Delete);
    symlink("missing-leases", f.config.state_dir().join("leases.json")).unwrap();
    assert!(plan::leases(&f.config).is_err());
    assert!(f.apply(&p).is_err());
    assert!(!f.config.state_dir().join("missing-leases").exists());
    assert!(f.config.dev_root.join("build-output/a.bin").exists());
}

#[test]
fn forged_extended_expiration_is_rejected_even_when_its_digest_is_recomputed() {
    let f = Fixture::new();
    let mut p = f.make(Action::Delete);
    p.payload.expires_unix = p.payload.created_unix + 3601;
    p.id = storageguard::hash_json(&p.payload).unwrap();
    assert!(f.apply(&p).is_err());
    assert!(f.config.dev_root.join("build-output/a.bin").exists());
}
