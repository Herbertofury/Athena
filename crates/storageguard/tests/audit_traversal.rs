use std::{fs, path::PathBuf};
use storageguard::{config::Config, fsutil::EntryKind, scan};

#[test]
fn overlapping_selections_preserve_full_sorted_inventory_and_hashes() {
    let temp = tempfile::tempdir().unwrap();
    let dev = temp.path().join("dev");
    let mut path = dev.join("tree");
    fs::create_dir_all(&path).unwrap();
    for _ in 0..24 {
        for name in ["z", "a", "é", "空"] {
            fs::write(path.join(name), b"abc").unwrap();
        }
        path.push("n");
        fs::create_dir(&path).unwrap();
    }
    let config = Config::new("scan fixture".into(), &dev, None).unwrap();
    let whole = scan::audit(&config, &["tree".into()], true, 1000).unwrap();
    let overlapping = scan::audit(
        &config,
        &[
            "tree/n/n".into(),
            "tree".into(),
            "tree/n".into(),
            "tree".into(),
        ],
        true,
        1000,
    )
    .unwrap();
    assert!(whole.complete);
    assert_eq!(whole.entries.len(), 121);
    assert_eq!(whole.logical_file_bytes, 288);
    assert_eq!(
        serde_json::to_value(&whole).unwrap(),
        serde_json::to_value(&overlapping).unwrap()
    );
    for pair in whole.entries.windows(2) {
        assert!(pair[0].path < pair[1].path);
    }
    for entry in &whole.entries {
        if entry.snapshot.kind == EntryKind::File {
            assert_eq!(
                entry.snapshot.sha256.as_deref(),
                Some("ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad")
            );
        }
    }
}

#[test]
fn deep_trees_resume_evicted_handles_without_losing_entries() {
    let temp = tempfile::tempdir().unwrap();
    let dev = temp.path().join("dev");
    fs::create_dir(&dev).unwrap();
    let mut path = dev.clone();
    // Exceeds the descriptor cache while remaining below Windows path limits.
    // Each parent has a late sibling, so evicted frames must resume correctly.
    for _ in 0..80 {
        fs::write(path.join("z"), b"tail").unwrap();
        path.push("a");
        fs::create_dir(&path).unwrap();
    }
    let config = Config::new("deep scan fixture".into(), &dev, None).unwrap();
    let report = scan::audit(&config, &[], true, 1000).unwrap();
    assert!(report.complete, "{:?}", report.errors);
    assert_eq!(report.entries.len(), 160);
    assert_eq!(report.logical_file_bytes, 320);
    assert_eq!(
        report
            .entries
            .iter()
            .filter(|entry| entry.snapshot.kind == EntryKind::File)
            .count(),
        80
    );
}

#[test]
fn entry_limit_marks_partial_audit_and_preserves_exact_inventory_prefix() {
    let temp = tempfile::tempdir().unwrap();
    let dev = temp.path().join("dev");
    fs::create_dir(&dev).unwrap();
    for i in 0..100 {
        fs::write(dev.join(format!("{i:03}")), [i as u8]).unwrap();
    }
    let config = Config::new("limit fixture".into(), &dev, None).unwrap();
    let report = scan::audit(&config, &[], true, 37).unwrap();
    assert!(!report.complete);
    assert_eq!(report.entries.len(), 37);
    assert_eq!(report.errors.len(), 1);
    assert_eq!(report.errors[0].path, PathBuf::from("037"));
    assert!(report.errors[0].reason.contains("entry limit"));
    assert_eq!(report.logical_file_bytes, 37);
}

#[test]
fn restore_comparison_includes_nested_reserved_names() {
    let temp = tempfile::tempdir().unwrap();
    let dev = temp.path().join("dev");
    let names = [
        "nested/.git/config",
        "nested/.storageguard/private.json",
        "nested/.storageguard.json",
    ];
    for tree in ["source", "restored"] {
        for name in names {
            let path = dev.join(tree).join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, b"identical").unwrap();
        }
    }
    let config = Config::new("reserved restore fixture".into(), &dev, None).unwrap();
    let compare = || scan::compare(&config, "source".as_ref(), "restored".as_ref(), 100).unwrap();
    let equal = compare();
    assert!(equal.complete && equal.content_equal);
    assert_eq!(equal.matched_files, names.len());
    for name in names {
        let path = dev.join("restored").join(name);
        fs::write(&path, b"different").unwrap();
        let changed = compare();
        assert!(changed.complete);
        assert!(!changed.content_equal);
        assert_eq!(changed.matched_files, names.len() - 1);
        assert_eq!(changed.differences.len(), 1);
        assert_eq!(changed.differences[0].path, PathBuf::from(name));
        fs::write(path, b"identical").unwrap();
    }
}

#[test]
fn restore_comparison_preserves_mixed_difference_order() {
    let temp = tempfile::tempdir().unwrap();
    let dev = temp.path().join("dev");
    fs::create_dir_all(dev.join("source/c-kind")).unwrap();
    fs::create_dir_all(dev.join("restored")).unwrap();
    fs::write(dev.join("source/a-missing"), b"missing").unwrap();
    fs::write(dev.join("source/b-different"), b"before").unwrap();
    fs::write(dev.join("restored/b-different"), b"after").unwrap();
    fs::write(dev.join("restored/c-kind"), b"file not directory").unwrap();
    for tree in ["source", "restored"] {
        fs::write(dev.join(tree).join("z-same"), b"same").unwrap();
    }
    for name in ["0-extra", "y-extra"] {
        fs::write(dev.join("restored").join(name), b"unexpected").unwrap();
    }
    let config = Config::new("mixed restore fixture".into(), &dev, None).unwrap();
    let report = scan::compare(&config, "source".as_ref(), "restored".as_ref(), 100).unwrap();
    assert!(report.complete);
    assert!(!report.content_equal);
    assert_eq!(report.matched_files, 1);
    let actual: Vec<_> = report
        .differences
        .iter()
        .map(|issue| (issue.path.as_path(), issue.reason.as_str()))
        .collect();
    let expected = [
        ("a-missing", "missing from restored tree"),
        ("b-different", "entry kind or file content differs"),
        ("c-kind", "entry kind or file content differs"),
        ("0-extra", "unexpected entry in restored tree"),
        ("y-extra", "unexpected entry in restored tree"),
    ];
    assert_eq!(
        actual,
        expected
            .iter()
            .map(|(path, reason)| (std::path::Path::new(path), *reason))
            .collect::<Vec<_>>()
    );
}

#[test]
fn restore_comparison_retains_both_incomplete_scan_errors() {
    let temp = tempfile::tempdir().unwrap();
    let dev = temp.path().join("dev");
    for tree in ["source", "restored"] {
        fs::create_dir_all(dev.join(tree)).unwrap();
        for name in ["a", "b"] {
            fs::write(dev.join(tree).join(name), b"same").unwrap();
        }
    }
    let config = Config::new("partial restore fixture".into(), &dev, None).unwrap();
    let report = scan::compare(&config, "source".as_ref(), "restored".as_ref(), 1).unwrap();
    assert!(!report.complete);
    assert!(!report.content_equal);
    assert_eq!(report.matched_files, 1);
    assert_eq!(report.differences.len(), 2);
    for issue in &report.differences {
        assert_eq!(issue.path, PathBuf::from("b"));
        assert!(issue.reason.contains("entry limit"));
    }
}

#[test]
fn explicit_entry_limit_includes_protected_paths() {
    let temp = tempfile::tempdir().unwrap();
    let dev = temp.path().join("dev");
    fs::create_dir(&dev).unwrap();
    let mut config = Config::new("protected limit fixture".into(), &dev, None).unwrap();
    for i in 0..10 {
        let path = dev.join(format!("{i:03}"));
        fs::write(&path, b"excluded").unwrap();
        storageguard::config::set_path_list(&mut config, "exclusion", true, &path).unwrap();
    }
    let report = scan::audit(&config, &[], false, 1).unwrap();
    assert!(!report.complete);
    assert!(report.entries.is_empty());
    assert_eq!(report.skipped.len(), 1);
    assert_eq!(report.errors.len(), 1);
    assert_eq!(report.errors[0].path, PathBuf::from("001"));
    assert!(report.errors[0].reason.contains("entry limit"));
}

#[cfg(unix)]
#[test]
fn explicit_entry_limit_includes_failed_paths() {
    use std::os::unix::fs::symlink;
    let temp = tempfile::tempdir().unwrap();
    let dev = temp.path().join("dev");
    fs::create_dir(&dev).unwrap();
    for i in 0..10 {
        symlink(temp.path(), dev.join(format!("{i:03}"))).unwrap();
    }
    let config = Config::new("error limit fixture".into(), &dev, None).unwrap();
    let report = scan::audit(&config, &[], false, 1).unwrap();
    assert!(!report.complete);
    assert!(report.entries.is_empty());
    assert_eq!(report.errors.len(), 2);
    assert_eq!(report.errors[0].path, PathBuf::from("000"));
    assert_eq!(report.errors[1].path, PathBuf::from("001"));
    assert!(report.errors[1].reason.contains("entry limit"));
}

#[cfg(unix)]
#[test]
fn held_parent_traversal_does_not_follow_child_links() {
    use std::os::unix::fs::symlink;
    let temp = tempfile::tempdir().unwrap();
    let dev = temp.path().join("dev");
    let outside = temp.path().join("outside");
    fs::create_dir_all(dev.join("tree")).unwrap();
    fs::create_dir(&outside).unwrap();
    fs::write(outside.join("unique"), b"protected bytes").unwrap();
    fs::write(dev.join("tree/plain"), b"regular").unwrap();
    symlink(&outside, dev.join("tree/linked")).unwrap();
    let config = Config::new("nofollow fixture".into(), &dev, None).unwrap();
    let report = scan::audit(&config, &["tree".into()], true, 100).unwrap();
    assert!(!report.complete);
    assert_eq!(report.entries.len(), 2);
    assert_eq!(report.logical_file_bytes, 7);
    assert_eq!(report.errors[0].path, PathBuf::from("tree/linked"));
    assert!(
        !report
            .entries
            .iter()
            .any(|entry| entry.path.ends_with("unique"))
    );
    assert_eq!(
        fs::read(outside.join("unique")).unwrap(),
        b"protected bytes"
    );
}

#[cfg(windows)]
#[test]
fn explicit_case_aliases_are_canonicalized_without_losing_hardlink_names() {
    let temp = tempfile::tempdir().unwrap();
    let dev = temp.path().join("dev");
    fs::create_dir_all(dev.join("MiXeD")).unwrap();
    fs::write(dev.join("MiXeD/First.bin"), b"same real file").unwrap();
    fs::hard_link(dev.join("MiXeD/First.bin"), dev.join("MiXeD/Other.bin")).unwrap();
    let config = Config::new("case alias fixture".into(), &dev, None).unwrap();
    let once = scan::audit(&config, &["MiXeD".into()], true, 100).unwrap();
    let aliased = scan::audit(
        &config,
        &["mixed".into(), "MIXED".into(), "MiXeD/FIRST.BIN".into()],
        true,
        100,
    )
    .unwrap();
    assert!(aliased.complete, "{:?}", aliased.errors);
    assert_eq!(aliased.entries.len(), 3);
    assert_eq!(aliased.hardlinked_paths, 2);
    assert_eq!(aliased.logical_file_bytes, 28);
    assert_eq!(
        serde_json::to_value(once).unwrap(),
        serde_json::to_value(aliased).unwrap()
    );
    let leaves = scan::audit(
        &config,
        &[
            "mixed/first.bin".into(),
            "MIXED/OTHER.BIN".into(),
            "MiXeD/FIRST.BIN".into(),
        ],
        true,
        100,
    )
    .unwrap();
    assert!(leaves.complete, "{:?}", leaves.errors);
    assert_eq!(
        leaves
            .entries
            .iter()
            .map(|entry| entry.path.clone())
            .collect::<Vec<_>>(),
        [
            PathBuf::from("MiXeD/First.bin"),
            PathBuf::from("MiXeD/Other.bin"),
        ]
    );
    assert_eq!(leaves.hardlinked_paths, 2);
    assert_eq!(leaves.logical_file_bytes, 28);
    assert!(leaves.entries[0].snapshot.sha256.is_some());
    assert_eq!(
        leaves.entries[0].snapshot.identity,
        leaves.entries[1].snapshot.identity
    );
    assert_eq!(
        leaves.entries[0].snapshot.sha256,
        leaves.entries[1].snapshot.sha256
    );
}

#[cfg(windows)]
#[test]
fn canonical_selection_does_not_accept_forbidden_windows_spelling() {
    let temp = tempfile::tempdir().unwrap();
    let dev = temp.path().join("dev");
    fs::create_dir(&dev).unwrap();
    fs::write(dev.join("plain"), b"retained").unwrap();
    let config = Config::new("canonical spelling fixture".into(), &dev, None).unwrap();
    let report = scan::audit(&config, &["plain.".into()], true, 100).unwrap();
    assert!(!report.complete);
    assert!(report.entries.is_empty());
    assert_eq!(report.errors[0].path, PathBuf::from("plain."));
    assert_eq!(fs::read(dev.join("plain")).unwrap(), b"retained");
}
