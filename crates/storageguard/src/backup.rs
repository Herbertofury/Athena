//! Reviewed CLI operations for the selected, pinned recovery backend.
//! Rustic is the default configured by the CLI. Restic is an explicit alternative;
//! this module never switches engines, prunes snapshots, or deletes source data.

use crate::{
    STATE_DIR,
    config::{Config, normalize, overlaps, within},
    tools::CommandSpec,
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

fn restore_destination(config: &Config, value: Option<&Path>) -> Result<PathBuf> {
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
        !within(&dest, &config.state_dir().join("credentials")),
        "restore destination must not enter credentials"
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

/// Build an inspectable argument vector without executing a shell or reading
/// password contents. The shared runner verifies the executable SHA-256 before
/// process creation; callers must hold the project operation lock for execution.
pub fn build_command(
    config: &Config,
    action: &str,
    snapshot: Option<&str>,
    destination: Option<&Path>,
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
    ensure!(
        password.is_file(),
        "password file must exist and be a regular file"
    );
    ensure!(
        fs::metadata(&password)?.len() > 0,
        "password file must not be empty"
    );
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
            ensure!(
                !profile.with_extension("toml").try_exists()?,
                "reserved Rustic profile must be absent; implicit profile hooks are not allowed"
            );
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
                        "--label".into(),
                        config.project.clone(),
                        "--glob".into(),
                        format!("!{STATE_DIR}"),
                        "--glob".into(),
                        "!.storageguard.json".into(),
                    ]);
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
                        let pattern = relative
                            .to_str()
                            .context("non-UTF-8 disposable path")?
                            .replace('\\', "/");
                        ensure!(
                            !pattern.contains(['*', '?', '[', ']', '{', '}', '!']),
                            "disposable backup path contains glob metacharacters"
                        );
                        args.extend(["--glob".into(), format!("!/{pattern}")]);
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
                    text(&restore_destination(config, destination)?)?,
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
            ensure!(
                matches!(
                    settings.compression.as_str(),
                    "auto" | "off" | "fastest" | "better" | "max"
                ),
                "Restic compression must be auto, off, fastest, better or max"
            );
            args.push("--json".into());
            match action {
                "init" => args.extend(["init".into(), "--repository-version".into(), "2".into()]),
                "create" => {
                    args.extend([
                        "backup".into(),
                        "--compression".into(),
                        settings.compression.clone(),
                        "--one-file-system".into(),
                        "--exclude".into(),
                        text(&config.state_dir())?,
                        "--exclude".into(),
                        text(&config.dev_root.join(".storageguard.json"))?,
                    ]);
                    for output in &config.disposable_roots {
                        if config
                            .exclusions
                            .iter()
                            .chain(&config.deployment_targets)
                            .any(|p| overlaps(output, p))
                        {
                            continue;
                        }
                        ensure!(
                            !text(output)?.contains(['*', '?', '[', ']', '{', '}', '!']),
                            "disposable backup path contains glob metacharacters"
                        );
                        args.extend(["--exclude".into(), text(output)?]);
                    }
                    args.extend(["--".into(), text(&config.dev_root)?]);
                }
                "snapshots" => args.push("snapshots".into()),
                "check" => args.extend(["check".into(), "--read-data".into()]),
                "restore" => args.extend([
                    "restore".into(),
                    snapshot_id(snapshot)?,
                    "--target".into(),
                    text(&restore_destination(config, destination)?)?,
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
        args,
        cwd: config.dev_root.clone(),
    })
}
