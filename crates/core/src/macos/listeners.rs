use super::{hal::address, snapshot};
use crate::{ListenerError, Reading, Snapshot, observer::Source};
use block2::RcBlock;
use crossbeam_channel::Sender;
use dispatch2::{DispatchQueue, DispatchRetained};
use objc2_core_audio::*;
use std::{
    collections::{BTreeMap, BTreeSet},
    ptr::NonNull,
};

#[derive(PartialEq)]
enum Identity {
    Device(Reading<String>),
    Process(Reading<i32>),
}

type Key = (u32, u32, u32);
type Callback = RcBlock<dyn Fn(u32, NonNull<AudioObjectPropertyAddress>)>;

pub(crate) struct Listeners {
    queue: DispatchRetained<DispatchQueue>,
    callback: Callback,
    installed: BTreeSet<Key>,
    identities: BTreeMap<u32, Identity>,
    wake: Sender<()>,
}

const GLOBAL: u32 = kAudioObjectPropertyScopeGlobal;
const SCOPES: [u32; 2] = [
    kAudioObjectPropertyScopeInput,
    kAudioObjectPropertyScopeOutput,
];

fn system() -> BTreeSet<Key> {
    [
        kAudioHardwarePropertyDevices,
        kAudioHardwarePropertyProcessObjectList,
        kAudioHardwarePropertyDefaultInputDevice,
        kAudioHardwarePropertyDefaultOutputDevice,
        kAudioHardwarePropertyDefaultSystemOutputDevice,
    ]
    .map(|selector| (kAudioObjectSystemObject as u32, selector, GLOBAL))
    .into()
}

impl Listeners {
    pub(crate) fn new(wake: Sender<()>) -> Self {
        let signal = wake.clone();
        let mut listeners = Self {
            queue: DispatchQueue::new("sonoxide.hal", None),
            callback: RcBlock::new(move |_, _| {
                let _ = signal.try_send(());
            }),
            installed: BTreeSet::new(),
            identities: BTreeMap::new(),
            wake,
        };
        listeners.refresh(system(), BTreeMap::new());
        listeners
    }

    fn refresh(
        &mut self,
        wanted: BTreeSet<Key>,
        identities: BTreeMap<u32, Identity>,
    ) -> Vec<ListenerError> {
        let mut errors = vec![];
        let removed: Vec<_> = self
            .installed
            .iter()
            .copied()
            .filter(|key| {
                !wanted.contains(key) || self.identities.get(&key.0) != identities.get(&key.0)
            })
            .collect();
        for key in removed {
            self.remove(key);
            self.installed.remove(&key);
        }
        self.identities = identities;
        let mut added = false;
        for key @ (id, selector, scope) in wanted {
            if self.installed.contains(&key) {
                continue;
            }
            let property = address(selector, scope);
            // SAFETY: HAL copies the block and retains the queue. Late deliveries own only a sender.
            let status = unsafe {
                AudioObjectAddPropertyListenerBlock(
                    id,
                    NonNull::from(&property),
                    Some(&self.queue),
                    RcBlock::as_ptr(&self.callback),
                )
            };
            if status == 0 {
                self.installed.insert(key);
                added = true;
            } else {
                errors.push(ListenerError {
                    object_id: id,
                    selector,
                    scope,
                    status,
                });
            }
        }
        // Close the gap between discovering an object and observing its properties.
        if added {
            let _ = self.wake.try_send(());
        }
        errors
    }

    fn remove(&self, (id, selector, scope): Key) {
        let property = address(selector, scope);
        // SAFETY: This is the same block and queue used to register, and both are still alive.
        unsafe {
            AudioObjectRemovePropertyListenerBlock(
                id,
                NonNull::from(&property),
                Some(&self.queue),
                RcBlock::as_ptr(&self.callback),
            );
        }
    }
}

impl Source for Listeners {
    fn observe(&mut self) -> Reading<Snapshot> {
        let mut state = snapshot()?;
        let mut identities = BTreeMap::new();
        let mut wanted = system();
        if let Ok(devices) = &state.devices {
            for d in devices {
                identities.insert(d.id, Identity::Device(d.uid.clone()));
                for selector in [
                    kAudioObjectPropertyName,
                    kAudioDevicePropertyDeviceUID,
                    kAudioDevicePropertyTransportType,
                ] {
                    wanted.insert((d.id, selector, GLOBAL));
                }
                for scope in SCOPES {
                    wanted.insert((d.id, kAudioDevicePropertyStreams, scope));
                }
            }
        }
        if let Ok(processes) = &state.processes {
            for p in processes {
                identities.insert(p.id, Identity::Process(p.pid));
                for selector in [
                    kAudioProcessPropertyIsRunningInput,
                    kAudioProcessPropertyIsRunningOutput,
                ] {
                    wanted.insert((p.id, selector, GLOBAL));
                }
                for scope in SCOPES {
                    wanted.insert((p.id, kAudioProcessPropertyDevices, scope));
                }
            }
        }
        state.listener_errors = self.refresh(wanted, identities);
        Ok(state)
    }
}

impl Drop for Listeners {
    fn drop(&mut self) {
        for &key in &self.installed {
            self.remove(key);
        }
    }
}
