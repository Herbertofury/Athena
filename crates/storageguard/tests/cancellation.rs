#![cfg(unix)]

use std::{
    fs,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, Instant},
};
use storageguard::config::Config;

struct TestProcess {
    child: Option<Child>,
    worker_file: PathBuf,
}

impl Drop for TestProcess {
    fn drop(&mut self) {
        if let Some(child) = &mut self.child {
            // Only fixture-owned process IDs are read from this private temp
            // directory. The worker is its runner-created process-group leader.
            if let Ok(text) = fs::read_to_string(&self.worker_file)
                && let Ok(pid) = text.trim().parse::<i32>()
                && pid > 1
            {
                unsafe {
                    libc::kill(-pid, libc::SIGKILL);
                }
            }
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

fn wait_for(path: &Path, child: &mut Child) {
    let started = Instant::now();
    while !path.exists() {
        assert!(
            child.try_wait().unwrap().is_none(),
            "CLI exited before fixture was ready"
        );
        assert!(
            started.elapsed() < Duration::from_secs(5),
            "fixture startup timed out"
        );
        thread::sleep(Duration::from_millis(10));
    }
}

#[cfg(target_os = "linux")]
fn assert_not_executing(pid: i32) {
    if let Ok(stat) = fs::read_to_string(format!("/proc/{pid}/stat")) {
        // A killed grandchild can await init's reaper. A zombie cannot execute
        // or retain open pipes; any live/sleeping state would be a leak.
        assert_eq!(
            stat.rsplit_once(") ").unwrap().1.split_whitespace().next(),
            Some("Z")
        );
    }
}

fn signal_cancels_real_cli(signal: i32) {
    let temp = tempfile::tempdir().unwrap();
    let dev = temp.path().join("development");
    fs::create_dir(&dev).unwrap();
    let executable = dev.join("fake-git");
    fs::write(&executable,
        "#!/bin/sh\nsleep 30 &\nprintf '%s\\n' \"$!\" > grandchild.pid\nprintf '%s\\n' \"$$\" > worker.pid\nprintf ready > ready\nwait\n").unwrap();
    fs::set_permissions(&executable, fs::Permissions::from_mode(0o700)).unwrap();
    let mut config = Config::new("cancellation-test".into(), &dev, None).unwrap();
    config.bind_tool("git", &executable).unwrap();
    let policy = dev.join(".storageguard.json");
    config.save_new(&policy).unwrap();
    let child = Command::new(env!("CARGO_BIN_EXE_storageguard"))
        .arg("--config")
        .arg(&policy)
        .args([
            "tools",
            "run",
            "git",
            "probe",
            "--execute",
            "--timeout-secs",
            "30",
        ])
        .current_dir(&dev)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut process = TestProcess {
        child: Some(child),
        worker_file: dev.join("worker.pid"),
    };
    wait_for(&dev.join("ready"), process.child.as_mut().unwrap());
    let worker: i32 = fs::read_to_string(dev.join("worker.pid"))
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    let grandchild: i32 = fs::read_to_string(dev.join("grandchild.pid"))
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    let started = Instant::now();
    // Signal StorageGuard alone. The test never signals the test runner or
    // directly signals the worker tree on its successful path.
    let pid = i32::try_from(process.child.as_ref().unwrap().id()).unwrap();
    assert_eq!(unsafe { libc::kill(pid, signal) }, 0);
    while process
        .child
        .as_mut()
        .unwrap()
        .try_wait()
        .unwrap()
        .is_none()
    {
        assert!(
            started.elapsed() < Duration::from_secs(5),
            "CLI cancellation did not finish promptly"
        );
        thread::sleep(Duration::from_millis(10));
    }
    let output = process.child.take().unwrap().wait_with_output().unwrap();
    assert_eq!(
        output.status.code(),
        Some(6),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let result: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(result["cancelled"], true);
    assert_eq!(result["success"], false);
    assert_eq!(result["command_succeeded"], false);
    assert_eq!(result["timed_out"], false);
    assert!(started.elapsed() < Duration::from_secs(5));
    #[cfg(target_os = "linux")]
    {
        assert_not_executing(worker);
        assert_not_executing(grandchild);
    }
    #[cfg(not(target_os = "linux"))]
    let _ = (worker, grandchild);
}

#[test]
fn sigint_cancels_real_runner_and_its_descendants() {
    signal_cancels_real_cli(libc::SIGINT);
}

#[test]
fn sigterm_cancels_real_runner_and_its_descendants() {
    signal_cancels_real_cli(libc::SIGTERM);
}

#[test]
fn backend_environment_cannot_override_the_reviewed_command() {
    let temp = tempfile::tempdir().unwrap();
    let dev = temp.path().join("development");
    fs::create_dir(&dev).unwrap();
    let executable = dev.join("fixture-rustic");
    fs::write(&executable, "#!/bin/sh\nprintf '%s|%s|%s|%s' \"${RUSTIC_PASSWORD-unset}\" \"${RUSTIC_PASSWORD_COMMAND-unset}\" \"${RESTIC_REPOSITORY-unset}\" \"${STORAGEGUARD_FIXTURE_VALUE-unset}\"\n").unwrap();
    fs::set_permissions(&executable, fs::Permissions::from_mode(0o700)).unwrap();
    let mut config = Config::new("environment-test".into(), &dev, None).unwrap();
    config.bind_tool("rustic", &executable).unwrap();
    let policy = dev.join(".storageguard.json");
    config.save_new(&policy).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_storageguard"))
        .arg("--config")
        .arg(&policy)
        .args(["tools", "run", "rustic", "probe", "--execute"])
        .env("RUSTIC_PASSWORD", "fixture-not-a-real-password")
        .env("RUSTIC_PASSWORD_COMMAND", "fixture-unwanted-key-command")
        .env("RESTIC_REPOSITORY", "fixture-unwanted-repository")
        .env("STORAGEGUARD_FIXTURE_VALUE", "kept")
        .current_dir(&dev)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let receipt: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(receipt["stdout"], "unset|unset|unset|kept");
    assert_eq!(receipt["success"], true);
}
