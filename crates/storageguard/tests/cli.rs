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
fn restoring_deleted_files_reports_unavailable_content_and_exit_five() {
    use storageguard::config::Config;
    let temp = tempfile::tempdir().unwrap();
    let dev = temp.path().join("dev");
    fs::create_dir(&dev).unwrap();
    fs::create_dir(dev.join("output")).unwrap();
    let discarded = dev.join("output/disposable.bin");
    fs::write(&discarded, b"synthetic task-owned disposable fixture").unwrap();
    let sentinel = dev.join("keep.bin");
    fs::write(&sentinel, b"retained source").unwrap();
    let policy = dev.join(".storageguard.json");
    let mut config = Config::new("fixture".into(), &dev, None).unwrap();
    config.disposable_roots.push(config.dev_root.join("output"));
    config.save_new(&policy).unwrap();
    let plan_path = dev.join("review.json");
    let plan = ok(invoke(
        &policy,
        &[
            "plan",
            "--path",
            "output",
            "--action",
            "delete",
            "--owner",
            "fixture-agent",
            "--reason",
            "synthetic task-owned deletion regression",
            "--output",
            plan_path.to_str().unwrap(),
        ],
    ));
    let id = plan["id"].as_str().unwrap();
    let deleted = ok(invoke(
        &policy,
        &[
            "apply",
            "--plan",
            plan_path.to_str().unwrap(),
            "--approve",
            id,
            "--approval-reference",
            "synthetic disposable test fixture authorization",
        ],
    ));
    assert_eq!(deleted["status"], "deleted");
    assert!(!discarded.exists());
    let receipt = dev
        .join(".storageguard/receipts")
        .join(format!("{id}.json"));
    for _ in 0..2 {
        let output = invoke(
            &policy,
            &["restore", "--receipt", receipt.to_str().unwrap()],
        );
        assert_eq!(output.status.code(), Some(5));
        let result: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(
            result["status"],
            "partially_restored_deleted_files_unavailable"
        );
        assert_eq!(result["entries"].as_array().unwrap().len(), 1);
        assert_eq!(result["entries"][0]["state"], "deleted");
        assert_eq!(
            serde_json::from_slice::<Value>(&fs::read(&receipt).unwrap()).unwrap(),
            result
        );
        assert!(!discarded.exists());
        assert_eq!(fs::read(&sentinel).unwrap(), b"retained source");
    }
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

#[test]
fn invalid_command_arguments_are_machine_readable_and_help_stays_available() {
    let temp = tempfile::tempdir().unwrap();
    let policy = temp.path().join("absent.json");
    for args in [
        vec!["unknown-command"],
        vec!["tools", "run", "git", "probe", "--stdout-file", "log.json"],
        vec!["audit", "--max-entries", "invalid"],
    ] {
        let output = invoke(&policy, &args);
        assert_eq!(output.status.code(), Some(2));
        assert!(output.stdout.is_empty());
        let error: Value = serde_json::from_slice(&output.stderr).unwrap();
        assert_eq!(error["ok"], false);
        assert!(error["kind"].is_string());
    }
    let help = invoke(&policy, &["--help"]);
    assert!(help.status.success());
    assert!(
        String::from_utf8(help.stdout)
            .unwrap()
            .contains("verify-restore")
    );
}

#[test]
fn configured_tool_failure_makes_doctor_fail_without_hiding_other_results() {
    use storageguard::config::{Config, ToolBinding};
    let temp = tempfile::tempdir().unwrap();
    let dev = temp.path().join("dev");
    fs::create_dir(&dev).unwrap();
    let policy = dev.join("policy.json");
    let mut config = Config::new("fixture".into(), &dev, None).unwrap();
    config.tools.insert(
        "git".into(),
        ToolBinding {
            executable: dev.join("missing-native-tool"),
            sha256: "0".repeat(64),
            invoked_as: None,
        },
    );
    config.save_new(&policy).unwrap();
    let output = invoke(&policy, &["tools", "doctor"]);
    assert_eq!(output.status.code(), Some(6));
    let values: Value = serde_json::from_slice(&output.stdout).unwrap();
    let rows = values.as_array().unwrap();
    assert_eq!(rows.len(), storageguard::tools::catalog().len());
    assert!(
        rows.iter()
            .any(|row| row["id"] == "git" && row["error"].is_string())
    );
    assert!(
        rows.iter()
            .any(|row| row["id"] == "rustic" && row["configured"] == false)
    );
}

#[test]
fn reports_cannot_write_protected_or_active_task_paths() {
    use storageguard::config::Config;
    let temp = tempfile::tempdir().unwrap();
    let dev = temp.path().join("dev");
    fs::create_dir(&dev).unwrap();
    for name in ["protected", "leased", ".git"] {
        fs::create_dir(dev.join(name)).unwrap();
    }
    let policy = dev.join("policy.json");
    let mut config = Config::new("fixture".into(), &dev, None).unwrap();
    config.exclusions.push(config.dev_root.join("protected"));
    config
        .exclusions
        .push(config.dev_root.join("future-protected/child"));
    config.save_new(&policy).unwrap();
    storageguard::plan::acquire(
        &config,
        "active".into(),
        "other-worker".into(),
        vec!["leased".into()],
    )
    .unwrap();
    for directory in ["protected", "leased", ".git"] {
        let destination = dev.join(directory).join("report.json");
        let output = invoke(
            &policy,
            &["audit", "--output", destination.to_str().unwrap()],
        );
        assert_eq!(output.status.code(), Some(2), "{directory}");
        assert!(!destination.exists(), "{directory}");
    }
    let ancestor = dev.join("future-protected");
    let output = invoke(&policy, &["audit", "--output", ancestor.to_str().unwrap()]);
    assert_eq!(output.status.code(), Some(2));
    assert!(!ancestor.exists());
}

#[cfg(unix)]
#[test]
fn closed_output_pipe_is_an_error_without_a_panic() {
    use std::process::Stdio;
    let (reader, writer) = std::os::unix::net::UnixStream::pair().unwrap();
    drop(reader);
    let output = Command::new(env!("CARGO_BIN_EXE_storageguard"))
        .args(["tools", "list"])
        .stdout(Stdio::from(std::os::fd::OwnedFd::from(writer)))
        .stderr(Stdio::piped())
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(!String::from_utf8_lossy(&output.stderr).contains("panicked"));
    let value: Value = serde_json::from_slice(&output.stderr).unwrap();
    assert_eq!(value["ok"], false);
}
