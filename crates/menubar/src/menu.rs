use sonoxide_core::{AudioProcess, Issue, Reading, Snapshot};

#[derive(Debug, PartialEq, Eq)]
pub enum Input {
    Active,
    Idle,
    Unknown,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Menu {
    pub input: Input,
    pub sections: Vec<(&'static str, Vec<String>)>,
    pub bluetooth_undetermined: bool,
}

fn issue(error: Issue) -> String {
    match error {
        Issue::Denied => "Access denied".into(),
        Issue::PermissionUndetermined => "Permission not determined".into(),
        Issue::Unsupported => "Unsupported".into(),
        _ => "Unavailable".into(),
    }
}

fn visible_processes(s: &Snapshot) -> Reading<&[AudioProcess]> {
    let processes = s.processes.as_deref().map_err(|e| *e)?;
    // A restricted HAL can return successful empty lists and zero defaults.
    if processes.is_empty()
        && s.devices.as_ref().is_ok_and(Vec::is_empty)
        && [
            s.defaults.input,
            s.defaults.output,
            s.defaults.system_output,
        ] == [Ok(None); 3]
    {
        return Err(Issue::Unavailable);
    }
    Ok(processes)
}

fn indicator(processes: Reading<&[AudioProcess]>) -> Input {
    match processes {
        Ok(list) if list.iter().any(|p| p.input.running == Ok(true)) => Input::Active,
        Ok(list) if list.iter().all(|p| p.input.running == Ok(false)) => Input::Idle,
        _ => Input::Unknown,
    }
}

fn device_name(s: &Snapshot, id: u32) -> String {
    let missing = || format!("Device #{id}");
    let Ok(devices) = &s.devices else {
        return missing();
    };
    let Some(device) = devices.iter().find(|d| d.id == id) else {
        return missing();
    };
    let Ok(name) = &device.name else {
        return missing();
    };
    if devices
        .iter()
        .any(|other| other.id != id && other.name == device.name)
    {
        format!("{name} #{id}")
    } else {
        name.clone()
    }
}

fn default_name(s: &Snapshot, id: Reading<Option<u32>>) -> String {
    match id {
        Ok(Some(id)) => device_name(s, id),
        Ok(None) => "None".into(),
        Err(e) => issue(e),
    }
}

fn associations(s: &Snapshot, ids: &Reading<Vec<u32>>) -> String {
    match ids {
        Ok(ids) if ids.is_empty() => "No device reported".into(),
        Ok(ids) => ids
            .iter()
            .map(|&id| device_name(s, id))
            .collect::<Vec<_>>()
            .join(", "),
        Err(e) => format!("Device unknown ({})", issue(*e)),
    }
}

fn active(s: &Snapshot, input: bool, name: &impl Fn(i32) -> Option<String>) -> Vec<String> {
    let processes = match visible_processes(s) {
        Ok(list) => list,
        Err(e) => return vec![issue(e)],
    };
    let mut rows = vec![];
    let mut unknown = 0;
    for p in processes {
        let activity = if input { &p.input } else { &p.output };
        match activity.running {
            Ok(false) => continue,
            Err(_) => {
                unknown += 1;
                continue;
            }
            Ok(true) => {}
        }
        let label = p
            .pid
            .ok()
            .and_then(name)
            .or_else(|| p.bundle_id.clone().ok())
            .unwrap_or_else(|| format!("Process #{}", p.id));
        let pid = p.pid.map(|id| format!(" ({id})")).unwrap_or_default();
        rows.push(format!(
            "{label}{pid}  ·  {}",
            associations(s, &activity.observed_device_ids)
        ));
    }
    if unknown > 0 {
        rows.push(format!("Unknown activity  ·  {unknown}"))
    }
    if rows.is_empty() {
        rows.push("None active".into())
    }
    rows
}

impl Menu {
    pub fn unavailable(message: &str) -> Self {
        Self {
            input: Input::Unknown,
            sections: vec![("Audio observation", vec![message.into()])],
            bluetooth_undetermined: false,
        }
    }

    pub fn stale(observed: u64, now: u64) -> bool {
        now.abs_diff(observed) > 30_000
    }

    pub fn from_snapshot(s: &Snapshot, now: u64, name: impl Fn(i32) -> Option<String>) -> Self {
        if Self::stale(s.observed_at_unix_ms, now) {
            return Self::unavailable("Observations are stale");
        }
        let mut devices = vec![];
        match &s.devices {
            Err(e) => devices.push(issue(*e)),
            Ok(list) if list.is_empty() => devices.push("None reported".into()),
            Ok(list) => {
                for d in list {
                    let direction = match (d.input, d.output) {
                        (Ok(true), Ok(true)) => "Input and output",
                        (Ok(true), Ok(false)) => "Input",
                        (Ok(false), Ok(true)) => "Output",
                        (Ok(false), Ok(false)) => "No streams",
                        _ => "Capabilities unknown",
                    };
                    devices.push(format!("{}  ·  {direction}", device_name(s, d.id)));
                }
            }
        }
        let bluetooth = match &s.bluetooth {
            Err(e) => vec![issue(*e)],
            Ok(list) if list.is_empty() => vec!["No paired devices".into()],
            Ok(list) => list
                .iter()
                .map(|d| {
                    format!(
                        "{}  ·  {}{}",
                        d.name.as_deref().unwrap_or("Unnamed device"),
                        if d.connected {
                            "Connected"
                        } else {
                            "Disconnected"
                        },
                        match &d.uid_matched_device_ids {
                            Ok(ids) if !ids.is_empty() => "  ·  Audio device available",
                            _ => "",
                        }
                    )
                })
                .collect(),
        };
        let mut sections = vec![
            (
                "System defaults",
                vec![
                    format!("Input  ·  {}", default_name(s, s.defaults.input)),
                    format!("Output  ·  {}", default_name(s, s.defaults.output)),
                    format!(
                        "System sounds  ·  {}",
                        default_name(s, s.defaults.system_output)
                    ),
                ],
            ),
            ("Active input · observed devices", active(s, true, &name)),
            (
                "Active playback · observed devices",
                active(s, false, &name),
            ),
            ("Audio devices", devices),
            ("Bluetooth", bluetooth),
        ];
        if !s.listener_errors.is_empty() {
            sections.push(("Observation", vec!["Some changes may be delayed".into()]));
        }
        Self {
            input: indicator(visible_processes(s)),
            sections,
            bluetooth_undetermined: s.bluetooth == Err(Issue::PermissionUndetermined),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sonoxide_core::{Activity, AudioDevice, BluetoothDevice, SystemDefaults};

    fn sample(flags: &[Reading<bool>]) -> Snapshot {
        let processes = flags
            .iter()
            .enumerate()
            .map(|(i, &running)| AudioProcess {
                id: i as u32 + 10,
                pid: Ok(100 + i as i32),
                bundle_id: Ok("test.app".into()),
                input: Activity {
                    running,
                    observed_device_ids: Ok(vec![2]),
                },
                output: Activity {
                    running: Ok(false),
                    observed_device_ids: Ok(vec![]),
                },
            })
            .collect();
        let devices = [1, 2].map(|id| AudioDevice {
            id,
            uid: Ok(id.to_string()),
            name: Ok("Loopback".into()),
            input: Ok(true),
            output: Ok(true),
            transport: Ok("virt".into()),
        });
        Snapshot {
            schema_version: 1,
            generation: 1,
            observed_at_unix_ms: 1000,
            listener_errors: vec![],
            defaults: SystemDefaults {
                input: Ok(Some(1)),
                output: Ok(None),
                system_output: Err(Issue::Unavailable),
            },
            processes: Ok(processes),
            devices: Ok(devices.into()),
            bluetooth: Err(Issue::Denied),
        }
    }

    #[test]
    fn virtual_input_wins_over_unknown_and_uses_observed_device() {
        let s = sample(&[Err(Issue::Unavailable), Ok(true)]);
        let menu = Menu::from_snapshot(&s, 1000, |_| Some("Recorder".into()));
        assert_eq!(menu.input, Input::Active);
        assert!(menu.sections[0].1[0].contains("Loopback #1"));
        let row = &menu.sections[1].1[0];
        assert!(row.contains("Recorder (101)"));
        assert!(row.contains("Loopback #2"));
        assert!(!row.contains("Loopback #1"));
        assert_eq!(menu.sections[4].1, ["Access denied"]);
    }

    #[test]
    fn idle_requires_current_complete_flags() {
        let mut s = sample(&[Ok(false), Ok(false)]);
        let input = |s: &Snapshot| Menu::from_snapshot(s, 1000, |_| None).input;
        assert_eq!(input(&s), Input::Idle);
        s.processes.as_mut().unwrap()[0].input.running = Err(Issue::Unavailable);
        assert_eq!(input(&s), Input::Unknown);
        s.processes = Err(Issue::Denied);
        assert_eq!(input(&s), Input::Unknown);
    }

    #[test]
    fn empty_restricted_hal_does_not_confirm_idle() {
        let mut s = sample(&[]);
        s.devices = Ok(vec![]);
        s.defaults.input = Ok(None);
        s.defaults.system_output = Ok(None);
        let menu = Menu::from_snapshot(&s, 1000, |_| None);
        assert_eq!(menu.input, Input::Unknown);
        assert_eq!(menu.sections[1].1, ["Unavailable"]);
    }

    #[test]
    fn stale_activity_is_unknown_and_hides_old_rows() {
        let s = sample(&[Ok(true)]);
        let menu = Menu::from_snapshot(&s, 31_001, |_| panic!("stale PID lookup"));
        assert_eq!(menu.input, Input::Unknown);
        assert_eq!(menu.sections.len(), 1);
        assert_eq!(Menu::from_snapshot(&s, 1500, |_| None).input, Input::Active);
    }

    #[test]
    fn missing_route_and_playback_do_not_use_defaults() {
        let mut s = sample(&[Ok(true)]);
        let p = &mut s.processes.as_mut().unwrap()[0];
        p.input.observed_device_ids = Err(Issue::Unsupported);
        p.output.running = Ok(true);
        s.bluetooth = Ok(vec![BluetoothDevice {
            name: Ok("Headset".into()),
            address: Err(Issue::Unavailable),
            connected: true,
            uid_matched_device_ids: Ok(vec![2]),
        }]);
        let menu = Menu::from_snapshot(&s, 1000, |_| None);
        assert!(menu.sections[1].1[0].contains("Device unknown"));
        assert!(menu.sections[2].1[0].contains("No device reported"));
        assert_eq!(
            menu.sections[4].1,
            ["Headset  ·  Connected  ·  Audio device available"]
        );
        assert!(!menu.bluetooth_undetermined);
        s.bluetooth = Err(Issue::PermissionUndetermined);
        assert!(Menu::from_snapshot(&s, 1000, |_| None).bluetooth_undetermined);
    }
}
