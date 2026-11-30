pub mod backup;
pub mod config;
pub mod fsutil;
pub mod native_path;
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
    let bytes = read_json_bytes(&mut file, before.len)?;
    ensure!(
        before == snapshot_std_file(&file)? && bytes.len() as u64 == before.len,
        "JSON input changed while reading"
    );
    Ok(serde_json::from_slice(&bytes)?)
}

fn read_json_bytes(file: &mut impl Read, expected_len: u64) -> Result<Vec<u8>> {
    let mut bytes = Vec::with_capacity(expected_len as usize);
    let mut block = [0u8; 64 * 1024];
    loop {
        ensure!(!cancelled(), "JSON read cancelled");
        // Bound work to the observed size plus one growth-detection byte, not
        // the global size cap when a small file is continuously appended to.
        let remaining = (expected_len + 1 - bytes.len() as u64) as usize;
        let limit = remaining.min(block.len());
        let n = file.read(&mut block[..limit])?;
        if n == 0 {
            break;
        }
        let length = bytes.len() as u64 + n as u64;
        ensure!(length <= MAX_JSON_BYTES, "JSON input exceeds 64 MiB");
        ensure!(length <= expected_len, "JSON input changed while reading");
        bytes.extend_from_slice(&block[..n]);
    }
    Ok(bytes)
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
    let total = update_file_hash(&mut file, before.len, &mut hasher)?;
    ensure!(
        before == snapshot_std_file(&file)? && total == before.len,
        "file changed while hashing"
    );
    Ok(hex::encode(hasher.finalize()))
}

fn update_file_hash(file: &mut impl Read, expected_len: u64, hasher: &mut Sha256) -> Result<u64> {
    let mut block = [0u8; 128 * 1024];
    let mut total = 0u64;
    loop {
        ensure!(!cancelled(), "file hashing cancelled");
        let limit = (expected_len - total)
            .saturating_add(1)
            .min(block.len() as u64) as usize;
        let n = file.read(&mut block[..limit])?;
        if n == 0 {
            break;
        }
        total = total.checked_add(n as u64).context("file size overflow")?;
        ensure!(total <= expected_len, "file grew while hashing");
        hasher.update(&block[..n]);
    }
    Ok(total)
}

#[cfg(test)]
mod io_bound_tests {
    use super::*;
    use std::io::{self, Seek};

    struct EndlessInput {
        consumed: usize,
        budget: usize,
        max_chunk: usize,
    }

    impl Read for EndlessInput {
        fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
            let n = buffer.len().min(self.max_chunk);
            self.consumed += n;
            if self.consumed > self.budget {
                return Err(io::Error::other(
                    "test guard: consumed beyond observed size plus one",
                ));
            }
            buffer[..n].fill(b' ');
            Ok(n)
        }
    }

    #[test]
    fn growing_json_stops_after_one_extra_byte_even_with_short_reads() {
        for expected_len in [0, 1, 65535, 65536, 65537, 131073] {
            for max_chunk in [1, 7, usize::MAX] {
                let mut input = EndlessInput {
                    consumed: 0,
                    budget: expected_len + 1,
                    max_chunk,
                };
                let error = read_json_bytes(&mut input, expected_len as u64).unwrap_err();
                assert_eq!(error.to_string(), "JSON input changed while reading");
                assert_eq!(input.consumed, expected_len + 1);
            }
        }
    }

    #[test]
    fn growing_hash_stops_after_one_extra_byte_even_with_short_reads() {
        for expected_len in [0, 1, 65535, 65536, 65537, 131071, 131072, 131073] {
            for max_chunk in [1, 7, usize::MAX] {
                let mut input = EndlessInput {
                    consumed: 0,
                    budget: expected_len + 1,
                    max_chunk,
                };
                let error = update_file_hash(&mut input, expected_len as u64, &mut Sha256::new())
                    .unwrap_err();
                assert_eq!(error.to_string(), "file grew while hashing");
                assert_eq!(input.consumed, expected_len + 1);
            }
        }
    }

    #[test]
    fn short_reads_preserve_every_byte_and_the_complete_digest() {
        struct ShortInput<'a>(&'a [u8], usize);
        impl Read for ShortInput<'_> {
            fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
                let limit = buffer.len().min(self.1);
                self.0.read(&mut buffer[..limit])
            }
        }
        let bytes: Vec<u8> = (0..131073).map(|n| (n % 251) as u8).collect();
        for chunk in [1, 7, 65535] {
            let actual =
                read_json_bytes(&mut ShortInput(&bytes, chunk), bytes.len() as u64).unwrap();
            assert_eq!(actual, bytes);
            let mut hasher = Sha256::new();
            let total = update_file_hash(
                &mut ShortInput(&bytes, chunk),
                bytes.len() as u64,
                &mut hasher,
            )
            .unwrap();
            assert_eq!(total, bytes.len() as u64);
            assert_eq!(hex::encode(hasher.finalize()), digest(&bytes));
        }
    }

    #[test]
    fn files_appended_after_observation_are_not_consumed_past_the_growth_probe() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("growing.json");
        for hash in [false, true] {
            std::fs::write(&path, vec![b' '; 65537]).unwrap();
            let mut file = std::fs::File::open(&path).unwrap();
            let expected_len = file.metadata().unwrap().len();
            std::fs::OpenOptions::new()
                .append(true)
                .open(&path)
                .unwrap()
                .write_all(&[b' '; 4096])
                .unwrap();

            let error = if hash {
                update_file_hash(&mut file, expected_len, &mut Sha256::new()).unwrap_err()
            } else {
                read_json_bytes(&mut file, expected_len).unwrap_err()
            };
            assert_eq!(
                error.to_string(),
                if hash {
                    "file grew while hashing"
                } else {
                    "JSON input changed while reading"
                }
            );
            assert_eq!(file.stream_position().unwrap(), expected_len + 1);
        }
    }

    #[test]
    fn underlying_read_errors_are_preserved() {
        struct FailedInput(io::ErrorKind);
        impl Read for FailedInput {
            fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
                Err(io::Error::from(self.0))
            }
        }
        for kind in [io::ErrorKind::Interrupted, io::ErrorKind::PermissionDenied] {
            for error in [
                read_json_bytes(&mut FailedInput(kind), 1).unwrap_err(),
                update_file_hash(&mut FailedInput(kind), 1, &mut Sha256::new()).unwrap_err(),
            ] {
                assert_eq!(error.downcast_ref::<io::Error>().unwrap().kind(), kind);
            }
        }
    }

    #[test]
    fn cancellation_stops_before_and_between_reads_in_an_isolated_process() {
        const CHILD: &str = "STORAGEGUARD_BOUNDED_IO_CANCELLATION_TEST";
        if std::env::var_os(CHILD).is_none() {
            let output = std::process::Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "io_bound_tests::cancellation_stops_before_and_between_reads_in_an_isolated_process",
                    "--test-threads=1",
                ])
                .env(CHILD, "1")
                .output()
                .unwrap();
            assert!(
                output.status.success(),
                "child failed: stdout={} stderr={}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
            return;
        }

        struct CancellingInput(usize);
        impl Read for CancellingInput {
            fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
                assert_eq!(self.0, 0, "read continued after cancellation");
                self.0 += 1;
                buffer[0] = b' ';
                CANCELLED.store(true, std::sync::atomic::Ordering::Relaxed);
                Ok(1)
            }
        }
        for initially_cancelled in [false, true] {
            for hash in [false, true] {
                CANCELLED.store(initially_cancelled, std::sync::atomic::Ordering::Relaxed);
                let mut input = CancellingInput(0);
                let error = if hash {
                    update_file_hash(&mut input, 2, &mut Sha256::new()).unwrap_err()
                } else {
                    read_json_bytes(&mut input, 2).unwrap_err()
                };
                assert_eq!(
                    error.to_string(),
                    if hash {
                        "file hashing cancelled"
                    } else {
                        "JSON read cancelled"
                    }
                );
                assert_eq!(input.0, usize::from(!initially_cancelled));
            }
        }
    }
}
