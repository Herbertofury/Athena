pub mod backup;
pub mod config;
pub mod fsutil;
pub mod plan;
pub mod scan;
pub mod tools;

use anyhow::{Context, Result, ensure};
use fsutil::{SafeRoot, snapshot_std_file};
use serde::{Serialize, de::DeserializeOwned};
use sha2::{Digest, Sha256};
use std::{
    io::{Read, Write},
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};

pub const SCHEMA_VERSION: u32 = 1;
pub const STATE_DIR: &str = ".storageguard";
pub const MAX_JSON_BYTES: u64 = 64 * 1024 * 1024;
pub static CANCELLED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
pub fn cancelled() -> bool {
    CANCELLED.load(std::sync::atomic::Ordering::Relaxed)
}

pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

pub fn digest(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

pub fn hash_json(value: &impl Serialize) -> Result<String> {
    Ok(digest(&serde_json::to_vec(value)?))
}

pub fn read_json<T: DeserializeOwned>(path: &Path) -> Result<T> {
    let (parent, leaf) = SafeRoot::open_parent(&std::path::absolute(path)?)?;
    let file = parent
        .read_regular_file(&leaf)
        .with_context(|| format!("read {}", path.display()))?;
    read_json_file(file).with_context(|| format!("parse {}", path.display()))
}

/// Parse a bounded, stable regular file already opened through a trusted
/// capability. All identity/size checks refer to this same handle.
pub fn read_json_file<T: DeserializeOwned>(mut file: std::fs::File) -> Result<T> {
    let before = snapshot_std_file(&file)?;
    ensure!(
        before.kind == fsutil::EntryKind::File,
        "JSON input is not a regular file"
    );
    ensure!(before.len <= MAX_JSON_BYTES, "JSON input exceeds 64 MiB");
    let mut bytes = Vec::with_capacity(before.len as usize);
    let mut block = [0u8; 64 * 1024];
    loop {
        ensure!(!cancelled(), "JSON read cancelled");
        let remaining = (MAX_JSON_BYTES + 1 - bytes.len() as u64) as usize;
        let limit = remaining.min(block.len());
        let n = file.read(&mut block[..limit])?;
        if n == 0 {
            break;
        }
        bytes.extend_from_slice(&block[..n]);
        ensure!(
            bytes.len() as u64 <= MAX_JSON_BYTES,
            "JSON input exceeds 64 MiB"
        );
    }
    ensure!(
        before == snapshot_std_file(&file)? && bytes.len() as u64 == before.len,
        "JSON input changed while reading"
    );
    Ok(serde_json::from_slice(&bytes)?)
}

/// New evidence files are never silently overwritten. A write failure leaves a
/// visible incomplete file and returns an error; it never authorizes execution.
pub fn write_new_json(path: &Path, value: &impl Serialize) -> Result<()> {
    let (parent, leaf) = SafeRoot::open_parent(&std::path::absolute(path)?)?;
    let mut f = parent
        .create_file_new(&leaf)
        .with_context(|| format!("create new evidence {}", path.display()))?;
    {
        let mut writer = std::io::BufWriter::with_capacity(64 * 1024, &mut f);
        serde_json::to_writer_pretty(&mut writer, value)?;
        writer.write_all(b"\n")?;
        writer.flush()?;
    }
    f.sync_all()?;
    parent.sync_parent(&leaf)?;
    Ok(())
}

pub fn hash_file(path: &Path) -> Result<String> {
    let (parent, leaf) = SafeRoot::open_parent(&std::path::absolute(path)?)?;
    let mut file = parent.read_regular_file(&leaf)?;
    let before = snapshot_std_file(&file)?;
    let mut hasher = Sha256::new();
    let mut block = [0u8; 128 * 1024];
    let mut total = 0u64;
    loop {
        ensure!(!cancelled(), "file hashing cancelled");
        let n = file.read(&mut block)?;
        if n == 0 {
            break;
        }
        total = total.checked_add(n as u64).context("file size overflow")?;
        ensure!(total <= before.len, "file grew while hashing");
        hasher.update(&block[..n]);
    }
    ensure!(
        before == snapshot_std_file(&file)? && total == before.len,
        "file changed while hashing"
    );
    Ok(hex::encode(hasher.finalize()))
}
