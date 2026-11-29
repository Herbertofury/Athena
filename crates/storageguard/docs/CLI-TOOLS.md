# StorageGuard CLI tools and research decisions

Reviewed 2026-11-29. All integrations use a terminal interface; none requires a GUI. Optional tools are individually bound by absolute executable path and SHA-256. StorageGuard's native policy, inventory, approval manifests and executor remain authoritative. External scan output is advisory, not permission to delete files.

**Rustic is the selected default recovery backend.** Restic is an optional comparison/compatibility choice. Evaluate actual backup/restore correctness, defects, speed, RAM and storage use; language or an unsubstantiated maturity label is not a substitute for those tests. The dedicated [backup research and command guide](BACKUP-RESEARCH.md) records backend-specific choices and limits.

## Actual command surface

The following examples use `POLICY.json` and `TOOL_PATH` as user-supplied arguments. They are not installation-location assumptions.

```text
storageguard tools list
storageguard --config POLICY.json tools bind dust TOOL_PATH
storageguard --config POLICY.json tools doctor
storageguard --config POLICY.json tools run dust audit
storageguard --config POLICY.json tools run dust audit --execute --timeout-secs 60
storageguard --config POLICY.json tools unbind dust
```

`tools list` works without a project policy. `bind` records the executable's current digest; it does not establish trust in an unknown download. Verify the release's upstream checksum/signature and provenance before binding it. `doctor` runs bounded capability probes only for configured tools. `tools run` prints the command plan until `--execute` is supplied. No automatic downloads, PATH changes, background watchers or blanket package installation occur.

In 0.2, `doctor` still reports every configured/unconfigured entry and exits 6 if
any configured probe fails. A missing optional binding alone is not a failure.
Unix native proxy aliases such as Cargo/Rustup preserve their original invocation
name in optional `invoked_as` policy/preview/result metadata while the real target
bytes remain SHA-256 pinned. Windows bindings use the native `.exe` or proxy itself.

On Windows, bind native `.exe` files. Batch wrappers such as `pnpm.cmd` and `uv.cmd` are rejected; use the upstream standalone executable. This preserves direct argument passing without a command shell. An update that changes executable bytes fails the SHA-256 check until explicitly reviewed and rebound. Unbinding a tool edits policy; it does not uninstall it or delete its data.

### Supported inspection recipes

`ROOT` is the configured canonical development root, passed as a separate argument. The actual `CommandSpec` contains the complete executable, argument array and working directory. These are inspection operations; optional tools may have their own configuration or scan-cache side effects. The native `audit` command is the route for StorageGuard's own exclusion and traversal guarantees.

| Tool ID | Command executed for `audit` | Output retained | Scope |
|---|---|---|---|
| `git` | `git -C ROOT worktree list --porcelain -z` | NUL-delimited porcelain in the JSON string | Baseline worktree inventory |
| `worktrunk` | `git-wt -C ROOT list --format=json` | Upstream JSON as text in envelope | Optional richer inventory; no hooks/creation/removal requested |
| `agentdisk` | `agentdisk scan -p ROOT --json` | Upstream JSON | Optional second opinion; upstream may inspect configured agent-data locations beyond ROOT |
| `kondo` | `kondo --dry-run --same-filesystem ROOT` | Text | Artifact classification only |
| `czkawka` | `czkawka_cli dup -d ROOT -D NONE -Q` | Text | Exact-duplicate candidate report; no automatic selection/deletion |
| `dust` | `dust -j -x -P ROOT` | Upstream JSON | Directory usage report |
| `git-sizer` | `git-sizer --json --json-version=2` with cwd ROOT | Upstream JSON | Git history metrics |
| `sccache` | `sccache --show-stats --stats-format=json` | Upstream JSON | Compiler-cache statistics |
| `pnpm` | `pnpm store path` | Path string | Discover configured store |
| `uv` | `uv cache dir` | Path string | Discover configured cache |
| `cargo` | `cargo metadata --format-version 1 --no-deps --locked --offline` | Upstream JSON | Discover actual workspace and target locations |
| `dua` | `dua aggregate --format bytes --stay-on-filesystem ROOT` | Text | Optional usage alternative |

`probe` uses `--version` except Restic/ZPAQFranz (`version`) and Kondo (`--help`). Kondo 0.9 does not expose a version flag. Identify that binary by its release provenance and pinned digest. ZPAQFranz 65.21 also supports `-json` JSONL protocol 1; a consumer must check the final `ev=end` record and its `rc`. Unknown tools and unsupported operations fail explicitly. Backup operations use `storageguard backup`; Hyperfine benchmarking requires an explicit reviewed fixture rather than a generic audit recipe.

The program does not parse every upstream display into one invented universal schema. It returns a JSON execution receipt containing the true exit status, timeout/cancellation state, elapsed time, stdout/stderr, observed stream byte counts, truncation, UTF-8 replacement flags and capture errors. `command_succeeded` records the child's zero exit without timeout or cancellation. `success` additionally requires complete output: either a nontruncated valid UTF-8 summary or a verified complete raw file for each stream. An incomplete report therefore gives a failing StorageGuard exit even if the external operation completed. This does not undo an external operation. Inspect these fields before retrying a mutation or consuming JSON.

For large snapshot reports or binary output, `tools run` and `backup` accept optional `--stdout-file REPORT_PATH` and `--stderr-file ERROR_PATH`. Paths resolve relative to the configured development root, must stay inside it, and require existing plain parent directories. Files are created exclusively: existing files, links, ambiguous Windows names and path escapes are rejected before the tool starts. No folders or logs are created by default. Both streams remain bounded to 256 KiB in the JSON receipt while all raw bytes are written to the explicitly selected files, synced, and checked against the captured byte count and SHA-256. `stdout_file`/`stderr_file` identify those files; the corresponding `*_file_complete` fields must be true before consuming a complete report. A truncated in-memory summary can accompany `success: true` only when that stream's complete file was verified. Write, sync or verification failures remain explicit failures; read the raw file rather than parsing a truncated JSON summary. These output files are created only with `--execute`.

Both destinations are validated before either file is created, and the flags
require `--execute` rather than being silently ignored in previews. Identical
stdout/stderr paths are rejected. The CLI checks current protection and active
leases under the project lock, including ancestors of future protected paths.
Git internals, the local policy and reserved state are not raw-output destinations;
an existing `.storageguard/logs/` directory is the explicit state-directory exception.
The command-line timeout range is 1 through 86,400 seconds. `backup --help` lists
the accepted actions, including the retained `backup`, `list` and `retention-plan`
aliases; restore requires both snapshot and destination arguments.

Backup creation excludes the actual selected policy file, including a relative
`--config` resolved from the caller's working directory, and both live raw-output
paths. Exclusions match their literal names rather than similarly spelled siblings.
Restore rejects overlap between its destination and either raw-output path before
creating output files. The library preserves `build_command` and
`build_command_with_policy`; callers supplying capture paths should use
`build_command_with_outputs` so they receive the same preflight and exclusions.

## Process execution guarantees and boundaries

The common Rust runner verifies the pinned executable before process creation, uses argument vectors directly, closes stdin, captures stdout and stderr concurrently, and limits retained output to 256 KiB per stream while draining excess output. It exposes a finite configurable timeout and handles cancellation by stopping and reaping its child process tree. The execution receipt does not contain environment-variable values, backup passwords, or a reconstructed shell command.

On Linux, native executables launch through the retained verified descriptor,
with their selected invocation name. Hashing is bounded to the observed file size
and detects concurrent growth or identity/metadata changes. Trusted Unix `#!`
wrappers keep their canonical pathname so `$0` and sibling-helper lookups retain
their existing semantics; that compatibility route rechecks identity immediately
before launch and requires cooperative executable writers. Windows retains a
deny-write/delete executable handle. These mechanisms do not validate every loader,
interpreter or dependency used by a trusted program.

For Rustic and Restic, inherited `RUSTIC_*` and `RESTIC_*` environment settings are removed. These settings can otherwise inject password commands, hooks, filters or a different repository. The dedicated backup adapter supplies the reviewed repository, cache, profile and password-file arguments explicitly; removing inherited settings does not reveal their values.

On Unix, each invocation gets its own process group; timeout and closeout terminate that group and reap the direct child. On Windows, the child starts suspended, is assigned to a kill-on-close Job Object, then resumes through documented Win32 APIs. Failure to establish containment stops the child before its code runs. Pipe reads remain bounded and cancellable so an inherited output handle cannot hang the caller indefinitely. The runner does not leave an intentional daemon running after a one-shot command.

Linux waits for process/pipe readiness and keeps the exited group leader
unreaped until owned-group cleanup, preventing cleanup from targeting a recycled
PID. Windows uses its native job and process handles; its pipe polling behavior
differs, so Linux wrapper latency measurements are not Windows speed claims.

This is trusted-tool orchestration, not a hostile-code sandbox. A checksum identifies the selected executable; it does not verify dynamically loaded libraries, subprocesses, scripts configured by an external tool, or the semantics of a new version. Unix process groups cannot contain a program that deliberately detaches into another session. The adapter recipes avoid operations whose purpose is starting persistent services. Review external configuration and use operating-system sandboxing if running untrusted programs.

## Research corrections and selection

### Worktrees: Git first, Worktrunk optional

[Git's porcelain worktree listing](https://git-scm.com/docs/git-worktree) is sufficient for baseline inventory. [Worktrunk's list command](https://worktrunk.dev/list/) adds useful status, but its JSON schema depends on version/configuration. On Windows its `wt` name collides with Windows Terminal; bind `git-wt.exe`. Git for Windows remains necessary for Bash-based hooks.

Worktrunk's default sibling worktree layout does not meet this project's one-root rule. Any future creation integration must use an explicit template inside the configured development root, such as `{{ repo_path }}/.worktrees/{{ branch | sanitize }}`. Do not relocate existing worktrees automatically or add blanket `--yes` hook approval. See [the pinned 0.83.0 configuration guide](https://github.com/max-sixty/worktrunk/blob/v0.83.0/docs/src/content/docs/config.md).

### Agentdisk and Kondo are advisory

[Agentdisk](https://github.com/laaielichter/Agentdisk) has JSON read commands and deliberately reserves apply/purge for human terminal confirmation. Its MCP surface likewise does not expose mutation. StorageGuard uses inspection only and never simulates or bypasses the human gate.

[Kondo 0.9](https://github.com/tbillington/kondo/releases/tag/v0.9) has a noninteractive dry-run option, but its actual cleaner is broad. The [pinned CLI source](https://github.com/tbillington/kondo/blob/v0.9/kondo/src/main.rs) confirms text output, no `--version`, and separate destructive flags. StorageGuard never invokes `--all`, default-yes behavior, or follow-symlinks behavior.

### Duplicate and usage analysis

[Czkawka CLI](https://github.com/qarmin/czkawka/blob/12.0.2/instructions/Instruction_CLI.md) can save compact JSON with `-C REPORT.json` or pretty JSON with `-p REPORT.json`. The generic adapter does not guess a report destination and therefore retains stdout text. A direct reviewed command can request JSON at a chosen path. Keep `-D NONE`; similar images/music/video are not byte-identical duplicates. Its `-X` filesystem-exclusion flag is documented for Linux/macOS and is not a Windows junction guarantee. The Windows release asset may be named `windows_czkawka_cli.exe`.

[Dust](https://github.com/bootandy/dust/blob/v1.2.8/README.md) supplies JSON usage reports. Its Windows MSVC binary needs the Visual C++ runtime. Directory usage, apparent size and bytes that would actually be freed are distinct quantities; do not substitute an external report for StorageGuard's conservative accounting.

[dua](https://github.com/Byron/dua-cli) is a viable optional CLI alternative, with Windows binaries, but the [3.0.3 aggregate interface](https://github.com/Byron/dua-cli/blob/v3.0.3/src/options.rs) is text rather than JSON. Its interactive cleanup is not integrated. [Diskus explicitly documents Windows hardlink/junction double-counting](https://github.com/sharkdp/diskus#windows-caveats); it is recorded as evaluated, not selected as the Windows reclamation authority.

### Shared caches

[pnpm's store](https://pnpm.io/cli/store) and [uv's cache](https://docs.astral.sh/uv/concepts/cache/) should be managed by their own supported commands. Keep compatible stores on the same filesystem as consuming environments to preserve hardlink/clone benefits. Shared caches are explicitly configured resources, not extra development roots. Moving them all to another drive can increase copied data.

`pnpm store prune`, `uv cache prune`, `uv cache clean`, and direct cache deletion are not generic audit actions. They need a separate reviewed maintenance policy. [Cargo has configurable source-cache cleanup](https://doc.rust-lang.org/cargo/reference/config.html#cacheauto-clean-frequency); use [metadata](https://doc.rust-lang.org/cargo/commands/cargo-metadata.html) to discover actual build locations instead of classifying a folder by its name alone.

[sccache configuration](https://github.com/mozilla/sccache/blob/v0.20.1/docs/Configuration.md) supports a cache-size bound and finite daemon idle timeout. Its [0.20.1 statistics implementation](https://github.com/mozilla/sccache/blob/v0.20.1/src/commands.rs) returns mostly empty stats when the daemon is absent, without starting one. Do not infer a cache hit rate from an empty session or set idle timeout zero by default.

### A useful additional tool: Hyperfine

[Hyperfine 2.0.0](https://github.com/sharkdp/hyperfine/releases/tag/v2.0.0) adds peak memory metrics and exports JSON schema 2. It now runs benchmark commands directly by default, although setup/prepare/cleanup hooks still use a shell. Record tool versions, representative input classes, compression ratio, elapsed time, peak memory, scratch usage, restore hashes and metadata fidelity. Test hot/cold data and existing versus new backup repositories separately. A fast compression result without lossless restoration is not a winner.

The catalog does not claim that these measurements have already been made. Runtime evidence belongs in the implementation's validation receipts. Keep project-compatible Cargo, pnpm and uv versions unless a verified update is part of the task.

## Exact upstream versions reviewed

The following official latest-release records were read on 2026-11-29. These are source/release review points, not a claim that every binary has been installed or tested on every supported platform.

| Tool | Version | License | Release |
|---|---|---|---|
| Worktrunk | 0.83.0 | MIT OR Apache-2.0 | [Official release](https://github.com/max-sixty/worktrunk/releases/tag/v0.83.0) |
| Agentdisk | 0.3.1 | MIT OR Apache-2.0 | [Official release](https://github.com/laaielichter/Agentdisk/releases/tag/v0.3.1) |
| Kondo | 0.9 | MIT | [Official release](https://github.com/tbillington/kondo/releases/tag/v0.9) |
| Czkawka CLI | 12.0.2 | MIT | [Official release](https://github.com/qarmin/czkawka/releases/tag/12.0.2) |
| Dust | 1.2.8 | Apache-2.0 | [Official release](https://github.com/bootandy/dust/releases/tag/v1.2.8) |
| git-sizer | 1.6.0 | MIT | [Official release](https://github.com/github/git-sizer/releases/tag/v1.6.0) |
| sccache | 0.20.1 | Apache-2.0 | [Official release](https://github.com/mozilla/sccache/releases/tag/v0.20.1) |
| dua | 3.0.3 | MIT | [Official release](https://github.com/Byron/dua-cli/releases/tag/v3.0.3) |
| Hyperfine | 2.0.0 | MIT OR Apache-2.0 | [Official release](https://github.com/sharkdp/hyperfine/releases/tag/v2.0.0) |

Distributing another tool's binary requires preserving its upstream license notices and checking bundled-component terms. StorageGuard currently invokes separately configured executables rather than bundling these tools.
