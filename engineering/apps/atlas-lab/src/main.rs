use atlas_lab::journal::Journal;
use std::path::Path;

fn local_review_args(
    mut args: impl Iterator<Item = std::ffi::OsString>,
    usage: &'static str,
) -> Result<(std::ffi::OsString, bool), &'static str> {
    let path = args.next().ok_or(usage)?;
    let fingerprint = match args.next().as_deref() {
        None => false,
        Some(flag) if flag == "--include-fingerprint" => true,
        _ => return Err(usage),
    };
    if args.next().is_some() || path == "--include-fingerprint" {
        return Err(usage);
    }
    Ok((path, fingerprint))
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut raw = std::env::args_os();
    raw.next();
    let cmd = raw.next();
    if cmd.as_deref()
        == Some(std::ffi::OsStr::new(
            atlas_lab::constellation_codex_stdio::PEER_COMMAND,
        ))
    {
        let mode = raw
            .next()
            .and_then(|value| value.into_string().ok())
            .ok_or("Invalid synthetic peer mode")?;
        if raw.next().is_some() {
            return Err("Invalid synthetic peer mode".into());
        }
        atlas_lab::constellation_codex_stdio::synthetic_peer(&mode)?;
        return Ok(());
    }
    if cmd.as_deref() == Some(std::ffi::OsStr::new("verify-constellation-codex-stdio")) {
        if raw.next().is_some() {
            return Err(
                "Usage: atlas-lab verify-constellation-codex-stdio (built-in synthetic child only)"
                    .into(),
            );
        }
        let fixture = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?
            .block_on(atlas_lab::constellation_codex_stdio::verify())?;
        println!("{}", serde_json::to_string_pretty(&fixture)?);
        return Ok(());
    }
    if cmd.as_deref() == Some(std::ffi::OsStr::new("verify-continuity-artifact-backup")) {
        let (path, fingerprint) = local_review_args(
            raw,
            "Usage: atlas-lab verify-continuity-artifact-backup ARCHIVE.athart [--include-fingerprint]",
        )?;
        let receipt = atlas_lab::continuity_archive::verify_file(Path::new(&path), fingerprint)?;
        println!("{}", serde_json::to_string_pretty(&receipt)?);
        return Ok(());
    }
    if cmd.as_deref() == Some(std::ffi::OsStr::new("verify-constellation-chat-selection")) {
        if raw.next().is_some() {
            return Err("Usage: atlas-lab verify-constellation-chat-selection (built-in synthetic fixture only)".into());
        }
        let proof = atlas_lab::constellation_chat_selection::verify_synthetic_selection()?;
        println!("{}", serde_json::to_string_pretty(&proof)?);
        return Ok(());
    }
    if cmd.as_deref()
        == Some(std::ffi::OsStr::new(
            "verify-constellation-codex-projection",
        ))
    {
        if raw.next().is_some() {
            return Err("Usage: atlas-lab verify-constellation-codex-projection (built-in synthetic fixture only)".into());
        }
        let proof = atlas_lab::constellation_codex_projection::verify_synthetic_projection()
            .map_err(|_| "Synthetic Codex projection proof failed")?;
        println!("{}", serde_json::to_string_pretty(&proof)?);
        return Ok(());
    }
    if cmd.as_deref() == Some(std::ffi::OsStr::new("review-constellation-v7")) {
        const USAGE: &str =
            "Usage: atlas-lab review-constellation-v7 EXPORT.json[.gz] [--include-fingerprint]";
        let (path, fingerprint) = local_review_args(raw, USAGE)?;
        let report = atlas_lab::constellation_review::review_file(Path::new(&path), fingerprint)?;
        println!("{}", serde_json::to_string_pretty(&report)?);
        return Ok(());
    }
    if cmd.as_deref() == Some(std::ffi::OsStr::new("stage-constellation-projects")) {
        let paths: Vec<_> = raw.take(5).collect();
        if paths.len() != 4 {
            return Err("Usage: atlas-lab stage-constellation-projects EXPORT RECIPE CURRENT_PROJECTS NEW_CANDIDATE".into());
        }
        let receipt = atlas_lab::constellation_project_stage::stage(
            Path::new(&paths[0]),
            Path::new(&paths[1]),
            Path::new(&paths[2]),
            Path::new(&paths[3]),
        )?;
        println!("{}", serde_json::to_string_pretty(&receipt)?);
        return Ok(());
    }
    let args: Vec<String> = std::env::args().collect();
    if args.len() == 4 && args[1] == "show-experiment" {
        let id: i64 = args[3].parse()?;
        let run = Journal::read_run(Path::new(&args[2]), id)?;
        println!(
            "{}",
            serde_json::to_string_pretty(&serde_json::json!({"experiment_id":id,"run":run}))?
        );
        return Ok(());
    }
    if args.len() == 5 && args[1] == "serve-unified" {
        return tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()?
            .block_on(atlas_lab::server::serve_unified(
                args[2].clone().into(),
                args[3].clone().into(),
                args[4].clone().into(),
            ));
    }
    if args.len() == 4 && args[1] == "serve-athena" {
        return tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()?
            .block_on(atlas_lab::server::serve_athena(
                args[2].clone().into(),
                args[3].clone().into(),
            ));
    }
    if args.len() == 4 && args[1] == "review-upstream" {
        let source = atlas_lab::upstream_reviews::Source::parse(&args[3])?;
        let (accepted, receipt) = atlas_lab::upstream_reviews::review(
            &atlas_lab::upstream_reviews::PublicClient::new()?,
            source,
            Path::new(&args[2]),
        )?;
        println!("{}", serde_json::to_string_pretty(&receipt)?);
        if !accepted {
            return Err(
                "No new upstream observation; failure or cooldown receipt printed above".into(),
            );
        }
        return Ok(());
    }
    if args.len() >= 4 && args[1] == "collect-modrinth-versions" {
        let ids = &args[3..];
        atlas_lab::modrinth_versions::versions_url(ids)?;
        let mut store = atlas_lab::snapshots::SnapshotStore::open(Path::new(&args[2]))?;
        match atlas_lab::modrinth::PublicClient::new()?.versions(ids) {
            Ok(batch) => {
                let generations = store.save_modrinth_versions(&batch)?;
                #[derive(serde::Serialize)]
                struct Receipt {
                    generations: Vec<(String, i64)>,
                    batch: atlas_lab::modrinth_versions::VersionBatch,
                    scope: &'static str,
                }
                println!(
                    "{}",
                    serde_json::to_string_pretty(&Receipt {
                        generations,
                        batch,
                        scope: "bounded public version metadata; file links retained only, no downloads or execution; CLI lane, not queued UI coverage"
                    })?
                );
                return Ok(());
            }
            Err(error) => {
                store.record_version_failure(ids)?;
                return Err(error);
            }
        }
    }
    if args.len() >= 4 && args[1] == "collect-modrinth-batch" {
        let ids = &args[3..];
        atlas_lab::modrinth::projects_url(ids)?;
        let mut store = atlas_lab::snapshots::SnapshotStore::open(Path::new(&args[2]))?;
        match atlas_lab::modrinth::PublicClient::new()?.projects(ids) {
            Ok(batch) => {
                let generations = store.save_modrinth_batch(&batch)?;
                println!(
                    "{}",
                    serde_json::to_string_pretty(
                        &serde_json::json!({"generations":generations,"batch":batch,"scope":"bounded public project projection; missing IDs explicit, not a complete content collector"})
                    )?
                );
                return Ok(());
            }
            Err(error) => {
                store.record_batch_failure(ids)?;
                return Err(error);
            }
        }
    }
    if args.len() == 3 && args[1] == "storage-lab" {
        println!(
            "{}",
            serde_json::to_string_pretty(&atlas_lab::storage_lab::run(Path::new(&args[2]))?)?
        );
        return Ok(());
    }
    if args.len() == 3 && matches!(args[1].as_str(), "serve" | "serve-candidate") {
        return tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()?
            .block_on(async {
                if args[1] == "serve-candidate" {
                    atlas_lab::server::serve_candidate(args[2].clone().into()).await
                } else {
                    atlas_lab::server::serve(args[2].clone().into()).await
                }
            });
    }
    if args.len() == 4 && args[1] == "collect-modrinth-raw" {
        atlas_lab::modrinth::project_url(&args[2])?;
        let mut store = atlas_lab::snapshots::SnapshotStore::open(Path::new(&args[3]))?;
        match atlas_lab::modrinth::PublicClient::new()?.project_record(&args[2]) {
            Ok(record) => {
                let generation = store.save_modrinth_project_record(&args[2], &record)?;
                println!(
                    "{}",
                    serde_json::to_string_pretty(
                        &serde_json::json!({"generation":generation.to_string(),"project_id":record.project().id,"payload_bytes":record.raw_json().len(),"payload_sha256":atlas_lab::build_identity::sha256_hex(record.raw_json().as_bytes()),"scope":"Complete received single public project JSON retained locally; not all project content. Optional CLI lane, no queued UI or account coverage."})
                    )?
                );
                return Ok(());
            }
            Err(error) => {
                store.record_project_raw_failure(&args[2])?;
                return Err(error);
            }
        }
    }
    if args.len() == 4 && args[1] == "collect-modrinth" {
        atlas_lab::modrinth::project_url(&args[2])?;
        let mut store = atlas_lab::snapshots::SnapshotStore::open(Path::new(&args[3]))?;
        match atlas_lab::modrinth::PublicClient::new()?.project(&args[2]) {
            Ok(project) => {
                let generation = store.save_modrinth(&args[2], &project)?;
                println!(
                    "{}",
                    serde_json::to_string_pretty(
                        &serde_json::json!({"generation":generation,"project":project,"scope":"one public project metadata projection; not all project content"})
                    )?
                );
                return Ok(());
            }
            Err(error) => {
                store.record_failure(&args[2])?;
                return Err(error);
            }
        }
    }
    if args.len() == 3 && args[1] == "modrinth-project" {
        let project = atlas_lab::modrinth::PublicClient::new()?.project(&args[2])?;
        println!("{}", serde_json::to_string_pretty(&project)?);
        return Ok(());
    }
    if args.len() != 3 || args[1] != "dedup-lab" {
        eprintln!(
            "Usage: atlas-lab show-experiment EXISTING.sqlite POSITIVE_ID\n       atlas-lab verify-continuity-artifact-backup ARCHIVE.athart [--include-fingerprint]\n       atlas-lab review-constellation-v7 EXPORT.json[.gz] [--include-fingerprint]\n       atlas-lab verify-constellation-chat-selection\n       atlas-lab verify-constellation-codex-projection\n       atlas-lab verify-constellation-codex-stdio\n       atlas-lab serve-athena OUTPUT.sqlite VERIFIED_PACKAGE_DIRECTORY\n       atlas-lab review-upstream OUTPUT.sqlite rustsec|hls|serde-json\n       atlas-lab collect-modrinth-versions OUTPUT.sqlite CANONICAL_VERSION_ID...\n       atlas-lab serve OUTPUT.sqlite\n       atlas-lab serve-candidate OUTPUT.sqlite (isolated validated-raw overview)\n       atlas-lab storage-lab NEW_DIRECTORY\n       atlas-lab collect-modrinth-batch OUTPUT.sqlite CANONICAL_ID...\n       atlas-lab modrinth-project ID_OR_SLUG\n       atlas-lab collect-modrinth ID_OR_SLUG OUTPUT.sqlite\n       atlas-lab collect-modrinth-raw ID_OR_SLUG OUTPUT.sqlite (complete received public JSON)\n       atlas-lab dedup-lab OUTPUT.sqlite\nRuns a built-in generated-workload experiment only. No downloads or deployment."
        );
        std::process::exit(2);
    }
    let run = atlas_lab::experiment_runner::run_builtin(|| false)?;
    let policy = atlas_lab::experiment_runner::policy();
    let mut journal = Journal::open(Path::new(&args[2]))?;
    let id = journal.record_run(&run)?;
    println!(
        "{}",
        serde_json::to_string_pretty(&serde_json::json!({
            "experiment_id": id,
            "evidence": run.evidence,
            "decision": run.decision,
            "acceptance_policy": policy.snapshot(),
            "limitations": run.limitations,
            "run": run
        }))?
    );
    if !run.completed {
        return Err(
            "Bounded experiment did not complete; full run retained under experiment_id".into(),
        );
    }
    Ok(())
}
