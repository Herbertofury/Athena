//! Explicit, optional CLI adapters and a bounded process runner.
//!
//! Builders expose reviewed operations. The runner is shared with the backup
//! adapter; it never interprets arguments as a shell command or logs secrets
//! supplied through environment variables.

use crate::config::{Config, ToolBinding};
use crate::fsutil::{SafeRoot, Snapshot, snapshot_std_file};
use anyhow::{Context, Result, bail, ensure};
use cap_fs_ext::{FollowSymlinks, OpenOptionsFollowExt};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Component, Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::thread;
use std::time::{Duration, Instant};

/// Capture at most this many bytes per stream, while draining excess output.
pub const OUTPUT_LIMIT: usize = 256 * 1024;
const POLL_INTERVAL: Duration = Duration::from_millis(20);

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CommandSpec {
    pub tool: String,
    #[serde(with = "crate::native_path")]
    pub executable: PathBuf,
    #[serde(
        default,
        with = "crate::native_path::option",
        skip_serializing_if = "Option::is_none"
    )]
    pub invoked_as: Option<PathBuf>,
    pub args: Vec<String>,
    #[serde(with = "crate::native_path")]
    pub cwd: PathBuf,
}

#[derive(Debug, Clone, Serialize)]
pub struct ToolInfo {
    pub reviewed_on: &'static str,
    pub id: &'static str,
    pub name: &'static str,
    pub checked_release: &'static str,
    pub license: &'static str,
    pub tier: &'static str,
    pub documentation: &'static str,
    pub releases: &'static str,
    pub probe_args: &'static [&'static str],
    pub inspection_recipe: Option<&'static str>,
    pub output: &'static str,
    pub limitations: &'static str,
}

/// A catalog entry is research metadata, not a claim that a tool is installed.
pub fn catalog() -> Vec<ToolInfo> {
    vec![
        ToolInfo {
            reviewed_on: "2026-11-29",
            id: "git",
            name: "Git",
            checked_release: "use project-compatible installed version",
            license: "GPL-2.0-only",
            tier: "baseline-worktree-inventory",
            documentation: "https://git-scm.com/docs/git-worktree",
            releases: "https://git-scm.com/downloads",
            probe_args: &["--version"],
            inspection_recipe: Some("git -C ROOT worktree list --porcelain -z"),
            output: "NUL-delimited porcelain; preserved verbatim inside JSON envelope",
            limitations: "Inventory only. Never force-remove worktrees or rewrite history through this adapter.",
        },
        ToolInfo {
            reviewed_on: "2026-11-29",
            id: "rustic",
            name: "Rustic",
            checked_release: "0.12.0",
            license: "MIT OR Apache-2.0",
            tier: "default-backup-backend",
            documentation: "https://rustic.cli.rs/",
            releases: "https://github.com/rustic-rs/rustic/releases",
            probe_args: &["--version"],
            inspection_recipe: None,
            output: "backup command-specific",
            limitations: "Use the dedicated backup adapter. Choose compression from measured restore-correct workloads; no implicit prune or backend migration.",
        },
        ToolInfo {
            reviewed_on: "2026-11-29",
            id: "restic",
            name: "Restic",
            checked_release: "probe installed version; see BACKUP-RESEARCH.md",
            license: "BSD-2-Clause",
            tier: "optional-backup-comparison",
            documentation: "https://restic.readthedocs.io/",
            releases: "https://github.com/restic/restic/releases",
            probe_args: &["version"],
            inspection_recipe: None,
            output: "backup command-specific",
            limitations: "Alternative only when chosen and validated. A repository check is not proof of a successful real restore.",
        },
        ToolInfo {
            reviewed_on: "2026-11-29",
            id: "kopia",
            name: "Kopia",
            checked_release: "probe installed version; see BACKUP-RESEARCH.md",
            license: "Apache-2.0",
            tier: "optional-backup-comparison",
            documentation: "https://kopia.io/docs/reference/command-line/",
            releases: "https://github.com/kopia/kopia/releases",
            probe_args: &["--version"],
            inspection_recipe: None,
            output: "command-specific JSON available upstream",
            limitations: "CLI-capable alternative; no repository writes or generic audit recipe in this adapter.",
        },
        ToolInfo {
            reviewed_on: "2026-11-29",
            id: "zpaqfranz",
            name: "ZPAQFranz",
            checked_release: "65.24 (JSONL protocol available since 65.21)",
            license: "MIT (verify bundled-component notices)",
            tier: "optional-cold-archive-comparison",
            documentation: "https://github.com/fcorbelli/zpaqfranz",
            releases: "https://github.com/fcorbelli/zpaqfranz/releases",
            probe_args: &["version"],
            inspection_recipe: None,
            output: "text by default; -json offers JSONL protocol 1 with final ev=end and rc",
            limitations: "Version probe supported; archive operations require an explicit reviewed workflow. JSONL consumers must require the final end record and return code. Not another default local backup repository.",
        },
        ToolInfo {
            reviewed_on: "2026-11-29",
            id: "worktrunk",
            name: "Worktrunk",
            checked_release: "0.83.0",
            license: "MIT OR Apache-2.0",
            tier: "optional-worktree-inspection",
            documentation: "https://worktrunk.dev/list/",
            releases: "https://github.com/max-sixty/worktrunk/releases/tag/v0.83.0",
            probe_args: &["--version"],
            inspection_recipe: Some("git-wt -C ROOT list --format=json"),
            output: "JSON; schema varies by version/configuration",
            limitations: "On Windows bind git-wt.exe, not Windows Terminal wt.exe. Creation defaults to sibling roots unless configured; creation/removal/hooks are not invoked.",
        },
        ToolInfo {
            reviewed_on: "2026-11-29",
            id: "agentdisk",
            name: "Agentdisk",
            checked_release: "0.3.1",
            license: "MIT OR Apache-2.0",
            tier: "optional-audit-only",
            documentation: "https://github.com/laaielichter/Agentdisk",
            releases: "https://github.com/laaielichter/Agentdisk/releases/tag/v0.3.1",
            probe_args: &["--version"],
            inspection_recipe: Some("agentdisk scan -p ROOT --json"),
            output: "JSON",
            limitations: "Upstream apply/purge require a person at a terminal; StorageGuard does not bypass that gate. Its agent-data scan may inspect configured locations outside ROOT.",
        },
        ToolInfo {
            reviewed_on: "2026-11-29",
            id: "kondo",
            name: "Kondo",
            checked_release: "0.9",
            license: "MIT",
            tier: "optional-dry-run-only",
            documentation: "https://github.com/tbillington/kondo",
            releases: "https://github.com/tbillington/kondo/releases/tag/v0.9",
            probe_args: &["--help"],
            inspection_recipe: Some("kondo --dry-run --same-filesystem ROOT"),
            output: "text; no structured schema",
            limitations: "Version 0.9 has no --version flag. Identify the pinned executable separately. Never use --all, --default or --follow-symlinks.",
        },
        ToolInfo {
            reviewed_on: "2026-11-29",
            id: "czkawka",
            name: "Czkawka CLI",
            checked_release: "12.0.2",
            license: "MIT",
            tier: "optional-duplicate-report",
            documentation: "https://github.com/qarmin/czkawka/blob/12.0.2/instructions/Instruction_CLI.md",
            releases: "https://github.com/qarmin/czkawka/releases/tag/12.0.2",
            probe_args: &["--version"],
            inspection_recipe: Some("czkawka_cli dup -d ROOT -D NONE -Q"),
            output: "text; upstream can write JSON when an explicit report path is supplied",
            limitations: "Generic audit reports to stdout without writing a result file. Duplicate candidates do not authorize deletion. Windows binary may be named windows_czkawka_cli.exe. Upstream may maintain its own scan cache.",
        },
        ToolInfo {
            reviewed_on: "2026-11-29",
            id: "dust",
            name: "Dust",
            checked_release: "1.2.8",
            license: "Apache-2.0",
            tier: "optional-usage-report",
            documentation: "https://github.com/bootandy/dust/blob/v1.2.8/README.md",
            releases: "https://github.com/bootandy/dust/releases/tag/v1.2.8",
            probe_args: &["--version"],
            inspection_recipe: Some("dust -j -x -P ROOT"),
            output: "JSON",
            limitations: "Windows MSVC builds require VCRUNTIME140.dll. Usage estimates are not proof of reclaimable bytes; external configuration can affect traversal.",
        },
        ToolInfo {
            reviewed_on: "2026-11-29",
            id: "git-sizer",
            name: "git-sizer",
            checked_release: "1.6.0",
            license: "MIT",
            tier: "optional-git-history-audit",
            documentation: "https://github.com/github/git-sizer",
            releases: "https://github.com/github/git-sizer/releases/tag/v1.6.0",
            probe_args: &["--version"],
            inspection_recipe: Some("git-sizer --json --json-version=2 (cwd ROOT)"),
            output: "JSON schema 2",
            limitations: "Requires Git in PATH. Can be expensive on a large object database; never rewrites history.",
        },
        ToolInfo {
            reviewed_on: "2026-11-29",
            id: "sccache",
            name: "sccache",
            checked_release: "0.20.1",
            license: "Apache-2.0",
            tier: "optional-compiler-cache-inspection",
            documentation: "https://github.com/mozilla/sccache/blob/v0.20.1/docs/Configuration.md",
            releases: "https://github.com/mozilla/sccache/releases/tag/v0.20.1",
            probe_args: &["--version"],
            inspection_recipe: Some("sccache --show-stats --stats-format=json"),
            output: "JSON",
            limitations: "Version 0.20.1 returns empty statistics if no daemon is running; normal compilation can start a daemon. Configure a finite idle timeout and bounded cache separately.",
        },
        ToolInfo {
            reviewed_on: "2026-11-29",
            id: "pnpm",
            name: "pnpm",
            checked_release: "use project-required version",
            license: "MIT",
            tier: "optional-ecosystem-cache-inspection",
            documentation: "https://pnpm.io/cli/store",
            releases: "https://github.com/pnpm/pnpm/releases",
            probe_args: &["--version"],
            inspection_recipe: Some("pnpm store path"),
            output: "path string",
            limitations: "On Windows bind the native standalone pnpm.exe; .cmd/.bat wrappers are rejected. Same-filesystem storage preserves hardlink benefits. No implicit prune.",
        },
        ToolInfo {
            reviewed_on: "2026-11-29",
            id: "uv",
            name: "uv",
            checked_release: "use project-required version",
            license: "MIT OR Apache-2.0",
            tier: "optional-ecosystem-cache-inspection",
            documentation: "https://docs.astral.sh/uv/concepts/cache/",
            releases: "https://github.com/astral-sh/uv/releases",
            probe_args: &["--version"],
            inspection_recipe: Some("uv cache dir"),
            output: "path string",
            limitations: "Keep cache on the same filesystem as environments for linking efficiency. No direct cache-file deletion or implicit prune.",
        },
        ToolInfo {
            reviewed_on: "2026-11-29",
            id: "cargo",
            name: "Cargo",
            checked_release: "use project toolchain",
            license: "MIT OR Apache-2.0",
            tier: "optional-rust-workspace-inspection",
            documentation: "https://doc.rust-lang.org/cargo/commands/cargo-metadata.html",
            releases: "https://releases.rs/",
            probe_args: &["--version"],
            inspection_recipe: Some(
                "cargo metadata --format-version 1 --no-deps --locked --offline",
            ),
            output: "JSON format version 1",
            limitations: "Offline/locked metadata may fail for missing dependencies. No downloads or lockfile replacement are requested. Inspect actual target_directory rather than guessing.",
        },
        ToolInfo {
            reviewed_on: "2026-11-29",
            id: "hyperfine",
            name: "Hyperfine",
            checked_release: "2.0.0",
            license: "MIT OR Apache-2.0",
            tier: "optional-benchmark-tool",
            documentation: "https://github.com/sharkdp/hyperfine",
            releases: "https://github.com/sharkdp/hyperfine/releases/tag/v2.0.0",
            probe_args: &["--version"],
            inspection_recipe: None,
            output: "JSON schema 2 via --export-json",
            limitations: "Benchmarking executes supplied commands repeatedly. No generic automatic benchmark recipe; use reviewed fixtures. Version 2 defaults to direct execution; setup/cleanup hooks still use a shell.",
        },
        ToolInfo {
            reviewed_on: "2026-11-29",
            id: "dua",
            name: "dua",
            checked_release: "3.0.3",
            license: "MIT",
            tier: "optional-usage-alternative",
            documentation: "https://github.com/Byron/dua-cli",
            releases: "https://github.com/Byron/dua-cli/releases/tag/v3.0.3",
            probe_args: &["--version"],
            inspection_recipe: Some("dua aggregate --format bytes --stay-on-filesystem ROOT"),
            output: "text",
            limitations: "No JSON aggregate output in checked release. Interactive cleanup is not invoked. Windows source build requires nightly; official binaries exist.",
        },
        ToolInfo {
            reviewed_on: "2026-11-29",
            id: "diskus",
            name: "Diskus",
            checked_release: "0.9.0",
            license: "MIT OR Apache-2.0",
            tier: "evaluated-not-reclaim-authority",
            documentation: "https://github.com/sharkdp/diskus#windows-caveats",
            releases: "https://github.com/sharkdp/diskus/releases/tag/v0.9.0",
            probe_args: &["--version"],
            inspection_recipe: None,
            output: "text",
            limitations: "Upstream documents double-counting Windows hardlinks/junctions. Excluded as an authoritative Windows space estimator.",
        },
    ]
}

fn configured<'a>(config: &'a Config, id: &str) -> Result<&'a ToolBinding> {
    ensure!(
        catalog().iter().any(|tool| tool.id == id),
        "unknown tool {id:?}; use tools list"
    );
    config.tools.get(id).with_context(|| {
        format!("tool {id:?} is not bound; bind a reviewed executable and its SHA-256 first")
    })
}

fn spec(config: &Config, id: &str, args: Vec<String>) -> Result<CommandSpec> {
    let binding = configured(config, id)?;
    Ok(CommandSpec {
        tool: id.to_owned(),
        executable: binding.executable.clone(),
        invoked_as: binding.invoked_as.clone(),
        args,
        cwd: config.dev_root.clone(),
    })
}

pub fn probe(config: &Config, id: &str) -> Result<CommandSpec> {
    let info = catalog()
        .into_iter()
        .find(|tool| tool.id == id)
        .with_context(|| format!("unknown tool {id:?}; use tools list"))?;
    ensure!(
        !info.probe_args.is_empty(),
        "{id} has no reviewed probe recipe; see {}",
        info.documentation
    );
    spec(
        config,
        id,
        info.probe_args
            .iter()
            .map(|value| (*value).to_owned())
            .collect(),
    )
}

/// Construct an inspection command. There is deliberately no arbitrary argument
/// passthrough and no deletion/cache-prune recipe.
pub fn audit(config: &Config, id: &str) -> Result<CommandSpec> {
    let root = config
        .dev_root
        .to_str()
        .context("external CLI adapters require a UTF-8 development path")?;
    let args: Vec<&str> = match id {
        "git" => vec!["-C", root, "worktree", "list", "--porcelain", "-z"],
        "worktrunk" => vec!["-C", root, "list", "--format=json"],
        "agentdisk" => vec!["scan", "-p", root, "--json"],
        "kondo" => vec!["--dry-run", "--same-filesystem", root],
        // Report only. Do not infer a file destination or create external scan
        // result files just to make the adapter appear to have JSON stdout.
        "czkawka" => vec!["dup", "-d", root, "-D", "NONE", "-Q"],
        "dust" => vec!["-j", "-x", "-P", root],
        "git-sizer" => vec!["--json", "--json-version=2"],
        "sccache" => vec!["--show-stats", "--stats-format=json"],
        "pnpm" => vec!["store", "path"],
        "uv" => vec!["cache", "dir"],
        "cargo" => vec![
            "metadata",
            "--format-version",
            "1",
            "--no-deps",
            "--locked",
            "--offline",
        ],
        "dua" => vec![
            "aggregate",
            "--format",
            "bytes",
            "--stay-on-filesystem",
            root,
        ],
        "rustic" | "restic" => {
            bail!("{id} requires the dedicated backup command and configured recovery repository")
        }
        "kopia" | "zpaqfranz" | "hyperfine" | "diskus" => {
            bail!("{id} has no generic audit recipe; see tools list for supported scope")
        }
        _ => bail!("unknown tool {id:?}; use tools list"),
    };
    spec(config, id, args.into_iter().map(str::to_owned).collect())
}

/// Verify the exact executable chosen by local policy. This is provenance
/// checking, not a sandbox or verification of an executable's dependencies.
pub fn verify_binding(binding: &ToolBinding) -> Result<()> {
    VerifiedExecutable::open(binding).map(|_| ())
}

/// Retain the verified file through process creation. Linux executes through
/// the held descriptor, so exchanging the pathname cannot substitute another
/// executable; Windows refuses write/delete sharing until the process exits.
/// Executables and their interpreters/dependencies are still trusted code.
struct VerifiedExecutable {
    file: File,
    snapshot: Snapshot,
    #[cfg(target_os = "linux")]
    script: bool,
}

impl VerifiedExecutable {
    fn open(binding: &ToolBinding) -> Result<Self> {
        ensure!(
            binding.executable.is_absolute(),
            "tool executable must be an absolute path"
        );
        ensure!(
            binding.sha256.len() == 64 && binding.sha256.bytes().all(|b| b.is_ascii_hexdigit()),
            "tool SHA-256 must contain exactly 64 hexadecimal characters"
        );
        #[cfg(windows)]
        {
            let extension = binding
                .executable
                .extension()
                .and_then(|value| value.to_str())
                .unwrap_or_default();
            ensure!(
                extension.eq_ignore_ascii_case("exe"),
                "Windows tools must be native .exe files; .cmd/.bat shell wrappers are unsupported (use standalone pnpm.exe)"
            );
        }
        let (parent, leaf) = SafeRoot::open_parent(&binding.executable)?;
        let mut file = parent.read_regular_file(&leaf).with_context(|| {
            format!(
                "cannot open tool executable {}",
                binding.executable.display()
            )
        })?;
        #[cfg(windows)]
        {
            use cap_std::fs::OpenOptionsExt;
            let expected = snapshot_std_file(&file)?;
            let mut options = cap_std::fs::OpenOptions::new();
            options
                .read(true)
                .follow(FollowSymlinks::No)
                .share_mode(windows_sys::Win32::Storage::FileSystem::FILE_SHARE_READ);
            file = parent
                .open_dir(Path::new(""))?
                .open_with(&leaf, &options)?
                .into_std();
            ensure!(
                snapshot_std_file(&file)? == expected,
                "tool executable changed while pinning"
            );
        }
        #[cfg(unix)]
        file.try_lock_shared()
            .context("tool executable has an active writer lock")?;
        let before = snapshot_std_file(&file)?;
        let mut digest = Sha256::new();
        let mut buffer = [0_u8; 64 * 1024];
        let mut total = 0_u64;
        #[cfg(target_os = "linux")]
        let mut header = Vec::with_capacity(2);
        loop {
            ensure!(!crate::cancelled(), "tool verification cancelled");
            let count = file
                .read(&mut buffer)
                .context("cannot read tool executable for SHA-256")?;
            if count == 0 {
                break;
            }
            total = total
                .checked_add(count as u64)
                .context("tool executable size overflow")?;
            ensure!(total <= before.len, "tool executable grew while hashing");
            #[cfg(target_os = "linux")]
            header.extend_from_slice(&buffer[..count.min(2 - header.len())]);
            digest.update(&buffer[..count]);
        }
        let after = snapshot_std_file(&file)?;
        ensure!(
            before == after && total == before.len,
            "tool executable changed while hashing; bind and review it again"
        );
        let actual = hex::encode(digest.finalize());
        ensure!(
            actual.eq_ignore_ascii_case(&binding.sha256),
            "tool executable SHA-256 mismatch; expected {}, found {actual}; review and explicitly rebind the tool",
            binding.sha256
        );
        Ok(Self {
            file,
            snapshot: after,
            #[cfg(target_os = "linux")]
            script: header == b"#!",
        })
    }

    fn command(&self, binding: &ToolBinding) -> Result<Command> {
        ensure!(
            snapshot_std_file(&self.file)? == self.snapshot,
            "tool executable changed after verification"
        );
        #[cfg(target_os = "linux")]
        {
            use std::os::fd::AsRawFd;
            use std::os::unix::process::CommandExt;
            if self.script {
                // The kernel substitutes the script's filename into the
                // interpreter argv, so /proc/self/fd would change $0 and break
                // location-relative wrappers. Preserve that supported behavior;
                // scripts require the documented cooperative-writer precondition.
                let (parent, leaf) = SafeRoot::open_parent(&binding.executable)?;
                ensure!(
                    parent.inspect(&leaf, false)? == self.snapshot,
                    "script pathname changed after verification"
                );
                let mut command = Command::new(&binding.executable);
                command.arg0(binding.invoked_as.as_deref().unwrap_or(&binding.executable));
                return Ok(command);
            }
            let fd = self.file.as_raw_fd();
            let mut command = Command::new(format!("/proc/self/fd/{fd}"));
            command.arg0(binding.invoked_as.as_deref().unwrap_or(&binding.executable));
            Ok(command)
        }
        #[cfg(not(target_os = "linux"))]
        Ok(Command::new(&binding.executable))
    }
}

#[derive(Debug, Serialize, Deserialize)]
pub struct CommandResult {
    pub tool: String,
    #[serde(with = "crate::native_path")]
    pub executable: PathBuf,
    #[serde(
        default,
        with = "crate::native_path::option",
        skip_serializing_if = "Option::is_none"
    )]
    pub invoked_as: Option<PathBuf>,
    pub exit_code: Option<i32>,
    /// The child exited zero before timeout, regardless of capture completeness.
    pub command_succeeded: bool,
    /// The child succeeded and its complete output was captured without loss.
    pub success: bool,
    pub timed_out: bool,
    pub cancelled: bool,
    pub elapsed_ms: u128,
    pub stdout: String,
    pub stderr: String,
    pub stdout_bytes: u64,
    pub stderr_bytes: u64,
    pub stdout_truncated: bool,
    pub stderr_truncated: bool,
    pub stdout_lossy_utf8: bool,
    pub stderr_lossy_utf8: bool,
    #[serde(default, with = "crate::native_path::option")]
    pub stdout_file: Option<PathBuf>,
    #[serde(default, with = "crate::native_path::option")]
    pub stderr_file: Option<PathBuf>,
    pub stdout_file_complete: bool,
    pub stderr_file_complete: bool,
    pub output_incomplete: bool,
    pub capture_errors: Vec<String>,
    pub output_limit_per_stream: usize,
}

#[derive(Default)]
struct Capture {
    data: Vec<u8>,
    total: u64,
    incomplete: bool,
    error: Option<String>,
    file: Option<PathBuf>,
    file_complete: bool,
}

impl Capture {
    fn new(log: &Option<RawLog>) -> Self {
        Self {
            file: log.as_ref().map(|log| log.target.path.clone()),
            ..Self::default()
        }
    }

    fn record_error(&mut self, error: String) {
        match &mut self.error {
            Some(previous) => {
                previous.push_str("; ");
                previous.push_str(&error);
            }
            None => self.error = Some(error),
        }
    }

    fn push(&mut self, bytes: &[u8], log: &mut Option<RawLog>) {
        self.total = self.total.saturating_add(bytes.len() as u64);
        let remaining = OUTPUT_LIMIT.saturating_sub(self.data.len());
        self.data
            .extend_from_slice(&bytes[..remaining.min(bytes.len())]);
        if let Some(log) = log
            && !log.failed
        {
            if let Err(error) = log.file.write_all(bytes) {
                log.failed = true;
                self.record_error(format!("raw output file write failed: {error}"));
            } else {
                log.digest.update(bytes);
                log.written += bytes.len() as u64;
            }
        }
    }

    fn finish(mut self, log: Option<RawLog>) -> Self {
        if let Some(log) = log {
            match log.finish(!self.incomplete) {
                Ok(complete) => self.file_complete = complete,
                Err(error) => self.record_error(format!("raw output file: {error:#}")),
            }
        }
        self
    }
}

/// A new, explicitly requested destination confined to an existing development
/// directory. Keep directory handles until capture ends; never reopen a leaf
/// through an ambient path for writing.
struct LogTarget {
    path: PathBuf,
    relative: PathBuf,
    root: SafeRoot,
    parent: cap_std::fs::Dir,
}

impl LogTarget {
    fn prepare(cwd: &Path, requested: &Path) -> Result<Self> {
        let cwd = crate::config::normalize(cwd, cwd)?;
        let root = SafeRoot::open(&cwd)?;
        let path = crate::config::normalize(requested, root.path())?;
        ensure!(
            crate::config::within(&path, root.path()),
            "raw output file must be inside the configured development root"
        );
        // within() uses Windows ordinal case comparison, whereas strip_prefix
        // is case sensitive. Drop already-verified root components instead.
        let relative: PathBuf = path
            .components()
            .skip(root.path().components().count())
            .collect();
        ensure!(
            !relative.as_os_str().is_empty(),
            "raw output destination must be a new file, not the development root"
        );
        let components: Vec<_> = relative.components().collect();
        ensure!(
            !components.iter().any(|component| component
                .as_os_str()
                .to_string_lossy()
                .eq_ignore_ascii_case(".git")),
            "raw output files must not enter Git metadata"
        );
        let first = components[0].as_os_str().to_string_lossy();
        ensure!(
            !first.eq_ignore_ascii_case(".storageguard.json"),
            "raw output files must not replace local policy"
        );
        ensure!(
            !first.eq_ignore_ascii_case(crate::STATE_DIR)
                || (components.len() >= 3
                    && components[1]
                        .as_os_str()
                        .to_string_lossy()
                        .eq_ignore_ascii_case("logs")),
            "raw output may use .storageguard/logs, but must not enter other reserved state or credentials"
        );
        for component in relative.components() {
            let Component::Normal(name) = component else {
                bail!("raw output path contains an unsafe component");
            };
            let name = name.to_str().context("raw output path must be UTF-8")?;
            // Reject alternate streams and Windows normalization aliases on
            // every platform so the same policy cannot change meaning later.
            ensure!(
                !name.contains(':') && !name.ends_with(['.', ' ']),
                "raw output path contains a Windows stream or ambiguous name"
            );
            let stem = name
                .split('.')
                .next()
                .unwrap_or_default()
                .to_ascii_uppercase();
            ensure!(
                !matches!(
                    stem.as_str(),
                    "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
                ) && !["COM", "LPT"].iter().any(|prefix| {
                    stem.strip_prefix(prefix).is_some_and(|suffix| {
                        matches!(
                            suffix,
                            "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
                        )
                    })
                }),
                "raw output path contains a Windows reserved device name"
            );
        }
        let parent = root.open_dir(relative.parent().context("raw output path has no parent")?)?;
        let leaf = relative
            .file_name()
            .context("raw output path has no filename")?;
        match parent.symlink_metadata(leaf) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Ok(_) => bail!("raw output destination already exists: {}", path.display()),
            Err(error) => return Err(error).context("checking raw output destination"),
        }
        Ok(Self {
            path,
            relative,
            root,
            parent,
        })
    }

    fn create(self) -> Result<RawLog> {
        let mut options = cap_std::fs::OpenOptions::new();
        options
            .write(true)
            .create_new(true)
            .follow(FollowSymlinks::No);
        #[cfg(unix)]
        {
            use cap_std::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        #[cfg(windows)]
        {
            use cap_std::fs::OpenOptionsExt;
            options.share_mode(windows_sys::Win32::Storage::FileSystem::FILE_SHARE_READ);
        }
        let file = self
            .parent
            .open_with(
                self.relative
                    .file_name()
                    .context("raw output path has no filename")?,
                &options,
            )
            .with_context(|| format!("cannot create new raw output file {}", self.path.display()))?
            .into_std();
        Ok(RawLog {
            target: self,
            file,
            digest: Sha256::new(),
            written: 0,
            failed: false,
        })
    }
}

fn prepare_log_paths(
    cwd: &Path,
    stdout_path: Option<&Path>,
    stderr_path: Option<&Path>,
) -> Result<(Option<LogTarget>, Option<LogTarget>)> {
    let stdout = stdout_path
        .map(|path| LogTarget::prepare(cwd, path))
        .transpose()?;
    let stderr = stderr_path
        .map(|path| LogTarget::prepare(cwd, path))
        .transpose()?;
    if let (Some(stdout), Some(stderr)) = (&stdout, &stderr) {
        ensure!(
            !(crate::config::within(&stdout.path, &stderr.path)
                && crate::config::within(&stderr.path, &stdout.path)),
            "stdout and stderr raw output files must be different new paths"
        );
    }
    Ok((stdout, stderr))
}

/// Validate the complete requested output batch without creating files. The
/// caller can additionally enforce current policy and worker leases on the
/// returned normalized paths; execution revalidates all names immediately.
pub fn validate_log_paths(
    cwd: &Path,
    stdout_path: Option<&Path>,
    stderr_path: Option<&Path>,
) -> Result<Vec<PathBuf>> {
    let (stdout, stderr) = prepare_log_paths(cwd, stdout_path, stderr_path)?;
    Ok([stdout, stderr]
        .into_iter()
        .flatten()
        .map(|target| target.path)
        .collect())
}

struct RawLog {
    target: LogTarget,
    file: File,
    digest: Sha256,
    written: u64,
    failed: bool,
}

impl RawLog {
    fn finish(self, fully_captured: bool) -> Result<bool> {
        self.file
            .sync_all()
            .context("cannot sync raw output file")?;
        self.target.root.sync_parent(&self.target.relative)?;
        if self.failed || !fully_captured {
            return Ok(false);
        }
        let current_root = SafeRoot::open(self.target.root.path())?;
        ensure!(
            current_root.root_identity() == self.target.root.root_identity(),
            "raw output development root changed during execution"
        );
        let saved = current_root.inspect(&self.target.relative, true)?;
        ensure!(
            saved.len == self.written
                && saved.sha256.as_deref() == Some(hex::encode(self.digest.finalize()).as_str()),
            "raw output file changed or is not retrievable without loss"
        );
        Ok(true)
    }
}

fn capture_deadline(done: &AtomicBool, stopped_at: &mut Option<Instant>) -> bool {
    done.load(Ordering::Acquire)
        && stopped_at.get_or_insert_with(Instant::now).elapsed() >= Duration::from_millis(200)
}

#[cfg(unix)]
fn capture<R: Read + std::os::fd::AsRawFd>(
    mut reader: R,
    done: Arc<AtomicBool>,
    mut log: Option<RawLog>,
) -> Capture {
    use std::os::fd::AsRawFd;
    let mut result = Capture::new(&log);
    let fd = AsRawFd::as_raw_fd(&reader);
    // SAFETY: fd belongs to this reader and remains open until this function
    // returns. fcntl changes only this pipe endpoint's nonblocking flag.
    let flags = unsafe { libc::fcntl(fd, libc::F_GETFL) };
    if flags < 0 || unsafe { libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK) } < 0 {
        result.record_error(io::Error::last_os_error().to_string());
        result.incomplete = true;
        return result.finish(log);
    }
    let mut buffer = [0_u8; 8192];
    let mut stopped_at = None;
    loop {
        if capture_deadline(&done, &mut stopped_at) {
            result.incomplete = true;
            break;
        }
        match reader.read(&mut buffer) {
            Ok(0) => break,
            Ok(count) => result.push(&buffer[..count], &mut log),
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                // Read readiness wakes immediately. Fixed sleeps previously
                // added a 20 ms floor to even an instantaneous command and
                // could falsely mark a just-terminated descendant incomplete.
                let mut descriptor = libc::pollfd {
                    fd,
                    events: libc::POLLIN | libc::POLLHUP,
                    revents: 0,
                };
                // SAFETY: poll only observes this owned pipe and writes its
                // stack-local event flags; the descriptor remains open.
                let ready =
                    unsafe { libc::poll(&mut descriptor, 1, POLL_INTERVAL.as_millis() as i32) };
                if ready < 0 {
                    let error = io::Error::last_os_error();
                    if error.kind() != io::ErrorKind::Interrupted {
                        result.record_error(error.to_string());
                        result.incomplete = true;
                        break;
                    }
                }
            }
            Err(error) => {
                result.record_error(error.to_string());
                result.incomplete = true;
                break;
            }
        }
    }
    result.finish(log)
}

#[cfg(windows)]
fn capture<R: Read + std::os::windows::io::AsRawHandle>(
    mut reader: R,
    done: Arc<AtomicBool>,
    mut log: Option<RawLog>,
) -> Capture {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Foundation::{ERROR_BROKEN_PIPE, ERROR_NO_DATA};
    use windows_sys::Win32::System::Pipes::PeekNamedPipe;
    let mut result = Capture::new(&log);
    let mut buffer = [0_u8; 8192];
    let mut stopped_at = None;
    loop {
        if capture_deadline(&done, &mut stopped_at) {
            result.incomplete = true;
            break;
        }
        let mut available = 0_u32;
        // SAFETY: this is a valid pipe handle owned by reader; only available is
        // written. No other thread reads this endpoint.
        let ok = unsafe {
            PeekNamedPipe(
                AsRawHandle::as_raw_handle(&reader),
                std::ptr::null_mut(),
                0,
                std::ptr::null_mut(),
                &mut available,
                std::ptr::null_mut(),
            )
        };
        if ok == 0 {
            let error = io::Error::last_os_error();
            if !matches!(error.raw_os_error(), Some(code) if code == ERROR_BROKEN_PIPE as i32 || code == ERROR_NO_DATA as i32)
            {
                result.record_error(error.to_string());
                result.incomplete = true;
            }
            break;
        }
        if available == 0 {
            // Allow the killed process tree to finish closing inherited pipe
            // handles before declaring output incomplete at the grace deadline.
            thread::sleep(POLL_INTERVAL);
            continue;
        }
        let count = (available as usize).min(buffer.len());
        match reader.read(&mut buffer[..count]) {
            Ok(0) => break,
            Ok(count) => result.push(&buffer[..count], &mut log),
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => {
                result.record_error(error.to_string());
                result.incomplete = true;
                break;
            }
        }
    }
    result.finish(log)
}

#[cfg(unix)]
struct ProcessTree {
    group: i32,
    active: AtomicBool,
}

#[cfg(unix)]
impl ProcessTree {
    fn spawn(command: &mut Command) -> Result<(Child, Self)> {
        use std::os::unix::process::CommandExt;
        let child = command
            .process_group(0)
            .spawn()
            .context("could not spawn pinned CLI executable")?;
        let group = i32::try_from(child.id()).context("child PID is out of range")?;
        Ok((
            child,
            Self {
                group,
                active: AtomicBool::new(true),
            },
        ))
    }

    fn terminate(&self) -> Result<()> {
        if !self.active.swap(false, Ordering::AcqRel) {
            return Ok(());
        }
        // SAFETY: a negative PID addresses the process group created only for
        // this invocation. The parent is deliberately outside that group.
        let result = unsafe { libc::kill(-self.group, libc::SIGKILL) };
        if result != 0 {
            let error = io::Error::last_os_error();
            if error.raw_os_error() != Some(libc::ESRCH) {
                self.active.store(true, Ordering::Release);
                return Err(error).context("could not stop CLI process group");
            }
        }
        Ok(())
    }
}

#[cfg(unix)]
impl Drop for ProcessTree {
    fn drop(&mut self) {
        let _ = self.terminate();
    }
}

#[cfg(windows)]
struct ProcessTree {
    job: windows_sys::Win32::Foundation::HANDLE,
}

#[cfg(windows)]
impl ProcessTree {
    fn spawn(command: &mut Command) -> Result<(Child, Self)> {
        use std::os::windows::io::AsRawHandle;
        use std::os::windows::process::CommandExt;
        use windows_sys::Win32::System::JobObjects::{
            AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
            JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
            SetInformationJobObject,
        };
        use windows_sys::Win32::System::Threading::{CREATE_NO_WINDOW, CREATE_SUSPENDED};

        // SAFETY: null arguments request an unnamed job with default security.
        let job = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
        ensure!(
            !job.is_null(),
            "could not create CLI process job: {}",
            io::Error::last_os_error()
        );
        let tree = Self { job };
        let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { std::mem::zeroed() };
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        // SAFETY: limits is correctly initialized and the length matches its
        // documented structure. job remains live in tree throughout execution.
        let ok = unsafe {
            SetInformationJobObject(
                job,
                JobObjectExtendedLimitInformation,
                &limits as *const _ as *const _,
                std::mem::size_of_val(&limits) as u32,
            )
        };
        ensure!(
            ok != 0,
            "could not configure CLI process job: {}",
            io::Error::last_os_error()
        );

        // Suspend before first instruction so a CLI cannot start grandchildren
        // before it belongs to the kill-on-close job.
        let mut child = command
            .creation_flags(CREATE_NO_WINDOW | CREATE_SUSPENDED)
            .spawn()
            .context("could not spawn pinned CLI executable")?;
        let setup = (|| -> Result<()> {
            let ok = unsafe { AssignProcessToJobObject(job, child.as_raw_handle()) };
            ensure!(
                ok != 0,
                "could not contain CLI process in job: {}",
                io::Error::last_os_error()
            );
            resume_primary_thread(child.id())
        })();
        if let Err(error) = setup {
            let _ = child.kill();
            let _ = child.wait();
            return Err(error);
        }
        Ok((child, tree))
    }

    fn terminate(&self) -> Result<()> {
        // SAFETY: job is owned by this guard and remains open.
        let ok = unsafe { windows_sys::Win32::System::JobObjects::TerminateJobObject(self.job, 1) };
        ensure!(
            ok != 0,
            "could not stop CLI process job: {}",
            io::Error::last_os_error()
        );
        Ok(())
    }
}

#[cfg(windows)]
impl Drop for ProcessTree {
    fn drop(&mut self) {
        // Closing the final job handle kills any remaining contained process.
        unsafe {
            windows_sys::Win32::Foundation::CloseHandle(self.job);
        }
    }
}

#[cfg(windows)]
fn resume_primary_thread(process_id: u32) -> Result<()> {
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, TH32CS_SNAPTHREAD, THREADENTRY32, Thread32First, Thread32Next,
    };
    use windows_sys::Win32::System::Threading::{OpenThread, ResumeThread, THREAD_SUSPEND_RESUME};
    // CREATE_SUSPENDED leaves the initial thread suspended before its code runs.
    // The documented ToolHelp API locates it without undocumented NT calls.
    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0) };
    ensure!(
        snapshot != INVALID_HANDLE_VALUE,
        "could not inspect suspended CLI thread: {}",
        io::Error::last_os_error()
    );
    let result = (|| -> Result<()> {
        let mut entry: THREADENTRY32 = unsafe { std::mem::zeroed() };
        entry.dwSize = std::mem::size_of::<THREADENTRY32>() as u32;
        let mut available = unsafe { Thread32First(snapshot, &mut entry) };
        while available != 0 {
            if entry.th32OwnerProcessID == process_id {
                let handle = unsafe { OpenThread(THREAD_SUSPEND_RESUME, 0, entry.th32ThreadID) };
                ensure!(
                    !handle.is_null(),
                    "could not open suspended CLI thread: {}",
                    io::Error::last_os_error()
                );
                let resumed = unsafe { ResumeThread(handle) };
                let error = io::Error::last_os_error();
                unsafe {
                    CloseHandle(handle);
                }
                ensure!(
                    resumed != u32::MAX,
                    "could not resume contained CLI: {error}"
                );
                return Ok(());
            }
            available = unsafe { Thread32Next(snapshot, &mut entry) };
        }
        bail!("suspended CLI primary thread was not found")
    })();
    unsafe {
        CloseHandle(snapshot);
    }
    result
}

/// Wait for kernel exit notification without reaping the child. Keeping the
/// leader waitable until group termination prevents its PID/group identifier
/// from being recycled between exit detection and process-tree cleanup.
fn exit_notification(child: &Child) -> (mpsc::Receiver<io::Result<()>>, thread::JoinHandle<()>) {
    let (sender, receiver) = mpsc::sync_channel(1);
    #[cfg(unix)]
    let identifier = child.id();
    #[cfg(windows)]
    let identifier = {
        use std::os::windows::io::AsRawHandle;
        child.as_raw_handle() as usize
    };
    let thread = thread::spawn(move || {
        #[cfg(unix)]
        let result = loop {
            let mut information: libc::siginfo_t = unsafe { std::mem::zeroed() };
            // SAFETY: identifier is the exact unreaped direct child, and the
            // initialized output structure has the required platform layout.
            let status = unsafe {
                libc::waitid(
                    libc::P_PID,
                    identifier,
                    &mut information,
                    libc::WEXITED | libc::WNOWAIT,
                )
            };
            if status == 0 {
                break Ok(());
            }
            let error = io::Error::last_os_error();
            if error.kind() != io::ErrorKind::Interrupted {
                break Err(error);
            }
        };
        #[cfg(windows)]
        let result = {
            use windows_sys::Win32::Foundation::WAIT_OBJECT_0;
            use windows_sys::Win32::System::Threading::{INFINITE, WaitForSingleObject};
            // SAFETY: child retains ownership until this waiter is joined.
            let status = unsafe { WaitForSingleObject(identifier as _, INFINITE) };
            if status == WAIT_OBJECT_0 {
                Ok(())
            } else {
                Err(io::Error::last_os_error())
            }
        };
        let _ = sender.send(result);
    });
    (receiver, thread)
}

/// Run one preconstructed command. The caller retains the child's true outcome;
/// a nonzero exit status is a result, not a fabricated successful audit.
pub fn run(spec: &CommandSpec, binding: &ToolBinding, timeout_secs: u64) -> Result<CommandResult> {
    run_with_logs(spec, binding, timeout_secs, None, None)
}

/// Tee optional complete byte streams into new files under the command's
/// configured development root. In-memory summaries remain bounded.
pub fn run_with_logs(
    spec: &CommandSpec,
    binding: &ToolBinding,
    timeout_secs: u64,
    stdout_path: Option<&Path>,
    stderr_path: Option<&Path>,
) -> Result<CommandResult> {
    ensure!(
        (1..=86_400).contains(&timeout_secs),
        "CLI timeout must be between 1 and 86400 seconds"
    );
    ensure!(
        spec.cwd.is_absolute() && spec.cwd.is_dir(),
        "CLI working directory must be an existing absolute directory"
    );
    ensure!(
        fs::canonicalize(&spec.executable)? == fs::canonicalize(&binding.executable)?,
        "command executable does not match its configured binding"
    );
    ensure!(
        spec.invoked_as == binding.invoked_as,
        "command invocation name does not match its configured binding"
    );
    let executable = VerifiedExecutable::open(binding)?;
    let (stdout_target, stderr_target) = prepare_log_paths(&spec.cwd, stdout_path, stderr_path)?;
    let mut command = executable.command(binding)?;
    command
        .args(&spec.args)
        .current_dir(&spec.cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    command
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GCM_INTERACTIVE", "Never")
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("NO_COLOR", "1")
        .env("CLICOLOR", "0")
        .env("CARGO_TERM_COLOR", "never");
    // Passwords come only from the explicitly configured password file. Backend
    // environment settings can otherwise inject key commands, hooks, filters
    // or a different repository despite an apparently reviewed command plan.
    if matches!(spec.tool.as_str(), "rustic" | "restic") {
        for (name, _) in std::env::vars_os() {
            let normalized = name.to_string_lossy().to_ascii_uppercase();
            if normalized.starts_with("RUSTIC_") || normalized.starts_with("RESTIC_") {
                command.env_remove(name);
            }
        }
    }
    let started = Instant::now();
    ensure!(
        !crate::cancelled(),
        "command cancelled before process creation"
    );
    // Validate both destinations and provenance before creating either file or
    // starting the command. create_new still rejects a racing replacement.
    let stdout_log = stdout_target.map(LogTarget::create).transpose()?;
    let stderr_log = stderr_target.map(LogTarget::create).transpose()?;
    let (mut child, tree) = ProcessTree::spawn(&mut command)?;
    let stdout = child
        .stdout
        .take()
        .context("CLI stdout pipe was not created")?;
    let stderr = child
        .stderr
        .take()
        .context("CLI stderr pipe was not created")?;
    let done = Arc::new(AtomicBool::new(false));
    let stdout_done = Arc::clone(&done);
    let stderr_done = Arc::clone(&done);
    let stdout_reader = thread::spawn(move || capture(stdout, stdout_done, stdout_log));
    let stderr_reader = thread::spawn(move || capture(stderr, stderr_done, stderr_log));
    let (exit, waiter) = exit_notification(&child);
    let mut timed_out = false;
    let mut cancelled = false;
    let outcome = (|| -> Result<()> {
        loop {
            if crate::cancelled() {
                cancelled = true;
                tree.terminate()?;
                let _ = child.kill();
                return Ok(());
            }
            let remaining = Duration::from_secs(timeout_secs).saturating_sub(started.elapsed());
            match exit.recv_timeout(remaining.min(POLL_INTERVAL)) {
                Ok(result) => return result.context("cannot wait for CLI exit notification"),
                Err(mpsc::RecvTimeoutError::Disconnected) => bail!("CLI exit waiter disconnected"),
                Err(mpsc::RecvTimeoutError::Timeout) if remaining <= POLL_INTERVAL => {
                    timed_out = true;
                    tree.terminate()?;
                    let _ = child.kill();
                    return Ok(());
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {}
            }
        }
    })();
    // No one-shot inspection is allowed to leave a background worker behind.
    // This also closes inherited pipes in ordinary grandchildren.
    let termination = tree.terminate();
    if outcome.is_err() || termination.is_err() {
        let _ = child.kill();
    }
    let wait_result = waiter
        .join()
        .map_err(|_| anyhow::anyhow!("CLI exit waiter panicked"));
    let status = child.wait().context("cannot reap CLI process");
    done.store(true, Ordering::Release);
    let stdout = stdout_reader
        .join()
        .map_err(|_| anyhow::anyhow!("CLI stdout capture thread panicked"))?;
    let stderr = stderr_reader
        .join()
        .map_err(|_| anyhow::anyhow!("CLI stderr capture thread panicked"))?;
    outcome?;
    wait_result?;
    let status = status?;
    termination?;
    let stdout_lossy_utf8 = std::str::from_utf8(&stdout.data).is_err();
    let stderr_lossy_utf8 = std::str::from_utf8(&stderr.data).is_err();
    let capture_errors: Vec<String> = [
        stdout
            .error
            .as_ref()
            .map(|value| format!("stdout: {value}")),
        stderr
            .error
            .as_ref()
            .map(|value| format!("stderr: {value}")),
    ]
    .into_iter()
    .flatten()
    .collect();
    let stdout_truncated = stdout.total > stdout.data.len() as u64;
    let stderr_truncated = stderr.total > stderr.data.len() as u64;
    let output_incomplete = stdout.incomplete || stderr.incomplete;
    let command_succeeded = status.success() && !timed_out && !cancelled;
    let success = command_succeeded
        && (stdout.file_complete || (!stdout_truncated && !stdout_lossy_utf8))
        && (stderr.file_complete || (!stderr_truncated && !stderr_lossy_utf8))
        && !output_incomplete
        && capture_errors.is_empty();
    Ok(CommandResult {
        tool: spec.tool.clone(),
        executable: binding.executable.clone(),
        invoked_as: binding.invoked_as.clone(),
        exit_code: status.code(),
        command_succeeded,
        success,
        timed_out,
        cancelled,
        elapsed_ms: started.elapsed().as_millis(),
        stdout: String::from_utf8_lossy(&stdout.data).into_owned(),
        stderr: String::from_utf8_lossy(&stderr.data).into_owned(),
        stdout_bytes: stdout.total,
        stderr_bytes: stderr.total,
        stdout_truncated,
        stderr_truncated,
        stdout_lossy_utf8,
        stderr_lossy_utf8,
        stdout_file: stdout.file,
        stderr_file: stderr.file,
        stdout_file_complete: stdout.file_complete,
        stderr_file_complete: stderr.file_complete,
        output_incomplete,
        capture_errors,
        output_limit_per_stream: OUTPUT_LIMIT,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_has_unique_ids_and_honest_probe_support() {
        let tools = catalog();
        let ids: std::collections::BTreeSet<_> = tools.iter().map(|tool| tool.id).collect();
        assert_eq!(ids.len(), tools.len());
        assert!(
            tools
                .iter()
                .all(|tool| tool.documentation.starts_with("https://"))
        );
        assert_eq!(
            tools
                .iter()
                .find(|tool| tool.id == "kondo")
                .unwrap()
                .probe_args,
            &["--help"]
        );
        assert_eq!(
            tools.iter().find(|tool| tool.id == "rustic").unwrap().tier,
            "default-backup-backend"
        );
    }

    #[test]
    fn native_test_harness_runs_in_contained_child() {
        let dir = tempfile::tempdir().unwrap();
        let executable = fs::canonicalize(std::env::current_exe().unwrap()).unwrap();
        let binding = ToolBinding {
            invoked_as: None,
            executable: executable.clone(),
            sha256: hex::encode(Sha256::digest(fs::read(&executable).unwrap())),
        };
        let spec = CommandSpec {
            invoked_as: None,
            tool: "test-fixture".to_owned(),
            executable,
            args: vec!["--list".to_owned()],
            cwd: dir.path().to_owned(),
        };
        let result = run_with_logs(
            &spec,
            &binding,
            15,
            Some(Path::new("stdout.raw")),
            Some(Path::new("stderr.raw")),
        )
        .unwrap();
        assert!(result.success, "{result:?}");
        assert_eq!(result.exit_code, Some(0));
        assert!(
            result
                .stdout
                .contains("native_test_harness_runs_in_contained_child")
        );
        assert!(result.stdout_file_complete && result.stderr_file_complete);
        assert_eq!(
            fs::read(dir.path().join("stdout.raw")).unwrap(),
            result.stdout.as_bytes()
        );
        assert_eq!(
            fs::read(dir.path().join("stderr.raw")).unwrap(),
            result.stderr.as_bytes()
        );
    }

    #[cfg(unix)]
    fn shell_fixture(script: &str, cwd: &Path) -> (CommandSpec, ToolBinding) {
        let executable = fs::canonicalize("/bin/sh").unwrap();
        let sha256 = hex::encode(Sha256::digest(fs::read(&executable).unwrap()));
        let binding = ToolBinding {
            invoked_as: None,
            executable: executable.clone(),
            sha256,
        };
        let spec = CommandSpec {
            invoked_as: None,
            tool: "test-fixture".to_owned(),
            executable,
            args: vec!["-c".to_owned(), script.to_owned()],
            cwd: cwd.to_owned(),
        };
        (spec, binding)
    }

    #[cfg(unix)]
    #[test]
    fn nonzero_exit_and_both_streams_remain_visible() {
        let dir = tempfile::tempdir().unwrap();
        let (spec, binding) = shell_fixture("printf hello; printf problem >&2; exit 7", dir.path());
        let result = run(&spec, &binding, 5).unwrap();
        assert!(!result.success);
        assert_eq!(result.exit_code, Some(7));
        assert_eq!(result.stdout, "hello");
        assert_eq!(result.stderr, "problem");
        assert!(!result.output_incomplete);
    }

    #[cfg(unix)]
    #[test]
    fn hash_mismatch_rejects_before_process_creation() {
        let dir = tempfile::tempdir().unwrap();
        let (spec, mut binding) = shell_fixture("printf wrong > should-not-exist", dir.path());
        binding.sha256 = "0".repeat(64);
        assert!(
            run(&spec, &binding, 5)
                .unwrap_err()
                .to_string()
                .contains("mismatch")
        );
        assert!(!dir.path().join("should-not-exist").exists());
    }

    #[cfg(unix)]
    #[test]
    fn arguments_are_not_reinterpreted_by_a_shell() {
        let dir = tempfile::tempdir().unwrap();
        let executable = fs::canonicalize("/bin/echo").unwrap();
        let binding = ToolBinding {
            invoked_as: None,
            executable: executable.clone(),
            sha256: hex::encode(Sha256::digest(fs::read(&executable).unwrap())),
        };
        let argument = "$(touch should-not-exist); `touch also-absent`";
        let spec = CommandSpec {
            invoked_as: None,
            tool: "test-fixture".to_owned(),
            executable,
            args: vec![argument.to_owned()],
            cwd: dir.path().to_owned(),
        };
        let result = run(&spec, &binding, 5).unwrap();
        assert!(result.success);
        assert_eq!(result.stdout, format!("{argument}\n"));
        assert!(!dir.path().join("should-not-exist").exists());
        assert!(!dir.path().join("also-absent").exists());
    }

    #[cfg(unix)]
    #[test]
    fn excessive_output_is_drained_and_explicitly_truncated() {
        let dir = tempfile::tempdir().unwrap();
        let script = "i=0; while [ $i -lt 6000 ]; do printf 'xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx'; i=$((i+1)); done";
        let (spec, binding) = shell_fixture(script, dir.path());
        let result = run(&spec, &binding, 10).unwrap();
        assert!(result.command_succeeded);
        assert!(!result.success);
        assert_eq!(result.stdout.len(), OUTPUT_LIMIT);
        assert_eq!(result.stdout_bytes, 6000 * 64);
        assert!(result.stdout_truncated);
        assert!(!result.output_incomplete);
    }

    #[cfg(unix)]
    #[test]
    fn raw_files_preserve_large_binary_streams_without_unbounded_memory() {
        let dir = tempfile::tempdir().unwrap();
        let script = "i=0; while [ $i -lt 6000 ]; do printf 'xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx'; printf 'yyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyy' >&2; i=$((i+1)); done; printf '\\000\\377'; printf '\\000\\376' >&2";
        let (spec, binding) = shell_fixture(script, dir.path());
        let result = run_with_logs(
            &spec,
            &binding,
            10,
            Some(Path::new("stdout.raw")),
            Some(Path::new("stderr.raw")),
        )
        .unwrap();
        assert!(result.success, "{result:?}");
        assert!(result.stdout_truncated && result.stderr_truncated);
        assert!(result.stdout_file_complete && result.stderr_file_complete);
        assert_eq!(result.stdout.len(), OUTPUT_LIMIT);
        assert_eq!(result.stderr.len(), OUTPUT_LIMIT);
        assert_eq!(result.stdout_bytes, 6000 * 64 + 2);
        assert_eq!(result.stderr_bytes, 6000 * 64 + 2);
        let mut expected_stdout = vec![b'x'; 6000 * 64];
        expected_stdout.extend_from_slice(&[0, 255]);
        let mut expected_stderr = vec![b'y'; 6000 * 64];
        expected_stderr.extend_from_slice(&[0, 254]);
        assert_eq!(
            fs::read(result.stdout_file.unwrap()).unwrap(),
            expected_stdout
        );
        assert_eq!(
            fs::read(result.stderr_file.unwrap()).unwrap(),
            expected_stderr
        );
    }

    #[cfg(unix)]
    #[test]
    fn raw_output_rejects_existing_destinations_before_spawn_or_other_creation() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("existing.raw"), b"preserve me").unwrap();
        let (spec, binding) = shell_fixture("touch should-not-exist", dir.path());
        let error = run_with_logs(
            &spec,
            &binding,
            5,
            Some(Path::new("new.raw")),
            Some(Path::new("existing.raw")),
        )
        .unwrap_err();
        assert!(format!("{error:#}").contains("already exists"));
        assert_eq!(
            fs::read(dir.path().join("existing.raw")).unwrap(),
            b"preserve me"
        );
        assert!(!dir.path().join("should-not-exist").exists());
        assert!(!dir.path().join("new.raw").exists());
    }

    #[cfg(unix)]
    #[test]
    fn raw_output_rejects_escape_symlink_and_missing_parent() {
        let dir = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        std::os::unix::fs::symlink(outside.path(), dir.path().join("linked")).unwrap();
        let (spec, binding) = shell_fixture("touch should-not-exist", dir.path());
        for destination in [
            outside.path().join("outside.raw"),
            PathBuf::from("linked/escape.raw"),
            PathBuf::from("../parent.raw"),
            PathBuf::from("missing/new.raw"),
            PathBuf::from("CON"),
        ] {
            assert!(
                run_with_logs(&spec, &binding, 5, Some(&destination), None).is_err(),
                "{destination:?}"
            );
        }
        assert!(!dir.path().join("should-not-exist").exists());
        assert!(!dir.path().join("missing").exists());
        assert_eq!(fs::read_dir(outside.path()).unwrap().count(), 0);
    }

    #[test]
    fn raw_output_cannot_plant_git_hooks_policy_or_reserved_state() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(dir.path().join(".git/hooks")).unwrap();
        fs::create_dir_all(dir.path().join(".storageguard/credentials")).unwrap();
        fs::create_dir_all(dir.path().join(".storageguard/receipts")).unwrap();
        fs::create_dir_all(dir.path().join(".storageguard/logs")).unwrap();
        for path in [
            ".git/hooks/pre-commit",
            ".storageguard.json",
            ".storageguard/credentials/password",
            ".storageguard/receipts/forged.json",
            ".storageguard/rustic-managed-profile.toml",
            ".storageguard/leases.json",
        ] {
            assert!(
                validate_log_paths(dir.path(), Some(Path::new(path)), None).is_err(),
                "{path}"
            );
            assert!(!dir.path().join(path).exists());
        }
        assert_eq!(
            validate_log_paths(
                dir.path(),
                Some(Path::new(".storageguard/logs/stdout.raw")),
                None
            )
            .unwrap()
            .len(),
            1
        );
        assert!(
            validate_log_paths(
                dir.path(),
                Some(Path::new("same.raw")),
                Some(Path::new("same.raw"))
            )
            .is_err()
        );
        assert!(!dir.path().join("same.raw").exists());
    }

    #[cfg(unix)]
    #[test]
    fn executable_symlink_swap_is_rejected_before_spawn() {
        use std::os::unix::fs::{PermissionsExt, symlink};
        let dir = tempfile::tempdir().unwrap();
        let executable = dir.path().join("bound-tool");
        fs::write(&executable, "#!/bin/sh\nprintf original\n").unwrap();
        fs::set_permissions(&executable, fs::Permissions::from_mode(0o700)).unwrap();
        let binding = ToolBinding {
            invoked_as: None,
            executable: executable.clone(),
            sha256: crate::hash_file(&executable).unwrap(),
        };
        fs::rename(&executable, dir.path().join("original-tool")).unwrap();
        symlink(dir.path().join("original-tool"), &executable).unwrap();
        let spec = CommandSpec {
            invoked_as: None,
            tool: "test-fixture".into(),
            executable,
            args: vec![],
            cwd: dir.path().to_owned(),
        };
        assert!(run(&spec, &binding, 5).is_err());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn verified_descriptor_prevents_pathname_replacement_from_changing_child() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let executable = dir.path().join("bound-tool");
        // A host utility can be a multicall executable that dispatches using
        // argv[0]. Use our own native test executable so renaming the fixture
        // cannot change its intended behavior independently of descriptor pinning.
        fs::copy(std::env::current_exe().unwrap(), &executable).unwrap();
        let binding = ToolBinding {
            invoked_as: None,
            executable: executable.clone(),
            sha256: crate::hash_file(&executable).unwrap(),
        };
        let verified = VerifiedExecutable::open(&binding).unwrap();
        // Prepare the command while the binding still matches. Rename and
        // replace the path at the precise hash-to-spawn boundary.
        let mut command = verified.command(&binding).unwrap();
        command.arg("--list");
        fs::rename(&executable, dir.path().join("original-tool")).unwrap();
        fs::write(&executable, "#!/bin/sh\nexit 99\n").unwrap();
        fs::set_permissions(&executable, fs::Permissions::from_mode(0o700)).unwrap();
        let output = command.output().unwrap();
        assert!(output.status.success(), "{output:?}");
        assert!(String::from_utf8(output.stdout).unwrap().contains(
            "tools::tests::verified_descriptor_prevents_pathname_replacement_from_changing_child"
        ));
        assert_eq!(Command::new(executable).status().unwrap().code(), Some(99));
    }

    #[cfg(unix)]
    #[test]
    fn trusted_script_keeps_its_filename_for_sibling_resources() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let executable = dir.path().join("wrapper");
        fs::write(dir.path().join("resource"), "sibling resource").unwrap();
        fs::write(
            &executable,
            "#!/bin/sh\nparent=${0%/*}\ncat \"$parent/resource\"\n",
        )
        .unwrap();
        fs::set_permissions(&executable, fs::Permissions::from_mode(0o700)).unwrap();
        let binding = ToolBinding {
            invoked_as: None,
            executable: executable.clone(),
            sha256: crate::hash_file(&executable).unwrap(),
        };
        let spec = CommandSpec {
            invoked_as: None,
            tool: "test-fixture".into(),
            executable,
            args: vec![],
            cwd: dir.path().to_owned(),
        };
        let result = run(&spec, &binding, 5).unwrap();
        assert!(result.success, "{result:?}");
        assert_eq!(result.stdout, "sibling resource");
    }

    #[cfg(unix)]
    #[test]
    fn native_proxy_preserves_the_configured_invocation_name() {
        let dir = tempfile::tempdir().unwrap();
        let executable = fs::canonicalize("/bin/sh").unwrap();
        let alias = dir.path().join("native-proxy");
        std::os::unix::fs::symlink(&executable, &alias).unwrap();
        let mut config = Config::new("proxy-test".into(), dir.path(), None).unwrap();
        config.bind_tool("git", &alias).unwrap();
        let binding = &config.tools["git"];
        assert_eq!(binding.executable, executable);
        assert_eq!(binding.invoked_as.as_deref(), Some(alias.as_path()));
        let spec = CommandSpec {
            invoked_as: binding.invoked_as.clone(),
            tool: "git".into(),
            executable,
            args: vec!["-c".into(), "printf '%s' \"$0\"".into()],
            cwd: dir.path().to_owned(),
        };
        let result = run(&spec, binding, 5).unwrap();
        assert!(result.success, "{result:?}");
        assert_eq!(result.stdout, alias.to_str().unwrap());
    }

    #[cfg(windows)]
    #[test]
    fn verified_executable_handle_denies_writes_and_replacement() {
        let dir = tempfile::tempdir().unwrap();
        let executable = dir.path().join("bound-tool.exe");
        fs::copy(std::env::current_exe().unwrap(), &executable).unwrap();
        let binding = ToolBinding {
            invoked_as: None,
            executable: executable.clone(),
            sha256: crate::hash_file(&executable).unwrap(),
        };
        let verified = VerifiedExecutable::open(&binding).unwrap();
        assert!(
            fs::OpenOptions::new()
                .write(true)
                .open(&executable)
                .is_err()
        );
        assert!(fs::rename(&executable, dir.path().join("moved.exe")).is_err());
        assert!(
            verified
                .command(&binding)
                .unwrap()
                .arg("--list")
                .output()
                .unwrap()
                .status
                .success()
        );
    }

    #[cfg(unix)]
    #[test]
    fn timeout_reaps_parent_and_stops_group_without_hanging_on_pipes() {
        let dir = tempfile::tempdir().unwrap();
        let (spec, binding) = shell_fixture("sleep 30 & printf '%s' $!; wait", dir.path());
        let started = Instant::now();
        let result = run(&spec, &binding, 1).unwrap();
        assert!(result.timed_out);
        assert!(!result.success);
        assert!(started.elapsed() < Duration::from_secs(5));
        #[cfg(target_os = "linux")]
        {
            let pid: u32 = result.stdout.parse().unwrap();
            assert_background_worker_stopped(pid);
        }
    }

    #[cfg(target_os = "linux")]
    fn assert_background_worker_stopped(pid: u32) {
        // SIGKILL delivery and kernel task teardown are asynchronous. Pipe EOF
        // can precede /proc changing from running to zombie. A 30-second sleep
        // must terminate within this short bound; simply surviving until its
        // normal exit can never make this assertion pass.
        let started = Instant::now();
        let bound = Duration::from_secs(2);
        loop {
            let state = match fs::read_to_string(format!("/proc/{pid}/stat")) {
                Ok(stat) => stat
                    .rsplit_once(") ")
                    .and_then(|(_, fields)| fields.split_whitespace().next())
                    .expect("valid process state")
                    .to_owned(),
                Err(error) if error.kind() == io::ErrorKind::NotFound => "gone".into(),
                Err(error) => panic!("cannot inspect exact background PID {pid}: {error}"),
            };
            let elapsed = started.elapsed();
            assert!(
                elapsed <= bound,
                "background PID {pid} did not reach an observed terminal state within the bound after SIGKILL: state={state}, elapsed={elapsed:?}, bound={bound:?}"
            );
            if matches!(state.as_str(), "Z" | "X" | "gone") {
                eprintln!(
                    "background_pid={pid}; terminal_state={state}; observed_elapsed_us={}; bound_ms={}",
                    elapsed.as_micros(),
                    bound.as_millis()
                );
                return;
            }
            thread::sleep(Duration::from_millis(1));
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn exit_notification_keeps_the_group_leader_unreaped_until_cleanup() {
        let mut command = Command::new(fs::canonicalize("/bin/true").unwrap());
        let (mut child, tree) = ProcessTree::spawn(&mut command).unwrap();
        let (receiver, waiter) = exit_notification(&child);
        receiver
            .recv_timeout(Duration::from_secs(5))
            .unwrap()
            .unwrap();
        waiter.join().unwrap();
        let stat = fs::read_to_string(format!("/proc/{}/stat", child.id())).unwrap();
        assert_eq!(
            stat.rsplit_once(") ").unwrap().1.split_whitespace().next(),
            Some("Z")
        );
        tree.terminate().unwrap();
        assert!(child.wait().unwrap().success());
    }

    #[cfg(unix)]
    #[test]
    fn successful_parent_cannot_leave_a_background_worker() {
        let dir = tempfile::tempdir().unwrap();
        let (spec, binding) = shell_fixture("sleep 30 & printf '%s' $!", dir.path());
        let result = run(&spec, &binding, 5).unwrap();
        assert!(result.success, "{result:?}");
        assert!(!result.output_incomplete && !result.timed_out);
        #[cfg(target_os = "linux")]
        assert_background_worker_stopped(result.stdout.parse().unwrap());
    }
}
