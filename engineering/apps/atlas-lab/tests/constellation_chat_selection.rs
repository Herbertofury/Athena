use serde_json::json;
use std::process::Command;

#[test]
fn native_entry_proves_only_its_synthetic_inputs() {
    let engine = env!("CARGO_BIN_EXE_atlas-lab");
    let command = "verify-constellation-chat-selection";
    let accepted = Command::new(engine).arg(command).output().unwrap();
    assert!(accepted.status.success());
    assert!(accepted.stderr.is_empty());
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&accepted.stdout).unwrap(),
        json!({
            "evidence": "synthetic-local-only",
            "exact_source_and_chat": true,
            "unavailable_is_not_empty": true,
            "stale_selection_refused": true,
            "provider_or_local_client_ingress_tested": false
        })
    );

    let unexpected_arg = "fixture-secret-which-must-not-be-echoed";
    let refused = Command::new(engine)
        .args([command, unexpected_arg])
        .output()
        .unwrap();
    assert!(!refused.status.success());
    assert!(refused.stdout.is_empty());
    assert!(!String::from_utf8_lossy(&refused.stderr).contains(unexpected_arg));
}
