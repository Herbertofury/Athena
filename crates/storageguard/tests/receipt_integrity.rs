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
        Action::Quarantine,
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
