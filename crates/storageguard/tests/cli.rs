use serde_json::Value;
use std::{
    fs,
    path::Path,
    process::{Command, Output},
};

fn invoke(policy: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_storageguard"))
        .arg("--config")
        .arg(policy)
        .args(args)
        .output()
        .unwrap()
}
fn ok(output: Output) -> Value {
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).unwrap()
}

#[test]
fn actual_cli_edit_audit_quarantine_and_restore_workflow() {
    let temp = tempfile::tempdir().unwrap();
    let dev = temp.path().join("dev with spaces");
    fs::create_dir(&dev).unwrap();
    let policy = dev.join(".storageguard.json");
    let backup = temp.path().join("backup with spaces");
    ok(invoke(
        &policy,
        &[
            "init",
            "--project",
            "synthetic",
            "--dev-root",
            dev.to_str().unwrap(),
            "--backup-root",
            backup.to_str().unwrap(),
        ],
    ));
    fs::create_dir(dev.join("output")).unwrap();
    fs::write(dev.join("output/asset.bin"), [0, 1, 255, 16]).unwrap();
    ok(invoke(
        &policy,
        &["config", "path", "disposable", "add", "output"],
    ));
    ok(invoke(
        &policy,
        &[
            "config",
            "path",
            "exclusion",
            "add",
            "protected future installation",
        ],
    ));
    let audit = ok(invoke(&policy, &["audit", "--path", "output", "--hash"]));
    assert_eq!(audit["complete"], true);
    let plan_path = dev.join("review.json");
    let plan = ok(invoke(
        &policy,
        &[
            "plan",
            "--path",
            "output",
            "--owner",
            "fixture-agent",
            "--reason",
            "synthetic test fixture",
            "--output",
            plan_path.to_str().unwrap(),
        ],
    ));
    let id = plan["id"].as_str().unwrap();
    let result = ok(invoke(
        &policy,
        &[
            "apply",
            "--plan",
            plan_path.to_str().unwrap(),
            "--approve",
            id,
            "--approval-reference",
            "synthetic test authorization",
        ],
    ));
    assert_eq!(result["status"], "quarantined");
    assert!(!dev.join("output/asset.bin").exists());
    let receipt = dev
        .join(".storageguard/receipts")
        .join(format!("{id}.json"));
    ok(invoke(
        &policy,
        &["restore", "--receipt", receipt.to_str().unwrap()],
    ));
    assert_eq!(
        fs::read(dev.join("output/asset.bin")).unwrap(),
        [0, 1, 255, 16]
    );
}

#[test]
fn catalog_does_not_need_policy_and_has_rustic_default() {
    let output = Command::new(env!("CARGO_BIN_EXE_storageguard"))
        .args(["tools", "list"])
        .output()
        .unwrap();
    let value = ok(output);
    let tools = value.as_array().unwrap();
    assert!(
        tools
            .iter()
            .any(|t| t["id"] == "rustic" && t["tier"] == "default-backup-backend")
    );
    assert!(
        tools
            .iter()
            .all(|t| t["documentation"].as_str().unwrap().starts_with("https://"))
    );
}

#[test]
fn native_restore_comparison_detects_extra_and_changed_files() {
    let temp = tempfile::tempdir().unwrap();
    let dev = temp.path().join("dev");
    fs::create_dir(&dev).unwrap();
    let policy = dev.join(".storageguard.json");
    ok(invoke(
        &policy,
        &[
            "init",
            "--project",
            "fixture",
            "--dev-root",
            dev.to_str().unwrap(),
        ],
    ));
    for dir in ["source", "restored"] {
        fs::create_dir(dev.join(dir)).unwrap();
        fs::write(dev.join(dir).join("file"), b"original").unwrap();
    }
    let result = ok(invoke(
        &policy,
        &[
            "verify-restore",
            "--source",
            "source",
            "--restored",
            "restored",
        ],
    ));
    assert_eq!(result["content_equal"], true);
    assert_eq!(result["metadata_fidelity_verified"], false);
    fs::write(dev.join("restored/extra"), b"unexpected").unwrap();
    let out = invoke(
        &policy,
        &[
            "verify-restore",
            "--source",
            "source",
            "--restored",
            "restored",
        ],
    );
    assert_eq!(out.status.code(), Some(4));
    fs::remove_file(dev.join("restored/extra")).unwrap();
    fs::write(dev.join("restored/file"), b"modified").unwrap();
    assert_eq!(
        invoke(
            &policy,
            &[
                "verify-restore",
                "--source",
                "source",
                "--restored",
                "restored"
            ]
        )
        .status
        .code(),
        Some(4)
    );
}

#[test]
fn gate_failure_is_an_automation_visible_nonzero_exit() {
    let temp = tempfile::tempdir().unwrap();
    let dev = temp.path().join("dev");
    fs::create_dir(&dev).unwrap();
    let policy = dev.join(".storageguard.json");
    ok(invoke(
        &policy,
        &[
            "init",
            "--project",
            "fixture",
            "--dev-root",
            dev.to_str().unwrap(),
        ],
    ));
    fs::write(dev.join("file"), vec![42; 8192]).unwrap();
    ok(invoke(&policy, &["config", "budget", "--bytes", "1"]));
    let out = invoke(&policy, &["gate"]);
    assert_eq!(out.status.code(), Some(4));
    let result: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(result["passed"], false);
}
