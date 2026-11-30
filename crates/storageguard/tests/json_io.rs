use serde_json::{Value, json};
use std::{
    fs::{self, File, OpenOptions},
    io::{Seek, SeekFrom},
};
use storageguard::{MAX_JSON_BYTES, digest, hash_file, read_json, read_json_file};

#[test]
fn public_readers_preserve_complete_json_and_hashes_across_buffer_boundaries() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("input.json");
    fs::write(&path, []).unwrap();
    assert_eq!(hash_file(&path).unwrap(), digest(&[]));
    assert!(read_json::<Value>(&path).is_err());

    for length in [2, 3, 65535, 65536, 65537, 131071, 131072, 131073] {
        let mut bytes = vec![b'x'; length];
        bytes[0] = b'"';
        bytes[length - 1] = b'"';
        fs::write(&path, &bytes).unwrap();
        let expected = "x".repeat(length - 2);
        assert_eq!(read_json::<String>(&path).unwrap(), expected);
        assert_eq!(
            read_json_file::<String>(File::open(&path).unwrap()).unwrap(),
            expected
        );
        assert_eq!(hash_file(&path).unwrap(), digest(&bytes));
    }
}

#[test]
fn json_reader_uses_the_open_handle_when_its_original_path_is_replaced() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("input.json");
    let original = json!({"selected":"original handle"});
    fs::write(&path, serde_json::to_vec(&original).unwrap()).unwrap();
    let held = File::open(&path).unwrap();
    fs::rename(&path, temp.path().join("renamed.json")).unwrap();
    let replacement = json!({"selected":"replacement path"});
    fs::write(&path, serde_json::to_vec(&replacement).unwrap()).unwrap();

    assert_eq!(read_json_file::<Value>(held).unwrap(), original);
    assert_eq!(read_json::<Value>(&path).unwrap(), replacement);
}

#[test]
fn json_reader_rejects_a_valid_suffix_instead_of_accepting_a_partial_file() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("input.json");
    fs::write(&path, b" true").unwrap();
    let mut file = File::open(&path).unwrap();
    file.seek(SeekFrom::Start(1)).unwrap();
    assert_eq!(
        read_json_file::<bool>(file).unwrap_err().to_string(),
        "JSON input changed while reading"
    );

    fs::write(&path, b"true false").unwrap();
    assert!(read_json::<bool>(&path).is_err());
}

#[test]
fn oversized_json_is_rejected_before_consuming_the_open_file() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("oversized.json");
    fs::write(&path, b"null").unwrap();
    OpenOptions::new()
        .write(true)
        .open(&path)
        .unwrap()
        .set_len(MAX_JSON_BYTES + 1)
        .unwrap();
    let file = File::open(&path).unwrap();
    let mut same_cursor = file.try_clone().unwrap();

    assert_eq!(
        read_json_file::<Value>(file).unwrap_err().to_string(),
        "JSON input exceeds 64 MiB"
    );
    assert_eq!(same_cursor.stream_position().unwrap(), 0);
}
