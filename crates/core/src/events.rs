use crate::*;
use std::collections::BTreeMap;

#[derive(Debug, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Event {
    Snapshot(Box<Snapshot>),
    Changes {
        schema_version: u32,
        generation: u64,
        observed_at_unix_ms: u64,
        changes: Vec<Change>,
    },
}

#[derive(Debug, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Change {
    ListenerErrorsChanged {
        listener_errors: Vec<ListenerError>,
    },
    DevicesReset {
        devices: Reading<Vec<AudioDevice>>,
    },
    DeviceRemoved {
        id: u32,
    },
    DeviceAdded {
        device: AudioDevice,
    },
    DeviceChanged {
        device: AudioDevice,
    },
    DefaultsChanged {
        defaults: SystemDefaults,
    },
    ProcessesReset {
        processes: Reading<Vec<AudioProcess>>,
    },
    ProcessRemoved {
        id: u32,
    },
    ProcessAdded {
        process: AudioProcess,
    },
    ProcessChanged {
        process: AudioProcess,
    },
    ActivityChanged {
        id: u32,
        input: Reading<bool>,
        output: Reading<bool>,
    },
    AssociationsChanged {
        id: u32,
        input: Reading<Vec<u32>>,
        output: Reading<Vec<u32>>,
    },
    BluetoothChanged {
        bluetooth: Reading<Vec<BluetoothDevice>>,
    },
}

impl Snapshot {
    pub(crate) fn normalize(&mut self) {
        if let Ok(devices) = &mut self.devices {
            devices.sort_by_key(|d| d.id);
        }
        if let Ok(processes) = &mut self.processes {
            processes.sort_by_key(|p| p.id);
            for p in processes {
                for activity in [&mut p.input, &mut p.output] {
                    if let Ok(ids) = &mut activity.observed_device_ids {
                        ids.sort_unstable();
                        ids.dedup();
                    }
                }
            }
        }
        if let Ok(devices) = &mut self.bluetooth {
            devices.sort_by(|a, b| a.address.as_ref().ok().cmp(&b.address.as_ref().ok()));
        }
    }

    pub(crate) fn changes(&self, next: &Self) -> Vec<Change> {
        let mut changes = Vec::new();
        match (&self.devices, &next.devices) {
            (Ok(old), Ok(new)) => {
                for (before, after) in pairs(old, new, |d| d.id) {
                    match (before, after) {
                        (Some(a), Some(b)) if a.uid == b.uid => {
                            changes.push(Change::DeviceChanged { device: b.clone() });
                        }
                        _ => {
                            if let Some(d) = before {
                                changes.push(Change::DeviceRemoved { id: d.id });
                            }
                            if let Some(d) = after {
                                changes.push(Change::DeviceAdded { device: d.clone() });
                            }
                        }
                    }
                }
            }
            (a, b) if a != b => changes.push(Change::DevicesReset { devices: b.clone() }),
            _ => {}
        }
        if self.defaults != next.defaults {
            changes.push(Change::DefaultsChanged {
                defaults: next.defaults.clone(),
            });
        }
        match (&self.processes, &next.processes) {
            (Ok(old), Ok(new)) => {
                for (before, after) in pairs(old, new, |p| p.id) {
                    match (before, after) {
                        (Some(a), Some(b)) if a.pid == b.pid => process_changes(a, b, &mut changes),
                        _ => {
                            if let Some(p) = before {
                                changes.push(Change::ProcessRemoved { id: p.id });
                            }
                            if let Some(p) = after {
                                changes.push(Change::ProcessAdded { process: p.clone() });
                            }
                        }
                    }
                }
            }
            (a, b) if a != b => changes.push(Change::ProcessesReset {
                processes: b.clone(),
            }),
            _ => {}
        }
        if self.bluetooth != next.bluetooth {
            changes.push(Change::BluetoothChanged {
                bluetooth: next.bluetooth.clone(),
            });
        }
        if self.listener_errors != next.listener_errors {
            changes.push(Change::ListenerErrorsChanged {
                listener_errors: next.listener_errors.clone(),
            });
        }
        changes
    }
}

fn pairs<'a, T: PartialEq>(
    old: &'a [T],
    new: &'a [T],
    id: impl Fn(&T) -> u32,
) -> impl Iterator<Item = (Option<&'a T>, Option<&'a T>)> {
    let mut entries = BTreeMap::new();
    for item in old {
        entries.insert(id(item), (Some(item), None));
    }
    for item in new {
        entries.entry(id(item)).or_default().1 = Some(item);
    }
    entries.into_values().filter(|(a, b)| a != b)
}

fn process_changes(a: &AudioProcess, b: &AudioProcess, changes: &mut Vec<Change>) {
    if a.bundle_id != b.bundle_id {
        changes.push(Change::ProcessChanged { process: b.clone() });
        return;
    }
    if a.input.running != b.input.running || a.output.running != b.output.running {
        changes.push(Change::ActivityChanged {
            id: b.id,
            input: b.input.running,
            output: b.output.running,
        });
    }
    if a.input.observed_device_ids != b.input.observed_device_ids
        || a.output.observed_device_ids != b.output.observed_device_ids
    {
        changes.push(Change::AssociationsChanged {
            id: b.id,
            input: b.input.observed_device_ids.clone(),
            output: b.output.observed_device_ids.clone(),
        });
    }
}
