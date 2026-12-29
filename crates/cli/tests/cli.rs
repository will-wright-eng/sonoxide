use std::process::Command;

#[test]
fn usage_errors_go_to_stderr() {
    let output = Command::new(env!("CARGO_BIN_EXE_sonoxide"))
        .args(["status", "--invalid"])
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(output.stdout.is_empty());
    assert!(!output.stderr.is_empty());
}

#[cfg(target_os = "macos")]
#[test]
fn each_command_emits_one_versioned_json_record() {
    for command in ["status", "devices", "processes"] {
        let output = Command::new(env!("CARGO_BIN_EXE_sonoxide"))
            .args([command, "--json"])
            .output()
            .unwrap();
        assert!(output.status.success());
        let record: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(record["schema_version"], 1);
        if command == "status" {
            assert_eq!(record["generation"], 0);
            assert!(record["observed_at_unix_ms"].is_u64());
            for key in ["defaults", "devices", "processes", "bluetooth"] {
                assert!(record[key].is_object());
            }
        } else {
            assert!(record[command].is_object());
            assert!(record.get("bluetooth").is_none());
        }
    }
}
