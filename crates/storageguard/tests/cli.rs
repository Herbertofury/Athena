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
    let recorded = fs::read(&receipt).unwrap();
    {
        // Inspection is genuinely read-only and available while another task
        // holds the cooperative project lock.
        let config = storageguard::config::Config::load(&policy).unwrap();
        let _lock = config.lock().unwrap();
        assert_eq!(
            ok(invoke(&policy, &["receipt", receipt.to_str().unwrap()])),
            result
        );
        assert_eq!(fs::read(&receipt).unwrap(), recorded);
    }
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
fn receipt_inspection_rejects_missing_or_foreign_state_without_creating_files() {
    let temp = tempfile::tempdir().unwrap();
    let dev = temp.path().join("dev");
    fs::create_dir(&dev).unwrap();
    let policy = dev.join("policy.json");
    let config = storageguard::config::Config::new("fixture".into(), &dev, None).unwrap();
    config.save_new(&policy).unwrap();
    let before = fs::read(&policy).unwrap();
    let foreign = temp.path().join("foreign.json");
    fs::write(&foreign, b"{}").unwrap();
    for receipt in [dev.join("missing.json"), foreign.clone()] {
        let output = invoke(&policy, &["receipt", receipt.to_str().unwrap()]);
        assert_eq!(output.status.code(), Some(2));
        assert!(output.stdout.is_empty());
        let error: Value = serde_json::from_slice(&output.stderr).unwrap();
        assert_eq!(error["ok"], false);
        assert!(!dev.join(".storageguard").exists());
        assert_eq!(fs::read(&policy).unwrap(), before);
    }
    assert_eq!(fs::read(foreign).unwrap(), b"{}");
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
fn root_audit_selector_preserves_full_output_and_does_not_expand_cleanup() {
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
    fs::create_dir(dev.join("output")).unwrap();
    fs::write(dev.join("output/retained.bin"), b"keep every byte").unwrap();
    fs::write(dev.join("outside-selection.txt"), b"also inspect").unwrap();
    let original_policy = fs::read(&policy).unwrap();
    let full = invoke(&policy, &["audit", "--hash"]);
    assert!(full.status.success());
    for args in [
        vec!["audit", "--path", ".", "--hash"],
        vec!["audit", "--path", "./", "--hash"],
        vec!["audit", "--path", "output", "--path", ".", "--hash"],
    ] {
        let result = invoke(&policy, &args);
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        assert_eq!(result.stdout, full.stdout);
    }
    let invalid = invoke(&policy, &["audit", "--path", ".", "--path", "../escape"]);
    assert_eq!(invalid.status.code(), Some(2));
    assert!(invalid.stdout.is_empty());
    let plan = invoke(
        &policy,
        &[
            "plan",
            "--path",
            ".",
            "--owner",
            "test",
            "--reason",
            "must reject root cleanup",
            "--output",
            "review.json",
        ],
    );
    assert_eq!(plan.status.code(), Some(2));
    assert!(!dev.join("review.json").exists());
    assert_eq!(
        fs::read(dev.join("output/retained.bin")).unwrap(),
        b"keep every byte"
    );
    assert_eq!(fs::read(&policy).unwrap(), original_policy);
}

#[test]
fn first_use_error_and_backup_help_explain_the_actual_next_step() {
    let temp = tempfile::tempdir().unwrap();
    let policy = temp.path().join("chosen-policy.json");
    let result = invoke(&policy, &["audit"]);
    assert_eq!(result.status.code(), Some(2));
    let error: Value = serde_json::from_slice(&result.stderr).unwrap();
    let message = error["error"].as_str().unwrap();
    assert!(message.contains("--config PATH"));
    assert!(message.contains("init --project NAME --dev-root PATH"));
    assert!(!policy.exists());
    let help = invoke(&policy, &["backup", "--help"]);
    assert!(help.status.success());
    let help = String::from_utf8(help.stdout).unwrap();
    for action in [
        "init",
        "create",
        "snapshots",
        "check",
        "configure",
        "restore",
        "retention-preview",
    ] {
        assert!(help.contains(action), "missing action {action}");
    }
    let help_words = help.split_whitespace().collect::<Vec<_>>().join(" ");
    for meaning in [
        "Without --execute",
        "no backend is launched",
        "initialize the configured recovery repository",
        "create an incremental backup",
        "list stored snapshots and their full IDs",
        "read all repository data",
        "existing blobs are not recompressed",
        "no snapshots are deleted",
        "64-character hexadecimal snapshot ID",
        "Pair with --destination",
        "fresh nonexistent directory strictly inside the development root",
        "Existing data is never overwritten",
        "choose another new destination",
        "BACKUP-RESEARCH.md",
    ] {
        assert!(
            help_words.contains(meaning),
            "missing help meaning {meaning}"
        );
    }
    for (arguments, default) in [
        (vec!["backup", "--help"], "3600"),
        (vec!["tools", "doctor", "--help"], "15"),
        (vec!["tools", "run", "--help"], "60"),
    ] {
        let result = invoke(&policy, &arguments);
        assert!(result.status.success());
        let text = String::from_utf8(result.stdout).unwrap();
        let words = text.split_whitespace().collect::<Vec<_>>().join(" ");
        for meaning in [
            "1 through 86400",
            "stops the owned process group/job",
            "timed_out: true",
            "success: false",
            "exits 6",
            "Inspect that result before retrying",
            "not undone",
        ] {
            assert!(words.contains(meaning), "missing timeout help {meaning}");
        }
        assert!(words.contains(&format!("[default: {default}]")));
    }
    let budget_help = invoke(&policy, &["config", "budget", "--help"]);
    assert!(budget_help.status.success());
    let budget_text = String::from_utf8(budget_help.stdout).unwrap();
    let budget_words = budget_text.split_whitespace().collect::<Vec<_>>().join(" ");
    for meaning in [
        "allocation in bytes",
        "omit to clear the budget",
        "gate fail with exit 4",
        "never starts cleanup or deletes files",
    ] {
        assert!(
            budget_words.contains(meaning),
            "missing budget help {meaning}"
        );
    }
    let audit_help = invoke(&policy, &["audit", "--help"]);
    assert!(audit_help.status.success());
    let audit_text = String::from_utf8(audit_help.stdout).unwrap();
    let audit_words = audit_text.split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(audit_words.contains("relative to the development root"));
    assert!(audit_words.contains("'.' or no selector scans the whole root"));
    let receipt_help = invoke(&policy, &["receipt", "--help"]);
    assert!(receipt_help.status.success());
    let receipt_text = String::from_utf8(receipt_help.stdout).unwrap();
    let receipt_words = receipt_text
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    for meaning in [
        "durable deletion progress",
        "without acquiring a project lock or changing files",
        "not a fresh content audit",
        "exits zero even when its status is partial or in progress",
    ] {
        assert!(
            receipt_words.contains(meaning),
            "missing receipt help {meaning}"
        );
    }
    assert!(!policy.exists(), "asking for help must not create a policy");
    // Following the suggested explicit initialization succeeds without a GUI
    // or a guessed development location.
    let dev = temp.path().join("chosen-dev");
    fs::create_dir(&dev).unwrap();
    ok(invoke(
        &policy,
        &[
            "init",
            "--project",
            "first-use",
            "--dev-root",
            dev.to_str().unwrap(),
        ],
    ));
    assert_eq!(
        ok(invoke(&policy, &["config", "show"]))["project"],
        "first-use"
    );
}

#[test]
fn invalid_backend_arguments_fail_before_loading_policy_or_launching_tools() {
    let temp = tempfile::tempdir().unwrap();
    let policy = temp.path().join("absent.json");
    for args in [
        vec!["backup", "unknown-action"],
        vec!["backup", "restore"],
        vec!["backup", "create", "--snapshot", "incomplete"],
        vec!["backup", "check", "--timeout-secs", "0"],
        vec!["tools", "doctor", "--timeout-secs", "86401"],
        vec!["tools", "run", "git", "probe", "--timeout-secs", "0"],
        vec!["tools", "run", "git", "unknown-operation", "--execute"],
        vec!["config", "roots"],
        vec![
            "config",
            "roots",
            "--clear-backup",
            "--backup-root",
            "other",
        ],
    ] {
        let result = invoke(&policy, &args);
        assert_eq!(result.status.code(), Some(2), "{args:?}");
        assert!(result.stdout.is_empty());
        let error: Value = serde_json::from_slice(&result.stderr).unwrap();
        assert!(
            error["kind"].is_string(),
            "argument error must precede policy loading: {error}"
        );
        assert!(!policy.exists());
    }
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
        vec!["tools", "run", "git", "unsupported-operation"],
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

fn preview_fixture() -> (
    tempfile::TempDir,
    storageguard::config::Config,
    std::path::PathBuf,
) {
    use storageguard::config::{BackupConfig, Config, ToolBinding};
    let temporary = tempfile::tempdir().unwrap();
    let dev = temporary.path().join("dev");
    fs::create_dir(&dev).unwrap();
    let password = temporary.path().join("fixture-password");
    fs::write(&password, b"synthetic-preview-password").unwrap();
    let mut config = Config::new(
        "preview-fixture".into(),
        &dev,
        Some(&temporary.path().join("backup")),
    )
    .unwrap();
    // Direct field construction must use the same canonical Windows spelling
    // as policy setters; TempDir paths need not have the normalized prefix.
    let password = config.resolve(&password).unwrap();
    let executable = fs::canonicalize(env!("CARGO_BIN_EXE_storageguard")).unwrap();
    let binding = ToolBinding {
        sha256: storageguard::hash_file(&executable).unwrap(),
        executable,
        invoked_as: None,
    };
    config.tools.insert("rustic".into(), binding.clone());
    config.tools.insert("git".into(), binding);
    config.backup = Some(BackupConfig {
        engine: "rustic".into(),
        password_file: password,
        compression: "auto".into(),
    });
    let policy = config.dev_root.join("selected[policy].json");
    config.save_new(&policy).unwrap();
    (temporary, config, policy)
}

#[test]
fn backup_preview_includes_exact_capture_exclusions_without_creating_outputs() {
    let (_temporary, config, policy) = preview_fixture();
    let original_policy = fs::read(&policy).unwrap();
    assert!(!config.state_dir().exists());
    let ordinary = ok(invoke(&policy, &["backup", "create"]));
    let old_shape =
        storageguard::backup::build_command_with_policy(&config, "create", None, None, &policy)
            .unwrap();
    assert_eq!(ordinary, serde_json::to_value(old_shape).unwrap());

    let preview = ok(invoke(
        &policy,
        &[
            "backup",
            "create",
            "--stdout-file",
            "capture[out].json",
            "--stderr-file",
            "capture[err].log",
        ],
    ));
    let stdout = config.dev_root.join("capture[out].json");
    let stderr = config.dev_root.join("capture[err].log");
    let planned = storageguard::backup::build_command_with_outputs(
        &config,
        "create",
        None,
        None,
        &policy,
        Some(&stdout),
        Some(&stderr),
    )
    .unwrap();
    assert_eq!(preview["args"], serde_json::to_value(planned.args).unwrap());
    assert_ne!(preview["args"], ordinary["args"]);
    assert_eq!(
        preview["stdout_file"],
        serde_json::to_value(&stdout).unwrap()
    );
    assert_eq!(
        preview["stderr_file"],
        serde_json::to_value(&stderr).unwrap()
    );
    assert!(!stdout.exists() && !stderr.exists());
    assert!(!config.state_dir().exists());
    assert!(!config.backup_root.as_ref().unwrap().exists());
    assert_eq!(fs::read(&policy).unwrap(), original_policy);
}

#[test]
fn tool_preview_keeps_capture_optional_and_execution_creates_only_selected_outputs() {
    let (_temporary, config, policy) = preview_fixture();
    let only_stderr = ok(invoke(
        &policy,
        &[
            "tools",
            "run",
            "git",
            "probe",
            "--stderr-file",
            "probe.stderr",
        ],
    ));
    assert!(only_stderr.get("stdout_file").is_none());
    assert_eq!(
        only_stderr["stderr_file"],
        serde_json::to_value(config.dev_root.join("probe.stderr")).unwrap()
    );
    assert!(!config.dev_root.join("probe.stderr").exists());
    assert!(!config.state_dir().exists());

    let args = [
        "tools",
        "run",
        "git",
        "probe",
        "--stdout-file",
        "probe.stdout",
        "--stderr-file",
        "probe.stderr",
    ];
    let preview = ok(invoke(&policy, &args));
    assert_eq!(preview["args"], serde_json::json!(["--version"]));
    assert!(!config.dev_root.join("probe.stdout").exists());
    let mut execute = args.to_vec();
    execute.push("--execute");
    let result = ok(invoke(&policy, &execute));
    assert_eq!(result["success"], true);
    assert_eq!(result["stdout_file"], preview["stdout_file"]);
    assert_eq!(result["stderr_file"], preview["stderr_file"]);
    assert_eq!(result["stdout_file_complete"], true);
    assert_eq!(result["stderr_file_complete"], true);
    assert_eq!(
        fs::read_to_string(config.dev_root.join("probe.stdout"))
            .unwrap()
            .trim(),
        format!("storageguard {}", env!("CARGO_PKG_VERSION"))
    );
    assert!(
        fs::read(config.dev_root.join("probe.stderr"))
            .unwrap()
            .is_empty()
    );
}

#[test]
fn preview_rejects_capture_and_restore_conflicts_without_mutation() {
    let (_temporary, config, policy) = preview_fixture();
    let snapshot = "a".repeat(64);
    for args in [
        vec![
            "backup",
            "create",
            "--stdout-file",
            "same",
            "--stderr-file",
            "same",
        ],
        vec![
            "tools",
            "run",
            "git",
            "probe",
            "--stdout-file",
            "same",
            "--stderr-file",
            "same",
        ],
        vec![
            "backup",
            "restore",
            "--snapshot",
            &snapshot,
            "--destination",
            "fresh",
            "--stdout-file",
            "fresh",
        ],
    ] {
        let result = invoke(&policy, &args);
        assert_eq!(result.status.code(), Some(2));
        assert!(result.stdout.is_empty());
        let error: Value = serde_json::from_slice(&result.stderr).unwrap();
        assert_eq!(error["ok"], false);
        assert!(!config.dev_root.join("same").exists());
        assert!(!config.dev_root.join("fresh").exists());
        assert!(!config.state_dir().exists());
    }
    storageguard::plan::acquire(
        &config,
        "active".into(),
        "another-worker".into(),
        vec!["fresh".into()],
    )
    .unwrap();
    let lease_bytes = fs::read(config.state_dir().join("leases.json")).unwrap();
    let result = invoke(
        &policy,
        &[
            "backup",
            "restore",
            "--snapshot",
            &snapshot,
            "--destination",
            "fresh",
        ],
    );
    assert_eq!(result.status.code(), Some(2));
    let error: Value = serde_json::from_slice(&result.stderr).unwrap();
    assert!(error["error"].as_str().unwrap().contains("active lease"));
    assert!(!config.dev_root.join("fresh").exists());
    assert_eq!(
        fs::read(config.state_dir().join("leases.json")).unwrap(),
        lease_bytes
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
