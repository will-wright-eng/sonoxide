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

#[cfg(target_os = "macos")]
#[test]
fn watch_flushes_a_snapshot_and_exits_cleanly_on_interrupt() {
    use std::{
        io::{BufRead, BufReader},
        process::Stdio,
        sync::mpsc,
        thread,
        time::Duration,
    };

    let mut child = Command::new(env!("CARGO_BIN_EXE_sonoxide"))
        .args(["watch", "--json"])
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let stdout = child.stdout.take().unwrap();
    let (sent, received) = mpsc::channel();
    let reader = thread::spawn(move || {
        let mut lines = BufReader::new(stdout).lines();
        let _ = sent.send(lines.next());
        for line in lines {
            if line.is_err() {
                break;
            }
        }
    });
    let first = received.recv_timeout(Duration::from_secs(5));
    if first.is_err() {
        let _ = child.kill();
        let _ = child.wait();
        panic!("watch did not flush the initial snapshot");
    }
    let interrupt = Command::new("/bin/kill")
        .arg("-INT")
        .arg(child.id().to_string())
        .status();
    for _ in 0..100 {
        if child.try_wait().unwrap().is_some() {
            break;
        }
        thread::sleep(Duration::from_millis(30));
    }
    if child.try_wait().unwrap().is_none() {
        let _ = child.kill();
    }
    let exit = child.wait().unwrap();
    reader.join().unwrap();
    assert!(interrupt.unwrap().success());
    assert!(exit.success());
    let line = first.unwrap().unwrap().unwrap();
    let record: serde_json::Value = serde_json::from_str(&line).unwrap();
    assert_eq!(record["type"], "snapshot");
    assert_eq!(record["schema_version"], 1);
    assert_eq!(record["generation"], 0);
    assert!(record["observed_at_unix_ms"].is_u64());
    assert!(record["processes"].is_object());
}

#[cfg(target_os = "macos")]
#[test]
fn watch_exits_when_its_reader_closes() {
    use std::{
        io::{BufRead, BufReader},
        process::Stdio,
        thread,
        time::Duration,
    };

    let mut child = Command::new(env!("CARGO_BIN_EXE_sonoxide"))
        .arg("watch")
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut reader = BufReader::new(child.stdout.take().unwrap());
    reader.read_line(&mut String::new()).unwrap();
    drop(reader);
    for _ in 0..100 {
        if let Some(exit) = child.try_wait().unwrap() {
            assert!(exit.success());
            return;
        }
        thread::sleep(Duration::from_millis(30));
    }
    child.kill().unwrap();
    child.wait().unwrap();
    panic!("watch kept running without a reader");
}
