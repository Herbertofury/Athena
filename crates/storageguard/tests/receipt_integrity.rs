use std::{fs, path::PathBuf};
use storageguard::{
    config::{Config, set_path_list},
    plan::{self, Action},
};
use tempfile::TempDir;

struct ReceiptFixture {
    _temp: TempDir,
    config: Config,
    receipt: PathBuf,
    original: Vec<u8>,
}

fn fixture() -> ReceiptFixture {
    fixture_for(Action::Quarantine)
}

fn fixture_for(action: Action) -> ReceiptFixture {
    let temp = TempDir::new().unwrap();
    let dev = temp.path().join("development");
    fs::create_dir(&dev).unwrap();
    fs::create_dir(dev.join("output")).unwrap();
    fs::write(dev.join("output/item"), b"recoverable bytes").unwrap();
    fs::write(dev.join("unselected"), b"unselected user work").unwrap();
    let mut config = Config::new("receipt-test".into(), &dev, None).unwrap();
    set_path_list(&mut config, "disposable", true, &dev.join("output")).unwrap();
    let policy = dev.join(".storageguard.json");
    config.save_new(&policy).unwrap();
    let plan = plan::create(
        &config,
        vec!["output".into()],
        action,
        "test-worker".into(),
        "synthetic receipt fixture".into(),
        100,
    )
    .unwrap();
    plan::apply(
        &config,
        &policy,
        &plan,
        &plan.id,
        "synthetic fixture authorization",
    )
    .unwrap();
    let receipt = config
        .state_dir()
        .join("receipts")
        .join(format!("{}.json", plan.id));
    let original = fs::read(&receipt).unwrap();
    ReceiptFixture {
        _temp: temp,
        config,
        receipt,
        original,
    }
}

#[test]
fn receipt_cannot_name_an_unrelated_staged_path() {
    let f = fixture();
    let mut receipt: serde_json::Value = serde_json::from_slice(&f.original).unwrap();
    receipt["entries"][0]["staged"] = "unselected".into();
    fs::write(&f.receipt, serde_json::to_vec(&receipt).unwrap()).unwrap();
    assert!(plan::restore(&f.config, &f.receipt).is_err());
    assert_eq!(
        fs::read(f.config.dev_root.join("unselected")).unwrap(),
        b"unselected user work"
    );
    assert!(!f.config.dev_root.join("output/item").exists());
}

#[test]
fn receipt_cannot_escape_through_plan_or_source_paths() {
    let f = fixture();
    for (key, value) in [
        ("plan_id", "../escaped"),
        ("source", "../escaped"),
        ("source", "output/.git/config"),
    ] {
        let mut receipt: serde_json::Value = serde_json::from_slice(&f.original).unwrap();
        if key == "plan_id" {
            receipt[key] = value.into();
        } else {
            receipt["entries"][0][key] = value.into();
        }
        fs::write(&f.receipt, serde_json::to_vec(&receipt).unwrap()).unwrap();
        assert!(plan::restore(&f.config, &f.receipt).is_err());
        assert_eq!(
            fs::read(f.config.dev_root.join("unselected")).unwrap(),
            b"unselected user work"
        );
        assert!(!f.config.dev_root.join("output/item").exists());
    }
    // Returning to the authentic receipt recovers the bytes after every refusal.
    fs::write(&f.receipt, &f.original).unwrap();
    let result = plan::restore(&f.config, &f.receipt).unwrap();
    assert_eq!(result.status, "restored");
    assert_eq!(
        fs::read(f.config.dev_root.join("output/item")).unwrap(),
        b"recoverable bytes"
    );
}

#[test]
fn interrupted_restore_resumes_after_rename_before_receipt_persistence() {
    let f = fixture();
    let first = plan::restore(&f.config, &f.receipt).unwrap();
    assert_eq!(first.status, "restored");
    // Emulate a crash after the real rename succeeded but before its receipt
    // update became visible. The authentic prior receipt still says staged.
    fs::write(&f.receipt, &f.original).unwrap();
    let resumed = plan::restore(&f.config, &f.receipt).unwrap();
    assert_eq!(resumed.status, "restored");
    assert!(
        resumed
            .entries
            .iter()
            .all(|entry| entry.state == "restored")
    );
    assert_eq!(
        fs::read(f.config.dev_root.join("output/item")).unwrap(),
        b"recoverable bytes"
    );
    assert_eq!(
        fs::read(f.config.dev_root.join("unselected")).unwrap(),
        b"unselected user work"
    );
}

#[test]
fn missing_staged_file_with_changed_original_is_not_accepted_as_restored() {
    let f = fixture();
    plan::restore(&f.config, &f.receipt).unwrap();
    fs::write(&f.receipt, &f.original).unwrap();
    fs::write(
        f.config.dev_root.join("output/item"),
        b"different user work",
    )
    .unwrap();
    assert!(plan::restore(&f.config, &f.receipt).is_err());
    assert_eq!(
        fs::read(f.config.dev_root.join("output/item")).unwrap(),
        b"different user work"
    );
    assert_eq!(fs::read(&f.receipt).unwrap(), f.original);
}

#[test]
fn corrupt_receipt_states_and_snapshots_fail_before_moving_any_file() {
    let f = fixture();
    let original: serde_json::Value = serde_json::from_slice(&f.original).unwrap();
    let mut cases = Vec::new();
    let mut changed = original.clone();
    changed["entries"][0]["state"] = "restored".into();
    changed["status"] = "restored".into();
    cases.push(changed);
    let mut changed = original.clone();
    changed["entries"][0]["state"] = "unknown".into();
    cases.push(changed);
    let mut changed = original.clone();
    changed["entries"][0]["state"] = "deleted".into();
    cases.push(changed);
    let mut changed = original.clone();
    changed["entries"][0]["staged_snapshot"]["sha256"] = "0".repeat(64).into();
    cases.push(changed);
    let mut changed = original.clone();
    changed["entries"][0]["extra_ignored_field"] = true.into();
    cases.push(changed);
    let mut changed = original.clone();
    changed["removed_file_allocation_bytes"] = 1.into();
    cases.push(changed);
    let mut changed = original.clone();
    let duplicate = changed["entries"][0].clone();
    changed["entries"].as_array_mut().unwrap().push(duplicate);
    cases.push(changed);
    for value in cases {
        let bytes = serde_json::to_vec(&value).unwrap();
        fs::write(&f.receipt, &bytes).unwrap();
        assert!(
            plan::restore(&f.config, &f.receipt).is_err(),
            "corrupt receipt accepted: {value}"
        );
        assert!(!f.config.dev_root.join("output/item").exists());
        assert_eq!(fs::read(&f.receipt).unwrap(), bytes);
    }
    fs::write(&f.receipt, &f.original).unwrap();
    assert_eq!(
        plan::restore(&f.config, &f.receipt).unwrap().status,
        "restored"
    );
}

#[test]
fn previously_restored_receipt_cannot_reconfirm_missing_or_changed_data() {
    let f = fixture();
    plan::restore(&f.config, &f.receipt).unwrap();
    let receipt = fs::read(&f.receipt).unwrap();
    fs::write(f.config.dev_root.join("output/item"), b"new unique work").unwrap();
    assert!(plan::restore(&f.config, &f.receipt).is_err());
    assert_eq!(
        fs::read(f.config.dev_root.join("output/item")).unwrap(),
        b"new unique work"
    );
    assert_eq!(fs::read(&f.receipt).unwrap(), receipt);
    fs::remove_file(f.config.dev_root.join("output/item")).unwrap();
    assert!(plan::restore(&f.config, &f.receipt).is_err());
    assert_eq!(fs::read(&f.receipt).unwrap(), receipt);
}

#[test]
fn hardlinked_receipt_is_rejected_before_restore_mutates_source() {
    let f = fixture();
    fs::hard_link(&f.receipt, f.config.dev_root.join("receipt-alias")).unwrap();
    assert!(plan::restore(&f.config, &f.receipt).is_err());
    assert!(!f.config.dev_root.join("output/item").exists());
    assert_eq!(fs::read(&f.receipt).unwrap(), f.original);
}

#[test]
fn stale_current_policy_blocks_checked_restore() {
    let f = fixture();
    let policy = f.config.dev_root.join(".storageguard.json");
    let mut changed = f.config.clone();
    set_path_list(
        &mut changed,
        "exclusion",
        true,
        &f.config.dev_root.join("output"),
    )
    .unwrap();
    changed.replace(&policy).unwrap();
    assert!(plan::restore_checked(&f.config, &policy, &f.receipt).is_err());
    assert!(!f.config.dev_root.join("output/item").exists());
    assert_eq!(fs::read(&f.receipt).unwrap(), f.original);
}

#[test]
fn legacy_interrupted_restore_receipt_remains_recoverable() {
    let f = fixture();
    plan::restore(&f.config, &f.receipt).unwrap();
    let mut receipt: serde_json::Value =
        serde_json::from_slice(&fs::read(&f.receipt).unwrap()).unwrap();
    // Version 0.1 persisted per-entry restoration while leaving the prior
    // overall "quarantined" status until its final write. Accept that genuine
    // interrupted shape, but reconfirm every already-restored file's bytes.
    receipt["status"] = "quarantined".into();
    fs::write(&f.receipt, serde_json::to_vec(&receipt).unwrap()).unwrap();
    let resumed = plan::restore(&f.config, &f.receipt).unwrap();
    assert_eq!(resumed.status, "restored");
    assert_eq!(
        fs::read(f.config.dev_root.join("output/item")).unwrap(),
        b"recoverable bytes"
    );
}

#[test]
fn legacy_deleted_allocation_remains_readable_but_unrelated_totals_are_rejected() {
    let f = fixture_for(Action::Delete);
    let mut receipt: serde_json::Value = serde_json::from_slice(&f.original).unwrap();
    let staged = receipt["entries"][0]["staged_snapshot"]["allocated_bytes"]
        .as_u64()
        .unwrap_or(0);
    let approved = staged.checked_add(4096).unwrap();
    // Model the real 0.1 serialization contract when approved/source and
    // post-rename allocation differ. Identity, complete bytes and modification
    // time remain equal; allocation can change independently of those fields.
    receipt["entries"][0]["expected"]["allocated_bytes"] = approved.into();
    receipt["removed_file_allocation_bytes"] = approved.into();
    fs::write(&f.receipt, serde_json::to_vec(&receipt).unwrap()).unwrap();
    let legacy = plan::restore(&f.config, &f.receipt).unwrap();
    assert_eq!(
        legacy.status,
        "partially_restored_deleted_files_unavailable"
    );
    assert_eq!(legacy.removed_file_allocation_bytes, approved);
    assert_eq!(legacy.actual_reclaimed_bytes, None);
    let mut corrupt = serde_json::to_value(&legacy).unwrap();
    corrupt["removed_file_allocation_bytes"] = approved.checked_add(1).unwrap().into();
    let bytes = serde_json::to_vec(&corrupt).unwrap();
    fs::write(&f.receipt, &bytes).unwrap();
    assert!(plan::restore(&f.config, &f.receipt).is_err());
    assert_eq!(fs::read(&f.receipt).unwrap(), bytes);
    assert_eq!(
        fs::read(f.config.dev_root.join("unselected")).unwrap(),
        b"unselected user work"
    );
}
