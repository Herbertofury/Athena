//! Native Linux measurement launcher used by ci/benchmark.py.
//!
//! Its small post-exec process image avoids inheriting a Python controller's
//! peak RSS when forking the measured command. All child output is inherited
//! unchanged. This is development instrumentation, not a shipped product CLI.

#[cfg(target_os = "linux")]
fn measure() -> anyhow::Result<std::process::ExitCode> {
    use anyhow::{Context, ensure};
    use std::{ffi::OsString, fs::OpenOptions, io::Write, time::Instant};
    let mut args = std::env::args_os().skip(1);
    let metrics = args
        .next()
        .context("usage: measure_process NEW_METRICS_FILE COMMAND [ARGS...]")?;
    let program = args.next().context("missing command")?;
    let tail: Vec<OsString> = args.collect();
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(metrics)?;
    let started = Instant::now();
    let child = std::process::Command::new(program).args(tail).spawn()?;
    let pid = i32::try_from(child.id()).context("invalid child PID")?;
    let mut status = 0;
    let mut usage = std::mem::MaybeUninit::<libc::rusage>::uninit();
    loop {
        // SAFETY: pid is our live child, both output pointers are writable for
        // the exact libc types, and successful wait4 initializes all of rusage.
        let waited = unsafe { libc::wait4(pid, &mut status, 0, usage.as_mut_ptr()) };
        if waited == pid {
            break;
        }
        let error = std::io::Error::last_os_error();
        if error.kind() != std::io::ErrorKind::Interrupted {
            return Err(error.into());
        }
    }
    let elapsed = started.elapsed().as_secs_f64();
    // SAFETY: the successful wait4 call above initialized the structure.
    let usage = unsafe { usage.assume_init() };
    let exit_code = if libc::WIFEXITED(status) {
        libc::WEXITSTATUS(status)
    } else if libc::WIFSIGNALED(status) {
        128 + libc::WTERMSIG(status)
    } else {
        anyhow::bail!("unexpected child status");
    };
    let cpu = |value: libc::timeval| value.tv_sec as f64 + value.tv_usec as f64 / 1_000_000.0;
    let metrics = serde_json::json!({
        "seconds": elapsed,
        "exit_code": exit_code,
        "user_cpu_seconds": cpu(usage.ru_utime),
        "system_cpu_seconds": cpu(usage.ru_stime),
        "peak_rss_bytes": usage.ru_maxrss * 1024,
        "input_blocks": usage.ru_inblock,
        "output_blocks": usage.ru_oublock,
        "minor_page_faults": usage.ru_minflt,
        "major_page_faults": usage.ru_majflt,
        "voluntary_context_switches": usage.ru_nvcsw,
        "involuntary_context_switches": usage.ru_nivcsw,
    });
    serde_json::to_writer_pretty(&mut file, &metrics)?;
    file.write_all(b"\n")?;
    ensure!((0..=255).contains(&exit_code), "unrepresentable exit code");
    Ok(std::process::ExitCode::from(exit_code as u8))
}

#[cfg(target_os = "linux")]
fn main() -> std::process::ExitCode {
    match measure() {
        Ok(code) => code,
        Err(error) => {
            eprintln!("measurement failed: {error:#}");
            std::process::ExitCode::from(2)
        }
    }
}

#[cfg(not(target_os = "linux"))]
fn main() -> std::process::ExitCode {
    eprintln!("measure_process currently requires Linux wait4 resource accounting");
    std::process::ExitCode::from(2)
}
