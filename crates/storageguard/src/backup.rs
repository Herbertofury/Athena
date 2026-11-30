//! Reviewed CLI operations for the selected, pinned recovery backend.
//! Rustic is the default configured by the CLI. Restic is an explicit alternative;
//! this module never switches engines, prunes snapshots, or deletes source data.

use crate::{
    STATE_DIR,
    config::{Config, normalize, overlaps, within},
    fsutil::{SafeRoot, snapshot_std_file},
    tools::{CommandSpec, validate_log_paths},
};
use anyhow::{Context, Result, bail, ensure};
use std::{
    fs,
    path::{Path, PathBuf},
};

fn text(path: &Path) -> Result<String> {
    Ok(path
        .to_str()
        .context("backup paths must be UTF-8")?
        .to_owned())
}

fn snapshot_id(value: Option<&str>) -> Result<String> {
    let value = value.context("restore requires an exact full snapshot id")?;
    ensure!(
        value.len() == 64 && value.bytes().all(|b| b.is_ascii_hexdigit()),
        "snapshot must be a full 64-character hexadecimal id; moving selectors such as latest are forbidden"
    );
    Ok(value.to_owned())
}

fn restore_destination(
    config: &Config,
    value: Option<&Path>,
    output_paths: &[PathBuf],
) -> Result<PathBuf> {
    let dest = normalize(
        value.context("restore requires a destination")?,
        &config.dev_root,
    )?;
    ensure!(
        within(&dest, &config.dev_root) && dest != config.dev_root,
        "restore destination must be strictly inside the configured development root"
    );
    ensure!(
        !config
            .exclusions
            .iter()
            .chain(&config.deployment_targets)
            .chain(config.backup_root.iter())
            .any(|protected| overlaps(&dest, protected)),
        "restore destination overlaps a protected path"
    );
    ensure!(
        dest.components()
            .all(|c| !c.as_os_str().to_string_lossy().eq_ignore_ascii_case(".git")),
        "restore destination must not enter Git metadata"
    );
    ensure!(
        ![
            "credentials",
            "cache",
            "receipts",
            "quarantine",
            "operation.lock",
            "leases.json",
            "rustic-managed-profile.toml",
        ]
        .iter()
        .any(|name| overlaps(&dest, &config.state_dir().join(name))),
        "restore destination must not overlap controller state, credentials or backend configuration"
    );
    ensure!(
        !output_paths.iter().any(|path| overlaps(&dest, path)),
        "restore destination must not overlap its stdout or stderr output file"
    );
    match fs::symlink_metadata(&dest) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(e.into()),
        Ok(_) => bail!(
            "restore destination must be fresh and nonexistent; existing data is never overwritten"
        ),
    }
    Ok(dest)
}

fn rustic_level(value: &str) -> Result<Option<i8>> {
    if value == "auto" {
        return Ok(None);
    }
    let level = match value {
        "off" => 0,
        "fastest" => -1,
        "better" => 6,
        "max" => 22,
        _ => value
            .parse::<i8>()
            .context("Rustic compression must be auto, off, fastest, better, max, or -7..22")?,
    };
    ensure!(
        (-7..=22).contains(&level),
        "Rustic compression level must be -7..22"
    );
    Ok(Some(level))
}

/// Validate settings when a policy is written, not only after selecting an
/// operation. No backend switch or implicit repository reconfiguration occurs.
pub fn validate_compression(engine: &str, value: &str) -> Result<()> {
    match engine {
        "rustic" => {
            rustic_level(value)?;
        }
        "restic" => ensure!(
            matches!(value, "auto" | "off" | "fastest" | "better" | "max"),
            "Restic compression must be auto, off, fastest, better or max"
        ),
        _ => bail!("backup engine must be rustic or restic"),
    }
    Ok(())
}

/// Escape a literal root-relative path for Rustic's gitignore-compatible glob
/// syntax. Component iteration preserves a literal Unix backslash; replacing
/// every backslash with '/' would silently exclude a different directory.
fn rustic_exclude(path: &Path) -> Result<String> {
    let mut pattern = String::from("!/");
    for (index, component) in path.components().enumerate() {
        if index != 0 {
            pattern.push('/');
        }
        let name = component
            .as_os_str()
            .to_str()
            .context("non-UTF-8 disposable path")?;
        for ch in name.chars() {
            // ignore's gitignore parser trims trailing Unicode whitespace.
            // A backslash only protects its special ASCII-space case. Quote
            // whitespace as a single-alternative literal group: its final '}'
            // survives trimming, and its literal preserves complete UTF-8
            // sequences (unlike globset's byte-oriented character classes).
            if ch.is_whitespace() {
                pattern.push('{');
                pattern.push(ch);
                pattern.push('}');
                continue;
            }
            if matches!(ch, '\\' | '*' | '?' | '[' | ']' | '{' | '}' | '!' | '#') {
                pattern.push('\\');
            }
            pattern.push(ch);
        }
    }
    Ok(pattern)
}

fn rustic_glob_flag() -> String {
    if cfg!(windows) { "--iglob" } else { "--glob" }.into()
}

fn restic_exclude_flag() -> String {
    if cfg!(windows) {
        "--iexclude"
    } else {
        "--exclude"
    }
    .into()
}

/// Restic uses Go filepath.Match on complete absolute path components. Character
/// classes quote metacharacters on both Windows (where '\\' is a separator)
/// and Unix. Escaping only the disposable suffix would still leak state when
/// the development root itself contains a bracket or wildcard.
fn restic_exclude(path: &Path) -> Result<String> {
    let mut pattern = String::new();
    for ch in text(path)?.chars() {
        match ch {
            '[' => pattern.push_str("[[]"),
            '*' => pattern.push_str("[*]"),
            '?' => pattern.push_str("[?]"),
            '\\' if cfg!(unix) => pattern.push_str("\\\\"),
            _ => pattern.push(ch),
        }
    }
    Ok(pattern)
}

/// Build an inspectable argument vector without executing a shell or reading
/// password contents. The shared runner verifies the executable SHA-256 before
/// process creation; callers must hold the project operation lock for execution.
pub fn build_command(
    config: &Config,
    action: &str,
    snapshot: Option<&str>,
    destination: Option<&Path>,
) -> Result<CommandSpec> {
    build_command_inner(config, action, snapshot, destination, None, &[])
}

/// Include the actual local policy file in the backup exclusions, even when it
/// has a custom filename. Relative policy names are relative to the caller's
/// working directory, exactly as they are when the CLI loads `--config`.
/// The original builder remains available for callers using the default policy
/// location or constructing a configuration directly without a persisted file.
pub fn build_command_with_policy(
    config: &Config,
    action: &str,
    snapshot: Option<&str>,
    destination: Option<&Path>,
    policy_path: &Path,
) -> Result<CommandSpec> {
    build_command_with_outputs(
        config,
        action,
        snapshot,
        destination,
        policy_path,
        None,
        None,
    )
}

/// Validate all explicit output destinations before execution. Backup creation
/// omits its own live output files; restoration cannot share a destination with
/// a file the runner must create before launching the backend.
pub fn build_command_with_outputs(
    config: &Config,
    action: &str,
    snapshot: Option<&str>,
    destination: Option<&Path>,
    policy_path: &Path,
    stdout_path: Option<&Path>,
    stderr_path: Option<&Path>,
) -> Result<CommandSpec> {
    let policy_path = normalize(policy_path, &std::env::current_dir()?)?;
    let (parent, leaf) = SafeRoot::open_parent(&policy_path)?;
    let file = parent.read_regular_file(&leaf)?;
    ensure!(
        snapshot_std_file(&file)?.nlink == 1,
        "policy file must have exactly one hard link; an alias could expose local configuration in backed-up source"
    );
    let output_paths = validate_log_paths(&config.dev_root, stdout_path, stderr_path)?;
    build_command_inner(
        config,
        action,
        snapshot,
        destination,
        Some(&policy_path),
        &output_paths,
    )
}

fn build_command_inner(
    config: &Config,
    action: &str,
    snapshot: Option<&str>,
    destination: Option<&Path>,
    policy_path: Option<&Path>,
    output_paths: &[PathBuf],
) -> Result<CommandSpec> {
    config.validate()?;
    let settings = config
        .backup
        .as_ref()
        .context("configure a backup engine and password file first")?;
    let root = config
        .backup_root
        .as_ref()
        .context("configure one backup root first")?;
    let password = normalize(&settings.password_file, &config.dev_root)?;
    let (password_parent, password_leaf) = SafeRoot::open_parent(&password)?;
    let password_handle = password_parent.read_regular_file(&password_leaf)?;
    let password_metadata = snapshot_std_file(&password_handle)?;
    ensure!(password_metadata.len > 0, "password file must not be empty");
    ensure!(
        password_metadata.nlink == 1,
        "password file must have exactly one hard link; a linked alias could expose credentials in backed-up source"
    );
    validate_compression(&settings.engine, &settings.compression)?;
    let binding = config
        .tools
        .get(&settings.engine)
        .context("bind the selected backup executable first")?;
    let cache = config.state_dir().join("cache").join(&settings.engine);
    normalize(&cache, &config.dev_root)?;
    let action = match action {
        "backup" => "create",
        "list" => "snapshots",
        "retention-plan" => "retention-preview",
        a => a,
    };
    ensure!(
        action == "restore" || (snapshot.is_none() && destination.is_none()),
        "snapshot and destination are only accepted for restore"
    );
    let mut args = vec![
        if settings.engine == "restic" {
            "--repo".into()
        } else {
            "--repository".into()
        },
        text(root)?,
        "--password-file".into(),
        text(&password)?,
        "--cache-dir".into(),
        text(&cache)?,
    ];
    match settings.engine.as_str() {
        "rustic" => {
            // A deliberately absent absolute profile avoids loading user/system
            // profiles containing implicit sources, hooks, telemetry or pruning.
            let profile = config.state_dir().join("rustic-managed-profile");
            match fs::symlink_metadata(profile.with_extension("toml")) {
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => return Err(error).context("checking reserved Rustic profile"),
                Ok(_) => bail!(
                    "reserved Rustic profile must be absent; implicit profile hooks are not allowed"
                ),
            }
            args.extend([
                "--use-profile".into(),
                text(&profile)?,
                "--no-progress".into(),
            ]);
            let compression = rustic_level(&settings.compression)?;
            match action {
                "init" => {
                    args.extend(["init".into(), "--set-version".into(), "2".into()]);
                    if let Some(level) = compression {
                        args.push(format!("--set-compression={level}"));
                    }
                }
                "configure" => {
                    let level = compression.context("configure requires an explicit compression preset or numeric level; auto preserves the existing repository setting")?;
                    args.extend(["config".into(), format!("--set-compression={level}")]);
                }
                "create" => {
                    args.extend([
                        "backup".into(),
                        "--json".into(),
                        "--one-file-system".into(),
                        format!("--label={}", config.project),
                        rustic_glob_flag(),
                        format!("!/{STATE_DIR}"),
                        rustic_glob_flag(),
                        "!/.storageguard.json".into(),
                    ]);
                    for excluded in policy_path
                        .into_iter()
                        .chain(output_paths.iter().map(PathBuf::as_path))
                        .filter(|path| within(path, &config.dev_root))
                    {
                        // within() compares Windows components case-insensitively;
                        // strip_prefix() would reject a valid case alias.
                        let relative: PathBuf = excluded
                            .components()
                            .skip(config.dev_root.components().count())
                            .collect();
                        args.extend([rustic_glob_flag(), rustic_exclude(&relative)?]);
                    }
                    // Only explicitly disposable output roots are omitted.
                    // Cleanup exclusions remain eligible for recovery.
                    for output in &config.disposable_roots {
                        if config
                            .exclusions
                            .iter()
                            .chain(&config.deployment_targets)
                            .any(|p| overlaps(output, p))
                        {
                            continue;
                        }
                        let relative = output.strip_prefix(&config.dev_root)?;
                        args.extend([rustic_glob_flag(), rustic_exclude(relative)?]);
                    }
                    // The explicit cwd is the canonical dev root. Relative
                    // source makes anchored exclusion globs and restored paths
                    // portable across Windows/Linux and machine root changes.
                    args.extend(["--".into(), ".".into()]);
                }
                "snapshots" => args.extend(["snapshots".into(), "--json".into()]),
                "check" => args.extend(["check".into(), "--read-data".into()]),
                "restore" => args.extend([
                    "restore".into(),
                    snapshot_id(snapshot)?,
                    text(&restore_destination(config, destination, output_paths)?)?,
                ]),
                "retention-preview" => args.extend([
                    "--dry-run".into(),
                    "forget".into(),
                    "--json".into(),
                    "--keep-last".into(),
                    config.keep_last.to_string(),
                ]),
                _ => bail!(
                    "unsupported backup action; use init, create, snapshots, check, restore or retention-preview"
                ),
            }
        }
        "restic" => {
            args.push("--json".into());
            match action {
                "init" => args.extend(["init".into(), "--repository-version".into(), "2".into()]),
                "create" => {
                    args.extend([
                        "backup".into(),
                        "--compression".into(),
                        settings.compression.clone(),
                        "--one-file-system".into(),
                        restic_exclude_flag(),
                        restic_exclude(&config.state_dir())?,
                        restic_exclude_flag(),
                        restic_exclude(&config.dev_root.join(".storageguard.json"))?,
                    ]);
                    for excluded in policy_path
                        .into_iter()
                        .chain(output_paths.iter().map(PathBuf::as_path))
                        .filter(|path| within(path, &config.dev_root))
                    {
                        args.extend([restic_exclude_flag(), restic_exclude(excluded)?]);
                    }
                    for output in &config.disposable_roots {
                        if config
                            .exclusions
                            .iter()
                            .chain(&config.deployment_targets)
                            .any(|p| overlaps(output, p))
                        {
                            continue;
                        }
                        args.extend([restic_exclude_flag(), restic_exclude(output)?]);
                    }
                    args.extend(["--".into(), text(&config.dev_root)?]);
                }
                "snapshots" => args.push("snapshots".into()),
                "check" => args.extend(["check".into(), "--read-data".into()]),
                "restore" => args.extend([
                    "restore".into(),
                    snapshot_id(snapshot)?,
                    "--target".into(),
                    text(&restore_destination(config, destination, output_paths)?)?,
                    "--verify".into(),
                ]),
                "retention-preview" => args.extend([
                    "forget".into(),
                    "--dry-run".into(),
                    "--keep-last".into(),
                    config.keep_last.to_string(),
                ]),
                _ => bail!(
                    "unsupported backup action; use init, create, snapshots, check, restore or retention-preview"
                ),
            }
        }
        _ => bail!("backend is researched but not implemented; choose rustic or restic explicitly"),
    }
    Ok(CommandSpec {
        tool: settings.engine.clone(),
        executable: binding.executable.clone(),
        invoked_as: binding.invoked_as.clone(),
        args,
        cwd: config.dev_root.clone(),
    })
}
