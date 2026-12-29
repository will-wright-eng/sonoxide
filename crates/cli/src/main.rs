use clap::{Parser, Subcommand};
use sonoxide_core::{Activity, AudioDevice, AudioProcess, Reading, Snapshot, snapshot};
use std::{
    io::{self, Write},
    process::ExitCode,
};

#[derive(Parser)]
#[command(
    name = "sonoxide",
    version,
    about = "Inspect local macOS audio metadata"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
    #[arg(long, global = true)]
    json: bool,
}

#[derive(Subcommand)]
enum Command {
    /// Stream a snapshot followed by ordered changes as JSON Lines
    Watch,
    /// Show audio defaults, devices, processes and paired Bluetooth devices
    Status,
    /// List HAL audio devices and stream capabilities
    Devices,
    /// List HAL clients and their observed input and output activity
    Processes,
}

fn show<T>(reading: &Reading<T>, format: impl FnOnce(&T) -> String) -> String {
    match reading {
        Ok(value) => format(value),
        Err(issue) => format!("unknown ({issue:?})"),
    }
}

fn flag(value: &Reading<bool>) -> String {
    show(value, |v| if *v { "yes" } else { "no" }.into())
}

fn activity(value: &Activity) -> String {
    format!(
        "{} | observed devices {}",
        flag(&value.running),
        show(&value.observed_device_ids, |ids| format!("{ids:?}"))
    )
}

fn devices(out: &mut impl Write, list: &Reading<Vec<AudioDevice>>) -> io::Result<()> {
    writeln!(out, "Audio devices")?;
    match list {
        Ok(devices) => {
            for d in devices {
                writeln!(
                    out,
                    "  #{} {} [{}]  input {}  output {}",
                    d.id,
                    show(&d.name, Clone::clone),
                    show(&d.transport, Clone::clone),
                    flag(&d.input),
                    flag(&d.output)
                )?;
            }
        }
        Err(e) => writeln!(out, "  unknown ({e:?})")?,
    }
    Ok(())
}
fn processes(out: &mut impl Write, list: &Reading<Vec<AudioProcess>>) -> io::Result<()> {
    writeln!(out, "Audio processes")?;
    match list {
        Ok(processes) => {
            for p in processes {
                writeln!(
                    out,
                    "  #{} PID {} {}\n    input  {}\n    output {}",
                    p.id,
                    show(&p.pid, ToString::to_string),
                    show(&p.bundle_id, Clone::clone),
                    activity(&p.input),
                    activity(&p.output)
                )?;
            }
        }
        Err(e) => writeln!(out, "  unknown ({e:?})")?,
    }
    Ok(())
}
fn status(out: &mut impl Write, s: &Snapshot) -> io::Result<()> {
    writeln!(out, "Defaults")?;
    for (label, value) in [
        ("Input", &s.defaults.input),
        ("Output", &s.defaults.output),
        ("System output", &s.defaults.system_output),
    ] {
        let device = show(value, |id| match id {
            None => "none".into(),
            Some(id) => s
                .devices
                .as_ref()
                .ok()
                .and_then(|devices| devices.iter().find(|d| d.id == *id))
                .and_then(|d| d.name.as_ref().ok())
                .map_or_else(|| format!("#{id}"), |name| format!("#{id} {name}")),
        });
        writeln!(out, "  {label}: {device}")?;
    }

    devices(out, &s.devices)?;
    processes(out, &s.processes)?;
    writeln!(out, "Paired Bluetooth devices")?;
    match &s.bluetooth {
        Ok(devices) => {
            for device in devices {
                writeln!(
                    out,
                    "  {}  {} | audio devices matched by UID {}",
                    show(&device.name, Clone::clone),
                    if device.connected {
                        "connected"
                    } else {
                        "disconnected"
                    },
                    show(&device.uid_matched_device_ids, |ids| format!("{ids:?}"))
                )?;
            }
        }
        Err(e) => writeln!(out, "  unknown ({e:?})")?,
    }
    Ok(())
}

fn render(out: &mut impl Write, cli: &Cli) -> io::Result<()> {
    match cli.command {
        Command::Watch => return watch(out),
        Command::Status => {
            let s = snapshot()
                .map_err(|e| io::Error::other(format!("Cannot observe macOS audio: {e:?}")))?;
            if !cli.json {
                return status(out, &s);
            }
            serde_json::to_writer(&mut *out, &s)?;
        }
        Command::Devices => {
            let list = sonoxide_core::devices();
            if !cli.json {
                return devices(out, &list);
            }
            serde_json::to_writer(
                &mut *out,
                &serde_json::json!({"schema_version":1,"devices":list}),
            )?;
        }
        Command::Processes => {
            let list = sonoxide_core::processes();
            if !cli.json {
                return processes(out, &list);
            }
            serde_json::to_writer(
                &mut *out,
                &serde_json::json!({"schema_version":1,"processes":list}),
            )?;
        }
    }
    writeln!(out)
}

fn reader_closed() -> bool {
    let mut stdout = libc::pollfd {
        fd: libc::STDOUT_FILENO,
        // macOS reports a closed pipe reader only if some event is requested.
        events: libc::POLLHUP,
        revents: 0,
    };
    // SAFETY: The count of 1 matches the single pollfd, which outlives the call.
    unsafe { libc::poll(&raw mut stdout, 1, 0) == 1 && stdout.revents & libc::POLLHUP != 0 }
}

fn watch(out: &mut impl Write) -> io::Result<()> {
    use signal_hook::consts::{SIGINT, SIGTERM};
    use std::sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    };
    use std::time::Duration;

    let stop = Arc::new(AtomicBool::new(false));
    for signal in [SIGINT, SIGTERM] {
        signal_hook::flag::register(signal, stop.clone())?;
    }
    let subscription = sonoxide_core::subscribe()
        .map_err(|e| io::Error::other(format!("Cannot subscribe to macOS audio: {e:?}")))?;
    while !stop.load(Ordering::Relaxed) {
        match subscription.recv_timeout(Duration::from_millis(100)) {
            Ok(event) => {
                serde_json::to_writer(&mut *out, &event)?;
                writeln!(out)?;
                out.flush()?;
            }
            Err(e) if e.is_timeout() => {
                if reader_closed() {
                    break;
                }
            }
            Err(_) => return Err(io::Error::other("audio observer stopped")),
        }
    }
    Ok(())
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    if let Err(e) = render(&mut io::stdout().lock(), &cli)
        && e.kind() != io::ErrorKind::BrokenPipe
    {
        eprintln!("sonoxide: {e}");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;
    use sonoxide_core::{Issue, SystemDefaults};

    #[test]
    fn missing_observations_stay_distinct_from_inactivity() {
        let input = Activity {
            running: Err(Issue::Denied),
            observed_device_ids: Err(Issue::Unsupported),
        };
        assert_eq!(
            activity(&input),
            "unknown (Denied) | observed devices unknown (Unsupported)"
        );
        assert_eq!(flag(&Ok(false)), "no");
        let json = serde_json::to_value(input).unwrap();
        assert_eq!(json["running"]["Err"], "denied");
        assert_eq!(json["observed_device_ids"]["Err"], "unsupported");
    }

    #[test]
    fn defaults_do_not_fill_missing_process_associations() {
        let snapshot = Snapshot {
            schema_version: 1,
            generation: 0,
            listener_errors: vec![],
            observed_at_unix_ms: 123,
            defaults: SystemDefaults {
                input: Ok(Some(42)),
                output: Ok(None),
                system_output: Err(Issue::Unavailable),
            },
            devices: Err(Issue::Unavailable),
            processes: Ok(vec![AudioProcess {
                id: 5,
                pid: Ok(23),
                bundle_id: Err(Issue::Unavailable),
                input: Activity {
                    running: Ok(true),
                    observed_device_ids: Err(Issue::Unsupported),
                },
                output: Activity {
                    running: Ok(false),
                    observed_device_ids: Ok(vec![]),
                },
            }]),
            bluetooth: Err(Issue::Denied),
        };
        let mut bytes = vec![];
        status(&mut bytes, &snapshot).unwrap();
        let text = String::from_utf8(bytes).unwrap();
        assert!(text.contains("Input: #42"));
        assert!(text.contains("input  yes | observed devices unknown (Unsupported)"));
        assert!(text.contains("output no | observed devices []"));
        assert!(text.contains("unknown (Denied)"));
    }
}
