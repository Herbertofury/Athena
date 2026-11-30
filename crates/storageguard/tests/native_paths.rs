use serde_json::{Value, json};
use std::{fs, path::Path, process::Command};

fn cli(policy: &Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_storageguard"));
    command.arg("--config").arg(policy);
    command
}

fn success(command: &mut Command) -> Value {
    let output = command.output().unwrap();
    assert!(output.status.success(), "{output:?}");
    assert!(output.stderr.is_empty(), "{output:?}");
    serde_json::from_slice(&output.stdout).expect("complete structured JSON")
}

#[cfg(unix)]
fn native(bytes: &[u8]) -> std::path::PathBuf {
    use std::{ffi::OsString, os::unix::ffi::OsStringExt};
    OsString::from_vec(bytes.to_vec()).into()
}

#[cfg(unix)]
fn encoded(path: &Path) -> Value {
    use std::os::unix::ffi::OsStrExt;
    assert!(path.to_str().is_none());
    json!({"platform":"unix", "bytes_hex":hex::encode(path.as_os_str().as_bytes())})
}

#[cfg(unix)]
#[test]
fn unix_native_names_survive_actual_policy_audit_lease_cleanup_and_restore() {
    use sha2::{Digest, Sha256};
    let temp = tempfile::tempdir().unwrap();
    let dev = temp.path().join(native(b"development-\x80"));
    let backup = temp.path().join(native(b"backup-\x81"));
    fs::create_dir(&dev).unwrap();
    let policy = dev.join(native(b"policy-\xff.json"));
    let configured = success(
        cli(&policy)
            .args(["init", "--project", "native-names", "--dev-root"])
            .arg(&dev)
            .arg("--backup-root")
            .arg(&backup),
    );
    assert_eq!(configured["dev_root"], encoded(&dev));
    assert_eq!(configured["backup_root"], encoded(&backup));
    assert!(!backup.exists());
    let tool = dev.join(native(b"native-tool-\xf8"));
    fs::copy(env!("CARGO_BIN_EXE_storageguard"), &tool).unwrap();
    let bound = success(cli(&policy).args(["tools", "bind", "git"]).arg(&tool));
    assert_eq!(bound["git"]["executable"], encoded(&tool));
    let preview = success(cli(&policy).args(["tools", "run", "git", "probe"]));
    assert_eq!(preview["executable"], encoded(&tool));
    assert_eq!(preview["cwd"], encoded(&dev));
    let capture = dev.join("probe.raw");
    let result = success(
        cli(&policy)
            .args(["tools", "run", "git", "probe", "--execute", "--stdout-file"])
            .arg(&capture),
    );
    assert_eq!(result["success"], true);
    assert_eq!(result["executable"], encoded(&tool));
    assert_eq!(result["stdout_file"], encoded(&capture));
    assert_eq!(
        result["stdout"],
        String::from_utf8(fs::read(&capture).unwrap()).unwrap()
    );
    let rejected_capture = dev.join("unsupported-adapter.raw");
    let unsupported = cli(&policy)
        .args(["tools", "run", "git", "audit", "--execute", "--stdout-file"])
        .arg(&rejected_capture)
        .output()
        .unwrap();
    assert_eq!(unsupported.status.code(), Some(2));
    assert_eq!(
        serde_json::from_slice::<Value>(&unsupported.stderr).unwrap()["ok"],
        false
    );
    assert!(!rejected_capture.exists());
    let selection = native(b"output-\xfe");
    fs::create_dir(dev.join(&selection)).unwrap();
    let first = selection.join(native(b"same-\x80"));
    let second = selection.join(native(b"same-\x81"));
    assert_ne!(first, second);
    assert_eq!(first.to_string_lossy(), second.to_string_lossy());
    let files = [
        (&first, b"first exact bytes".as_slice()),
        (&second, &[0, 255, 17, 9]),
    ];
    for (path, bytes) in &files {
        fs::write(dev.join(path), bytes).unwrap();
    }
    let protected = selection.join(native(b"protected-\xfd"));
    fs::write(dev.join(&protected), b"must stay").unwrap();
    success(
        cli(&policy)
            .args(["config", "path", "disposable", "add"])
            .arg(&selection),
    );
    let edited = success(
        cli(&policy)
            .args(["config", "path", "exclusion", "add"])
            .arg(&protected),
    );
    assert_eq!(
        edited["disposable_roots"],
        json!([encoded(&dev.join(&selection))])
    );
    assert_eq!(
        edited["exclusions"],
        json!([encoded(&dev.join(&protected))])
    );
    assert_eq!(success(cli(&policy).args(["config", "show"])), edited);
    let audit = success(
        cli(&policy)
            .args(["audit", "--hash", "--path"])
            .arg(&selection),
    );
    assert_eq!(audit["complete"], true);
    assert_eq!(audit["entries"].as_array().unwrap().len(), 3);
    assert_eq!(audit["skipped"][0]["path"], encoded(&protected));
    for (path, bytes) in &files {
        let expected_hash = hex::encode(Sha256::digest(bytes));
        let entry = audit["entries"]
            .as_array()
            .unwrap()
            .iter()
            .find(|entry| entry["path"] == encoded(path))
            .unwrap();
        assert_eq!(entry["snapshot"]["sha256"], expected_hash);
        let hashed = success(cli(&policy).arg("hash").arg(dev.join(path)));
        assert_eq!(hashed["path"], encoded(&dev.join(path)));
        assert_eq!(hashed["sha256"], expected_hash);
    }
    let report_path = dev.join(native(b"report-\xfc.json"));
    let written = success(
        cli(&policy)
            .args(["audit", "--hash", "--path"])
            .arg(&selection)
            .arg("--output")
            .arg(&report_path),
    );
    assert_eq!(
        serde_json::from_slice::<Value>(&fs::read(&report_path).unwrap()).unwrap(),
        written
    );
    let lease = success(
        cli(&policy)
            .args([
                "lease", "acquire", "--id", "native", "--owner", "fixture", "--path",
            ])
            .arg(&selection),
    );
    assert_eq!(lease["paths"], json!([encoded(&selection)]));
    assert_eq!(
        success(cli(&policy).args(["lease", "list"])),
        json!([lease])
    );
    let gate = success(cli(&policy).arg("gate"));
    assert_eq!(gate["passed"], true);
    assert_eq!(gate["audit"]["root"], encoded(&dev));
    assert_eq!(gate["leases"][0]["paths"], json!([encoded(&selection)]));
    let plan_path = dev.join(native(b"plan-\xfb.json"));
    let blocked = cli(&policy)
        .args(["plan", "--path"])
        .arg(&selection)
        .args([
            "--owner",
            "fixture",
            "--reason",
            "native regression",
            "--output",
        ])
        .arg(&plan_path)
        .output()
        .unwrap();
    assert_eq!(blocked.status.code(), Some(2));
    assert!(!plan_path.exists());
    assert_eq!(
        serde_json::from_slice::<Value>(&blocked.stderr).unwrap()["ok"],
        false
    );
    success(cli(&policy).args(["lease", "release", "--id", "native", "--owner", "fixture"]));
    let planned = success(
        cli(&policy)
            .args(["plan", "--path"])
            .arg(&selection)
            .args([
                "--owner",
                "fixture",
                "--reason",
                "native regression",
                "--output",
            ])
            .arg(&plan_path),
    );
    assert_eq!(
        planned["payload"]["requested_paths"],
        json!([encoded(&selection)])
    );
    let id = planned["id"].as_str().unwrap();
    let quarantined = success(
        cli(&policy)
            .args(["apply", "--plan"])
            .arg(&plan_path)
            .args([
                "--approve",
                id,
                "--approval-reference",
                "synthetic test authorization",
            ]),
    );
    assert_eq!(quarantined["status"], "quarantined");
    assert_eq!(quarantined["dev_root"], encoded(&dev));
    assert_eq!(quarantined["entries"].as_array().unwrap().len(), 2);
    for (path, _) in &files {
        assert!(!dev.join(path).exists());
        assert!(
            quarantined["entries"]
                .as_array()
                .unwrap()
                .iter()
                .any(|entry| entry["source"] == encoded(path))
        );
    }
    let receipt = dev
        .join(".storageguard/receipts")
        .join(format!("{id}.json"));
    assert_eq!(
        success(cli(&policy).arg("receipt").arg(&receipt)),
        quarantined
    );
    let restored = success(cli(&policy).args(["restore", "--receipt"]).arg(&receipt));
    assert_eq!(restored["status"], "restored");
    for (path, bytes) in &files {
        assert_eq!(fs::read(dev.join(path)).unwrap(), *bytes);
    }
    assert_eq!(fs::read(dev.join(&protected)).unwrap(), b"must stay");
    let removed = success(
        cli(&policy)
            .args(["config", "path", "exclusion", "remove"])
            .arg(&protected),
    );
    assert_eq!(removed["exclusions"], json!([]));
    // Cross the durable-prefix threshold with native filenames as well.
    let deletes = native(b"delete-\xfa");
    fs::create_dir(dev.join(&deletes)).unwrap();
    for index in 0..18 {
        fs::write(
            dev.join(&deletes).join(native(&[b'x', 0x80 + index])),
            [index],
        )
        .unwrap();
    }
    success(
        cli(&policy)
            .args(["config", "path", "disposable", "add"])
            .arg(&deletes),
    );
    let delete_plan = dev.join("delete-plan.json");
    let planned = success(
        cli(&policy)
            .args(["plan", "--path"])
            .arg(&deletes)
            .args([
                "--action",
                "delete",
                "--owner",
                "fixture",
                "--reason",
                "native deletion regression",
                "--output",
            ])
            .arg(&delete_plan),
    );
    let deleted = success(
        cli(&policy)
            .args(["apply", "--plan"])
            .arg(&delete_plan)
            .args([
                "--approve",
                planned["id"].as_str().unwrap(),
                "--approval-reference",
                "synthetic disposable fixture authorization",
            ]),
    );
    assert_eq!(deleted["status"], "deleted");
    assert_eq!(deleted["entries"].as_array().unwrap().len(), 18);
    assert_eq!(fs::read_dir(dev.join(&deletes)).unwrap().count(), 0);
    for (path, bytes) in &files {
        assert_eq!(fs::read(dev.join(path)).unwrap(), *bytes);
    }
}

#[cfg(unix)]
#[test]
fn native_policy_encoding_does_not_bypass_traversal_or_platform_checks() {
    let temp = tempfile::tempdir().unwrap();
    let dev = temp.path().join("dev");
    fs::create_dir(&dev).unwrap();
    let policy = dev.join("policy.json");
    let good = success(
        cli(&policy)
            .args(["init", "--project", "fixture", "--dev-root"])
            .arg(&dev),
    );
    let protected = temp.path().join("retained-source");
    fs::write(&protected, b"unchanged").unwrap();
    for invalid in [
        json!({"platform":"unix", "bytes_hex":hex::encode(b"../retained-source")}),
        json!({"platform":"windows", "utf16le_hex":"7800"}),
        json!({"platform":"unix", "bytes_hex":"8"}),
    ] {
        let mut changed = good.clone();
        changed["exclusions"] = json!([invalid]);
        let bytes = serde_json::to_vec(&changed).unwrap();
        fs::write(&policy, &bytes).unwrap();
        let output = cli(&policy).args(["config", "show"]).output().unwrap();
        assert_eq!(output.status.code(), Some(2), "{output:?}");
        assert!(output.stdout.is_empty());
        assert_eq!(
            serde_json::from_slice::<Value>(&output.stderr).unwrap()["ok"],
            false
        );
        assert_eq!(fs::read(&policy).unwrap(), bytes);
        assert!(!dev.join(".storageguard").exists());
        assert_eq!(fs::read(&protected).unwrap(), b"unchanged");
    }
}

#[cfg(windows)]
#[test]
fn windows_unpaired_utf16_names_are_reported_losslessly_without_mutation() {
    use std::{ffi::OsString, os::windows::ffi::OsStringExt};
    let temp = tempfile::tempdir().unwrap();
    let dev = temp.path().join("dev");
    fs::create_dir(&dev).unwrap();
    let policy = dev.join("policy.json");
    success(
        cli(&policy)
            .args(["init", "--project", "fixture", "--dev-root"])
            .arg(&dev),
    );
    let unit_sets = [[b'x' as u16, 0xd800], [b'x' as u16, 0xd801]];
    let names: Vec<_> = unit_sets
        .iter()
        .map(|units| OsString::from_wide(units))
        .collect();
    assert_ne!(names[0], names[1]);
    assert_eq!(names[0].to_string_lossy(), names[1].to_string_lossy());
    let encoded: Vec<_> = unit_sets.into_iter().map(|units| {
        json!({"platform":"windows", "utf16le_hex":hex::encode(units.into_iter().flat_map(u16::to_le_bytes).collect::<Vec<_>>())})
    }).collect();
    for name in &names {
        fs::write(dev.join(name), b"exact native name retained").unwrap();
    }
    fs::write(dev.join("ordinary.bin"), b"ordinary sibling retained").unwrap();
    for (operation, exit_code) in [("audit", 3), ("gate", 4)] {
        let output = cli(&policy).arg(operation).output().unwrap();
        assert_eq!(output.status.code(), Some(exit_code), "{output:?}");
        assert!(output.stderr.is_empty());
        let value: Value = serde_json::from_slice(&output.stdout).unwrap();
        let audit = if operation == "gate" {
            &value["audit"]
        } else {
            &value
        };
        assert_eq!(audit["complete"], false);
        assert_eq!(audit["errors"].as_array().unwrap().len(), 2);
        for expected in &encoded {
            assert!(
                audit["errors"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|error| error["path"] == *expected)
            );
        }
        assert!(
            audit["entries"]
                .as_array()
                .unwrap()
                .iter()
                .any(|entry| entry["path"] == "ordinary.bin")
        );
    }
    for name in names {
        assert_eq!(
            fs::read(dev.join(name)).unwrap(),
            b"exact native name retained"
        );
    }
    assert_eq!(
        fs::read(dev.join("ordinary.bin")).unwrap(),
        b"ordinary sibling retained"
    );
    assert!(!dev.join(".storageguard").exists());
}

#[cfg(windows)]
#[test]
fn windows_gate_preserves_timestamps_outside_signed_64_bit_nanoseconds() {
    use std::time::{Duration, UNIX_EPOCH};
    let temp = tempfile::tempdir().unwrap();
    let dev = temp.path().join("dev");
    fs::create_dir(&dev).unwrap();
    let policy = dev.join("policy.json");
    success(
        cli(&policy)
            .args(["init", "--project", "fixture", "--dev-root"])
            .arg(&dev),
    );
    let file = fs::File::create(dev.join("old-date.bin")).unwrap();
    file.set_times(
        fs::FileTimes::new().set_modified(
            UNIX_EPOCH
                .checked_sub(Duration::from_secs(11_000_000_000))
                .unwrap(),
        ),
    )
    .unwrap();
    drop(file);
    let output = cli(&policy).arg("gate").output().unwrap();
    assert!(output.status.success(), "{output:?}");
    assert!(output.stderr.is_empty());
    let text = String::from_utf8(output.stdout).unwrap();
    assert!(
        text.contains("\"modified_ns\": -11000000000000000000"),
        "{text}"
    );
    let value: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(value["passed"], true);
}
