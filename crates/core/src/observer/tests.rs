use super::*;

fn sample(tick: u64) -> Snapshot {
    let idle = Activity {
        running: Ok(false),
        observed_device_ids: Ok(vec![]),
    };
    Snapshot {
        schema_version: 1,
        generation: 0,
        observed_at_unix_ms: tick,
        listener_errors: vec![],
        defaults: SystemDefaults {
            input: Ok(None),
            output: Ok(Some(u32::try_from(tick).unwrap())),
            system_output: Ok(None),
        },
        devices: Ok(vec![]),
        processes: Ok(vec![AudioProcess {
            id: 8,
            pid: Ok(20),
            bundle_id: Err(Issue::Unavailable),
            input: idle.clone(),
            output: idle,
        }]),
        bluetooth: Err(Issue::PermissionUndetermined),
    }
}

fn device(id: u32) -> AudioDevice {
    AudioDevice {
        id,
        name: Ok("Headphones".into()),
        uid: Ok(id.to_string()),
        input: Ok(false),
        output: Ok(true),
        transport: Ok("usb ".into()),
    }
}

#[test]
fn same_names_and_reordering_do_not_conflate_devices() {
    let (mut publisher, records) = Publisher::new(4);
    let mut state = sample(1);
    state.devices = Ok(vec![device(1), device(2)]);
    state.processes.as_mut().unwrap()[0]
        .output
        .observed_device_ids = Ok(vec![2, 1]);
    publisher.publish(state.clone());
    state.observed_at_unix_ms += 1;
    state.devices.as_mut().unwrap().reverse();
    state.processes.as_mut().unwrap()[0]
        .output
        .observed_device_ids = Ok(vec![1, 2, 2]);
    publisher.publish(state.clone());
    state.devices.as_mut().unwrap().remove(0);
    publisher.publish(state);
    assert!(matches!(records.try_recv(), Ok(Event::Snapshot(_))));
    let Event::Changes {
        generation: 1,
        changes,
        ..
    } = records.try_recv().unwrap()
    else {
        panic!()
    };
    assert!(matches!(
        changes.as_slice(),
        [Change::DeviceRemoved { id: 2 }]
    ));
    assert!(records.is_empty());
}

#[test]
fn reused_ids_remove_old_identity_before_adding_new_one() {
    let mut a = sample(1);
    a.devices = Ok(vec![device(1)]);
    let mut b = a.clone();
    b.devices.as_mut().unwrap()[0].uid = Ok("new".into());
    b.processes.as_mut().unwrap()[0].pid = Ok(999);
    assert!(matches!(
        a.changes(&b).as_slice(),
        [
            Change::DeviceRemoved { id: 1 },
            Change::DeviceAdded { .. },
            Change::ProcessRemoved { id: 8 },
            Change::ProcessAdded { .. }
        ]
    ));
}

#[test]
fn loss_of_visibility_resets_the_list_without_claiming_removals() {
    let a = sample(1);
    let mut b = a.clone();
    b.processes = Err(Issue::Denied);
    assert!(matches!(
        a.changes(&b).as_slice(),
        [Change::ProcessesReset {
            processes: Err(Issue::Denied)
        }]
    ));
    assert!(matches!(
        b.changes(&a).as_slice(),
        [Change::ProcessesReset { processes: Ok(_) }]
    ));
}

fn replay(state: &mut Snapshot, event: Event) {
    match event {
        Event::Snapshot(snapshot) => *state = *snapshot,
        Event::Changes {
            schema_version,
            generation,
            observed_at_unix_ms,
            changes,
        } => {
            assert_eq!(schema_version, state.schema_version);
            assert_eq!(generation, state.generation + 1);
            state.generation = generation;
            state.observed_at_unix_ms = observed_at_unix_ms;
            for change in changes {
                let p = &mut state.processes.as_mut().unwrap()[0];
                match change {
                    Change::DefaultsChanged { defaults } => state.defaults = defaults,
                    Change::ActivityChanged { id, input, output } => {
                        assert_eq!(p.id, id);
                        p.input.running = input;
                        p.output.running = output;
                    }
                    Change::AssociationsChanged { id, input, output } => {
                        assert_eq!(p.id, id);
                        p.input.observed_device_ids = input;
                        p.output.observed_device_ids = output;
                    }
                    unexpected => panic!("unexpected change {unexpected:?}"),
                }
            }
        }
    }
}

#[test]
fn overflow_replaces_backlog_and_replay_resumes_at_next_generation() {
    let (mut publisher, records) = Publisher::new(2);
    publisher.publish(sample(1));
    let Event::Snapshot(mut reader) = records.try_recv().unwrap() else {
        panic!()
    };
    let mut active = sample(2);
    let p = &mut active.processes.as_mut().unwrap()[0];
    p.output.running = Ok(true);
    p.output.observed_device_ids = Ok(vec![23]);
    publisher.publish(active.clone());
    replay(&mut reader, records.try_recv().unwrap());
    assert_eq!(publisher.current.as_ref().unwrap(), &*reader);
    for tick in 3..=5 {
        publisher.publish(sample(tick));
    }
    let replacement = records.try_recv().unwrap();
    assert!(matches!(&replacement,Event::Snapshot(s) if s.generation == 4));
    assert!(records.is_empty());
    replay(&mut reader, replacement);
    active.observed_at_unix_ms = 6;
    publisher.publish(active);
    replay(&mut reader, records.try_recv().unwrap());
    assert_eq!(reader.generation, 5);
    assert_eq!(publisher.current.as_ref().unwrap(), &*reader);
}

struct Mock {
    wake: Sender<()>,
    tick: u64,
    stopped: Sender<()>,
}

impl Source for Mock {
    fn observe(&mut self) -> Reading<Snapshot> {
        self.tick += 1;
        if self.tick == 1 {
            for _ in 0..100 {
                let _ = self.wake.try_send(());
            }
        }
        Ok(sample(self.tick))
    }
}

impl Drop for Mock {
    fn drop(&mut self) {
        let _ = self.stopped.send(());
    }
}

#[test]
fn invalidations_during_initialization_are_coalesced_and_drop_joins_worker() {
    let (stopped, done) = bounded(1);
    let (mut publisher, records) = Publisher::new(32);
    let sub = start(
        move |wake| Mock {
            wake,
            tick: 0,
            stopped,
        },
        records,
        move |s| publisher.publish(s),
    )
    .unwrap();
    let timeout = Duration::from_secs(2);
    assert!(matches!(sub.recv_timeout(timeout), Ok(Event::Snapshot(s)) if s.generation==0));
    assert!(matches!(
        sub.recv_timeout(timeout),
        Ok(Event::Changes { generation: 1, .. })
    ));
    sub.refresh();
    assert!(matches!(
        sub.recv_timeout(timeout),
        Ok(Event::Changes { generation: 2, .. })
    ));
    drop(sub);
    assert!(done.try_recv().is_ok());
}

#[test]
fn latest_snapshot_skips_backlog_and_refreshes_time_without_advancing_generation() {
    let (mut publish, snapshots) = latest();
    publish(sample(1));
    publish(sample(2));
    publish(sample(3));
    let mut expected = sample(3);
    expected.generation = 2;
    assert_eq!(snapshots.try_recv().unwrap(), expected);
    assert!(snapshots.is_empty());
    let mut unchanged = sample(3);
    unchanged.observed_at_unix_ms = 4;
    publish(unchanged);
    expected.observed_at_unix_ms = 4;
    assert_eq!(snapshots.try_recv().unwrap(), expected);
}
