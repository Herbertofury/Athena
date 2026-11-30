use anyhow::{Context, Result, bail, ensure};
use clap::{Parser, Subcommand};
use serde::Serialize;
use serde_json::json;
use std::{
    io::Write,
    path::{Path, PathBuf},
    process::ExitCode,
};
use storageguard::{
    backup,
    config::{BackupConfig, Config, set_path_list},
    hash_file, plan, read_json, scan, tools, write_new_json,
};

const EXECUTION_TIMEOUT_HELP: &str = "Maximum runtime for each invoked external command, in seconds. Allowed range: 1 through 86400.\n\nOn expiry, StorageGuard stops the owned process group/job, reports timed_out: true and success: false in the JSON result, and exits 6. Inspect that result before retrying: work already completed by the tool is not undone.";

const BACKUP_ACTION_HELP: &str = "Actions:\n  init: initialize the configured recovery repository.\n  create (alias: backup): create an incremental backup of the development root.\n  snapshots (alias: list): list stored snapshots and their full IDs.\n  check: read all repository data to check integrity.\n  configure: change Rustic compression for future writes; existing blobs are not recompressed.\n  restore: restore one exact snapshot into a fresh nonexistent destination.\n  retention-preview (alias: retention-plan): show the backend's retention dry run; no snapshots are deleted.\n\nWithout --execute, every action only previews its exact argument vector; no backend is launched. With --execute, the selected operation runs. Check the JSON result before treating an operation as complete or retrying it.\n\nExamples:\n  storageguard backup snapshots --execute\n  storageguard backup restore --snapshot FULL_64_HEX_ID --destination NEW_RELATIVE_PATH\nInspect the restore preview, then add --execute to run it. Use --config PATH to select another local policy.\n\nGuide: https://github.com/Herbertofury/Athena/blob/main/crates/storageguard/docs/BACKUP-RESEARCH.md";

#[derive(Parser)]
#[command(
    version,
    about = "CLI-first storage governance: audit, recover, and review exact cleanup batches. JSON output; no daemon or assumed installation paths."
)]
struct Cli {
    #[arg(long, global = true, default_value = ".storageguard.json")]
    config: PathBuf,
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Write a new portable project policy. Never replaces existing policy.
    Init {
        #[arg(long)]
        project: String,
        #[arg(long)]
        dev_root: PathBuf,
        #[arg(long)]
        backup_root: Option<PathBuf>,
    },
    /// View/edit machine-local policy. Edits invalidate previous cleanup plans.
    Config {
        #[command(subcommand)]
        command: ConfigCommand,
    },
    /// Read-only native inventory. Does not follow links, mounts or reparse points.
    Audit {
        /// Select a path relative to the development root; '.' or no selector scans the whole root.
        #[arg(long)]
        path: Vec<PathBuf>,
        #[arg(long)]
        hash: bool,
        #[arg(long, default_value_t = 1_000_000)]
        max_entries: usize,
        #[arg(long)]
        output: Option<PathBuf>,
    },
    /// Budget/inspection gate for CI and task start/closeout. No cleanup.
    Gate {
        #[arg(long, default_value_t = 1_000_000)]
        max_entries: usize,
    },
    /// Independently compare source/restored trees by names and file hashes.
    VerifyRestore {
        #[arg(long)]
        source: PathBuf,
        #[arg(long)]
        restored: PathBuf,
        #[arg(long, default_value_t = 1_000_000)]
        max_entries: usize,
    },
    /// Plan exact regular files within explicitly configured disposable roots.
    Plan {
        #[arg(long, required = true)]
        path: Vec<PathBuf>,
        #[arg(long,value_enum,default_value_t=plan::Action::Quarantine)]
        action: plan::Action,
        #[arg(long)]
        owner: String,
        #[arg(long)]
        reason: String,
        #[arg(long)]
        output: PathBuf,
        #[arg(long, default_value_t = 1_000_000)]
        max_entries: usize,
    },
    /// Apply one genuinely approved, unchanged batch. Never use this to manufacture approval.
    Apply {
        #[arg(long)]
        plan: PathBuf,
        #[arg(long)]
        approve: String,
        #[arg(long)]
        approval_reference: String,
    },
    /// Restore quarantined files using the local receipt; never overwrites.
    Restore {
        #[arg(long)]
        receipt: PathBuf,
    },
    /// Inspect a complete recorded cleanup receipt, including durable deletion progress.
    ///
    /// Reads the original local receipt without acquiring a project lock or
    /// changing files. This reports recorded progress, not a fresh content audit.
    /// A valid receipt exits zero even when its status is partial or in progress;
    /// inspect the status and entries before deciding how to recover.
    Receipt { receipt: PathBuf },
    /// Register active task ownership. Leases never silently expire.
    Lease {
        #[command(subcommand)]
        command: LeaseCommand,
    },
    /// Discover, pin, inspect and run optional CLI tools without a shell.
    Tools {
        #[command(subcommand)]
        command: ToolCommand,
    },
    /// Preview recovery commands; --execute runs them. Rustic is the default; no auto-prune.
    #[command(after_long_help = BACKUP_ACTION_HELP)]
    Backup {
        /// Select the recovery operation; the action guide below explains its effects and aliases.
        #[arg(value_parser = ["init", "create", "backup", "snapshots", "list", "check", "configure", "restore", "retention-preview", "retention-plan"])]
        action: String,
        /// Exact 64-character hexadecimal snapshot ID, only for restore.
        ///
        /// Pair with --destination. Obtain a full ID with backup snapshots --execute;
        /// moving selectors such as latest are rejected.
        #[arg(long, required_if_eq("action", "restore"), requires = "destination")]
        snapshot: Option<String>,
        /// Restore into a fresh nonexistent directory strictly inside the development root.
        ///
        /// Relative paths resolve from that root. Existing data is never overwritten;
        /// choose another new destination if the path already exists. Required with
        /// --snapshot, only for restore. Protected paths and the current raw-output
        /// files must not overlap the destination.
        #[arg(long, required_if_eq("action", "restore"), requires = "snapshot")]
        destination: Option<PathBuf>,
        /// Run the selected operation; omit to preview without launching a backend.
        #[arg(long)]
        execute: bool,
        /// Limit the runtime of the selected backend operation in seconds.
        #[arg(long, default_value_t = 3600, long_help = EXECUTION_TIMEOUT_HELP, value_parser = clap::value_parser!(u64).range(1..=86_400))]
        timeout_secs: u64,
        /// Preview or capture complete raw stdout in a new file under the development root.
        ///
        /// Preview validates and displays this destination without creating it;
        /// --execute creates it. Backup creation excludes its own live capture.
        #[arg(long)]
        stdout_file: Option<PathBuf>,
        /// Preview or capture complete raw stderr in a new file under the development root.
        ///
        /// Preview validates and displays this destination without creating it;
        /// --execute creates it. It must differ from the stdout destination.
        #[arg(long)]
        stderr_file: Option<PathBuf>,
    },
    /// SHA-256 a local executable or artifact for provenance.
    Hash { path: PathBuf },
}

#[derive(Subcommand)]
enum ConfigCommand {
    Show,
    /// Add/remove cleanup exclusions, protected deployment targets, disposable outputs.
    Path {
        #[arg(value_parser=["exclusion","deployment","disposable"])]
        kind: String,
        #[arg(value_parser=["add","remove"])]
        action: String,
        path: PathBuf,
    },
    /// Set the file-allocation budget; omit --bytes to clear the budget.
    Budget {
        /// Maximum audited file allocation in bytes; omit to clear the budget.
        ///
        /// Exceeding the budget makes gate fail with exit 4. Setting or clearing
        /// this policy value never starts cleanup or deletes files.
        #[arg(long)]
        bytes: Option<u64>,
    },
    Roots {
        #[arg(long, required_unless_present = "clear_backup")]
        backup_root: Option<PathBuf>,
        #[arg(long, conflicts_with = "backup_root")]
        clear_backup: bool,
    },
    Retention {
        #[arg(long)]
        keep_last: u32,
    },
    Backup {
        #[arg(long,default_value="rustic",value_parser=["rustic","restic"])]
        engine: String,
        #[arg(long)]
        password_file: PathBuf,
        #[arg(long, default_value = "auto")]
        compression: String,
    },
}

#[derive(Subcommand)]
enum LeaseCommand {
    List,
    Acquire {
        #[arg(long)]
        id: String,
        #[arg(long)]
        owner: String,
        #[arg(long, required = true)]
        path: Vec<PathBuf>,
    },
    Release {
        #[arg(long)]
        id: String,
        #[arg(long)]
        owner: String,
    },
}

#[derive(Subcommand)]
enum ToolCommand {
    List,
    Bind {
        id: String,
        executable: PathBuf,
    },
    Unbind {
        id: String,
    },
    Doctor {
        /// Limit each configured tool probe's runtime in seconds.
        #[arg(long, default_value_t = 15, long_help = EXECUTION_TIMEOUT_HELP, value_parser = clap::value_parser!(u64).range(1..=86_400))]
        timeout_secs: u64,
    },
    Run {
        id: String,
        #[arg(value_parser=["probe","audit"])]
        operation: String,
        /// Run the configured tool; omit to preview without launching it.
        #[arg(long)]
        execute: bool,
        /// Limit the configured tool's runtime in seconds.
        #[arg(long, default_value_t = 60, long_help = EXECUTION_TIMEOUT_HELP, value_parser = clap::value_parser!(u64).range(1..=86_400))]
        timeout_secs: u64,
        /// Preview or capture complete raw stdout in a new file under the development root.
        ///
        /// Preview validates and displays the destination without creating it.
        /// Add --execute to create the file and run the configured tool.
        #[arg(long)]
        stdout_file: Option<PathBuf>,
        /// Preview or capture complete raw stderr in a new file under the development root.
        ///
        /// Preview creates no files. The destination must be new and different
        /// from stdout; --execute creates it when the configured tool runs.
        #[arg(long)]
        stderr_file: Option<PathBuf>,
    },
}

#[derive(Serialize)]
struct OutputPaths {
    #[serde(
        with = "storageguard::native_path::option",
        skip_serializing_if = "Option::is_none"
    )]
    stdout_file: Option<PathBuf>,
    #[serde(
        with = "storageguard::native_path::option",
        skip_serializing_if = "Option::is_none"
    )]
    stderr_file: Option<PathBuf>,
}

#[derive(Serialize)]
struct CommandPreview<'a> {
    #[serde(flatten)]
    command: &'a tools::CommandSpec,
    #[serde(flatten)]
    outputs: &'a OutputPaths,
}

#[derive(Serialize)]
struct GateReport<'a> {
    audit: &'a scan::Audit,
    leases: Vec<plan::Lease>,
    passed: bool,
    scope: &'static str,
}

fn emit(value: &impl Serialize) -> Result<()> {
    let mut stdout = std::io::BufWriter::with_capacity(64 * 1024, std::io::stdout().lock());
    serde_json::to_writer_pretty(&mut stdout, value)?;
    stdout.write_all(b"\n")?;
    stdout.flush()?;
    Ok(())
}
fn output(value: &impl Serialize, path: Option<&Path>) -> Result<()> {
    if let Some(p) = path {
        write_new_json(p, value)?;
    }
    emit(value)
}

fn local_output(c: &Config, path: &Path) -> Result<PathBuf> {
    let path = c.resolve(path)?;
    ensure!(
        storageguard::config::within(&path, &c.dev_root),
        "reports and plans must remain inside the configured development root"
    );
    let relative = path.strip_prefix(&c.dev_root)?;
    ensure!(
        !storageguard::config::reserved(relative),
        "reports and plans must not replace or populate internal state or Git data"
    );
    validate_write_scope(c, &path)?;
    Ok(path)
}

fn validate_write_scope(c: &Config, path: &Path) -> Result<()> {
    ensure!(
        !c.exclusions
            .iter()
            .chain(&c.deployment_targets)
            .chain(&c.backup_root)
            .any(|protected| storageguard::config::overlaps(path, protected)),
        "output overlaps a protected path"
    );
    let relative = path.strip_prefix(&c.dev_root)?;
    for lease in plan::leases(c)? {
        ensure!(
            !lease
                .paths
                .iter()
                .any(|p| storageguard::config::overlaps(relative, p)),
            "output overlaps active lease {} owned by {}",
            lease.id,
            lease.owner
        );
    }
    Ok(())
}

fn validate_raw_outputs(
    c: &Config,
    stdout: Option<&Path>,
    stderr: Option<&Path>,
) -> Result<OutputPaths> {
    let paths = tools::validate_log_paths(&c.dev_root, stdout, stderr)?;
    ensure!(
        paths.len() == usize::from(stdout.is_some()) + usize::from(stderr.is_some()),
        "raw output validation did not retain every requested destination"
    );
    for path in &paths {
        validate_write_scope(c, path)?;
    }
    let mut paths = paths.into_iter();
    Ok(OutputPaths {
        stdout_file: stdout.and_then(|_| paths.next()),
        stderr_file: stderr.and_then(|_| paths.next()),
    })
}

fn unchanged_policy(c: &Config, path: &Path) -> Result<()> {
    ensure!(
        Config::load(path)?.digest()? == c.digest()?,
        "policy changed before execution"
    );
    Ok(())
}

/// A root selector is useful for read-only inspection, but never expands the
/// mutation commands' strict path contract. Validate every other selector before
/// collapsing the request so a root alias cannot conceal an invalid path.
fn audit_selection(paths: Vec<PathBuf>) -> Result<Vec<PathBuf>> {
    let mut whole_root = false;
    for path in &paths {
        if path == Path::new(".") {
            whole_root = true;
        } else {
            storageguard::config::safe_relative(path)?;
        }
    }
    Ok(if whole_root { Vec::new() } else { paths })
}

fn run(cli: Cli) -> Result<u8> {
    if let Commands::Hash { path } = &cli.command {
        emit(&json!({"path":storageguard::native_path::PathRef(path),"sha256":hash_file(path)?}))?;
        return Ok(0);
    }
    if let Commands::Tools {
        command: ToolCommand::List,
    } = &cli.command
    {
        emit(&tools::catalog())?;
        return Ok(0);
    }
    if let Commands::Init {
        project,
        dev_root,
        backup_root,
    } = &cli.command
    {
        let c = Config::new(project.clone(), dev_root, backup_root.as_deref())?;
        c.save_new(&cli.config)?;
        emit(&c)?;
        return Ok(0);
    }
    let mut c = Config::load(&cli.config).with_context(|| {
        format!(
            "cannot load policy {}; select an existing policy with --config PATH, or create a new policy with --config NEW_POLICY init --project NAME --dev-root PATH",
            cli.config.display()
        )
    })?;
    let original_policy_digest = c.digest()?;
    let policy_location = std::fs::canonicalize(&cli.config)?;
    ensure!(
        !c.disposable_roots
            .iter()
            .any(|p| storageguard::config::within(&policy_location, p)),
        "policy file must be outside disposable outputs"
    );
    match cli.command {
        Commands::Config { command } => {
            match command {
                ConfigCommand::Show => {
                    emit(&c)?;
                    return Ok(0);
                }
                ConfigCommand::Path { kind, action, path } => {
                    set_path_list(&mut c, &kind, action == "add", &path)?
                }
                ConfigCommand::Budget { bytes } => c.budget_bytes = bytes,
                ConfigCommand::Roots {
                    backup_root,
                    clear_backup,
                } => {
                    ensure!(
                        backup_root.is_some() != clear_backup,
                        "choose exactly one of --backup-root or --clear-backup"
                    );
                    c.backup_root = backup_root.map(|p| c.resolve(&p)).transpose()?;
                }
                ConfigCommand::Retention { keep_last } => c.keep_last = keep_last,
                ConfigCommand::Backup {
                    engine,
                    password_file,
                    compression,
                } => {
                    let password_file =
                        storageguard::config::normalize(&password_file, &std::env::current_dir()?)?;
                    ensure!(password_file.is_file(), "password file must already exist");
                    c.backup = Some(BackupConfig {
                        engine,
                        password_file,
                        compression,
                    });
                }
            }
            c.replace_if_unchanged(&cli.config, &original_policy_digest)?;
            emit(&c)?;
        }
        Commands::Audit {
            path,
            hash,
            max_entries,
            output: out,
        } => {
            let out = out.map(|p| local_output(&c, &p)).transpose()?;
            let report = scan::audit(&c, &audit_selection(path)?, hash, max_entries)?;
            let _output_lock = out.as_ref().map(|_| c.lock()).transpose()?;
            if let Some(out) = &out {
                unchanged_policy(&c, &cli.config)?;
                local_output(&c, out)?;
            }
            output(&report, out.as_deref())?;
            if !report.complete {
                return Ok(3);
            }
        }
        Commands::Gate { max_entries } => {
            let report = scan::audit(&c, &[], false, max_entries)?;
            let passed =
                report.complete && !report.budget_exceeded && report.allocation_unknown_files == 0;
            emit(&GateReport {
                passed,
                audit: &report,
                leases: plan::leases(&c)?,
                scope: "Read-only project inventory and file allocation budget; no claim that unrelated processes, CI or deployment are controlled.",
            })?;
            if !passed {
                return Ok(4);
            }
        }
        Commands::VerifyRestore {
            source,
            restored,
            max_entries,
        } => {
            let result = scan::compare(&c, &source, &restored, max_entries)?;
            let equal = result.content_equal;
            emit(&result)?;
            if !equal {
                return Ok(4);
            }
        }
        Commands::Plan {
            path,
            action,
            owner,
            reason,
            output: out,
            max_entries,
        } => {
            let out = local_output(&c, &out)?;
            ensure!(
                !path
                    .iter()
                    .any(|p| storageguard::config::within(&out, &c.dev_root.join(p))),
                "plan output must be outside the selected cleanup paths"
            );
            let p = plan::create(&c, path, action, owner, reason, max_entries)?;
            let _output_lock = c.lock()?;
            unchanged_policy(&c, &cli.config)?;
            local_output(&c, &out)?;
            write_new_json(&out, &p)?;
            emit(&p)?;
        }
        Commands::Apply {
            plan: p,
            approve,
            approval_reference,
        } => {
            let p: plan::Plan = read_json(&p)?;
            ensure!(
                Config::load(&cli.config)?.digest()? == c.digest()?,
                "policy changed"
            );
            let journal = plan::apply(&c, &cli.config, &p, &approve, &approval_reference)?;
            emit(&journal)?;
            if journal.status == "partial_failure" {
                return Ok(5);
            }
        }
        Commands::Restore { receipt } => {
            let journal = plan::restore_checked(&c, &cli.config, &receipt)?;
            emit(&journal)?;
            if journal.status == "partially_restored_deleted_files_unavailable" {
                return Ok(5);
            }
        }
        Commands::Receipt { receipt } => emit(&plan::read_receipt(&c, &receipt)?)?,
        Commands::Lease { command } => match command {
            LeaseCommand::List => emit(&plan::leases(&c)?)?,
            LeaseCommand::Acquire { id, owner, path } => {
                emit(&plan::acquire(&c, id, owner, path)?)?
            }
            LeaseCommand::Release { id, owner } => {
                plan::release(&c, &id, &owner)?;
                emit(&json!({"released":id}))?;
            }
        },
        Commands::Tools { command } => match command {
            ToolCommand::List => unreachable!(),
            ToolCommand::Bind { id, executable } => {
                c.bind_tool(&id, &executable)?;
                c.replace_if_unchanged(&cli.config, &original_policy_digest)?;
                emit(&c.tools)?;
            }
            ToolCommand::Unbind { id } => {
                c.tools.remove(&id);
                c.replace_if_unchanged(&cli.config, &original_policy_digest)?;
                emit(&c.tools)?;
            }
            ToolCommand::Doctor { timeout_secs } => {
                let mut results = vec![];
                let mut all_configured_tools_passed = true;
                for t in tools::catalog() {
                    let r = if let Some(b) = c.tools.get(t.id) {
                        match tools::probe(&c, t.id)
                            .and_then(|spec| tools::run(&spec, b, timeout_secs))
                        {
                            Ok(result) => {
                                all_configured_tools_passed &= result.success;
                                json!({"id":t.id,"configured":true,"result":result})
                            }
                            Err(e) => {
                                all_configured_tools_passed = false;
                                json!({"id":t.id,"configured":true,"error":format!("{e:#}")})
                            }
                        }
                    } else {
                        json!({"id":t.id,"configured":false})
                    };
                    results.push(r);
                }
                emit(&results)?;
                if !all_configured_tools_passed {
                    return Ok(6);
                }
            }
            ToolCommand::Run {
                id,
                operation,
                execute,
                timeout_secs,
                stdout_file,
                stderr_file,
            } => {
                let spec = if operation == "probe" {
                    tools::probe(&c, &id)?
                } else {
                    tools::audit(&c, &id)?
                };
                if !execute {
                    let outputs =
                        validate_raw_outputs(&c, stdout_file.as_deref(), stderr_file.as_deref())?;
                    emit(&CommandPreview {
                        command: &spec,
                        outputs: &outputs,
                    })?
                } else {
                    let _lock = c.lock()?;
                    unchanged_policy(&c, &cli.config)?;
                    let outputs =
                        validate_raw_outputs(&c, stdout_file.as_deref(), stderr_file.as_deref())?;
                    let result = tools::run_with_logs(
                        &spec,
                        c.tools.get(&id).context("tool is unconfigured")?,
                        timeout_secs,
                        outputs.stdout_file.as_deref(),
                        outputs.stderr_file.as_deref(),
                    )?;
                    let success = result.success;
                    emit(&result)?;
                    if !success {
                        return Ok(6);
                    }
                }
            }
        },
        Commands::Backup {
            action,
            snapshot,
            destination,
            execute,
            timeout_secs,
            stdout_file,
            stderr_file,
        } => {
            let _lock = execute.then(|| c.lock()).transpose()?;
            if execute {
                unchanged_policy(&c, &cli.config)?;
            }
            let outputs = validate_raw_outputs(&c, stdout_file.as_deref(), stderr_file.as_deref())?;
            let mut spec = backup::build_command_with_outputs(
                &c,
                &action,
                snapshot.as_deref(),
                destination.as_deref(),
                &cli.config,
                outputs.stdout_file.as_deref(),
                outputs.stderr_file.as_deref(),
            )?;
            if action == "restore" {
                let destination = c.resolve(
                    destination
                        .as_deref()
                        .context("restore destination required")?,
                )?;
                validate_write_scope(&c, &destination)?;
            }
            if !execute {
                emit(&CommandPreview {
                    command: &spec,
                    outputs: &outputs,
                })?
            } else {
                // A restore is destructive to its fresh destination and the pinned
                // Rustic 0.12 backend can abort while restoring a damaged pack.
                // Run a full repository integrity check first and fail closed:
                // never start restore unless the selected backend completed the
                // check successfully and its complete output was captured.
                if action == "restore" {
                    let check_spec = backup::build_command_with_outputs(
                        &c,
                        "check",
                        None,
                        None,
                        &cli.config,
                        None,
                        None,
                    )?;
                    let check = tools::run_with_logs(
                        &check_spec,
                        c.tools
                            .get(&check_spec.tool)
                            .context("backup tool not configured")?,
                        timeout_secs,
                        None,
                        None,
                    )?;
                    if !check.success {
                        emit(&json!({
                            "ok": false,
                            "stage": "restore-integrity-preflight",
                            "restore_started": false,
                            "error": "repository integrity preflight failed; restore was not started",
                            "integrity_check": check
                        }))?;
                        return Ok(6);
                    }
                }
                // The full-data check can take a long time. Revalidate the fresh
                // destination immediately before spawning restore so a concurrent
                // writer cannot populate it during preflight and have its data
                // overwritten by the delayed restore.
                if action == "restore" {
                    spec = match backup::build_command_with_outputs(
                        &c,
                        &action,
                        snapshot.as_deref(),
                        destination.as_deref(),
                        &cli.config,
                        outputs.stdout_file.as_deref(),
                        outputs.stderr_file.as_deref(),
                    ) {
                        Ok(spec) => spec,
                        Err(error) => {
                            emit(&json!({
                                "ok": false,
                                "stage": "restore-destination-revalidation",
                                "restore_started": false,
                                "error": format!("restore destination failed final safety revalidation: {error:#}")
                            }))?;
                            return Ok(6);
                        }
                    };
                }
                let result = tools::run_with_logs(
                    &spec,
                    c.tools
                        .get(&spec.tool)
                        .context("backup tool not configured")?,
                    timeout_secs,
                    outputs.stdout_file.as_deref(),
                    outputs.stderr_file.as_deref(),
                )?;
                let success = result.success;
                emit(&result)?;
                if !success {
                    return Ok(6);
                }
            }
        }
        _ => bail!("unreachable command"),
    }
    Ok(0)
}

fn main() -> ExitCode {
    let cli = match Cli::try_parse() {
        Ok(cli) => cli,
        Err(error) => {
            if matches!(
                error.kind(),
                clap::error::ErrorKind::DisplayHelp | clap::error::ErrorKind::DisplayVersion
            ) {
                return if error.print().is_ok() {
                    ExitCode::SUCCESS
                } else {
                    ExitCode::from(2)
                };
            }
            let _ = writeln!(
                std::io::stderr().lock(),
                "{}",
                json!({
                    "ok":false, "kind":format!("{:?}", error.kind()), "error":error.to_string()
                })
            );
            return ExitCode::from(2);
        }
    };
    if let Err(e) = ctrlc::set_handler(|| {
        storageguard::CANCELLED.store(true, std::sync::atomic::Ordering::Relaxed)
    }) {
        let _ = writeln!(
            std::io::stderr().lock(),
            "{}",
            json!({"ok":false,"error":format!("cannot install cancellation handler: {e}")})
        );
        return ExitCode::from(2);
    }
    match run(cli) {
        Ok(code) => ExitCode::from(code),
        Err(e) => {
            let _ = writeln!(
                std::io::stderr().lock(),
                "{}",
                json!({"ok":false,"error":format!("{e:#}")})
            );
            ExitCode::from(2)
        }
    }
}
