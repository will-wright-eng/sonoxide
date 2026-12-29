use crate::*;
use crossbeam_channel::{Receiver, Sender, bounded, select};
use std::{
    thread::{self, JoinHandle},
    time::Duration,
};

pub struct Subscription<T = Event> {
    records: Receiver<T>,
    stop: Sender<()>,
    wake: Sender<()>,
    worker: Option<JoinHandle<()>>,
}

impl<T> Subscription<T> {
    pub fn recv_timeout(
        &self,
        timeout: Duration,
    ) -> Result<T, crossbeam_channel::RecvTimeoutError> {
        self.records.recv_timeout(timeout)
    }

    pub fn refresh(&self) {
        let _ = self.wake.try_send(());
    }
}

impl<T> Drop for Subscription<T> {
    fn drop(&mut self) {
        let _ = self.stop.try_send(());
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

pub fn subscribe() -> Reading<Subscription> {
    #[cfg(target_os = "macos")]
    {
        let (mut publisher, records) = Publisher::new(32);
        start(macos::Listeners::new, records, move |s| {
            publisher.publish(s)
        })
    }
    #[cfg(not(target_os = "macos"))]
    {
        Err(Issue::Unsupported)
    }
}

pub fn subscribe_snapshots() -> Reading<Subscription<Snapshot>> {
    #[cfg(target_os = "macos")]
    {
        let (publish, records) = latest();
        start(macos::Listeners::new, records, publish)
    }
    #[cfg(not(target_os = "macos"))]
    {
        Err(Issue::Unsupported)
    }
}

fn latest() -> (impl FnMut(Snapshot), Receiver<Snapshot>) {
    let (sender, records) = bounded(1);
    let pending = records.clone();
    let mut previous: Option<Snapshot> = None;
    let publish = move |mut next: Snapshot| {
        next.normalize();
        if let Some(old) = &previous {
            next.generation = old.generation + u64::from(!old.changes(&next).is_empty());
        }
        // Refresh the observation timestamp even if no state changed.
        previous = Some(next.clone());
        let _ = pending.try_recv();
        let _ = sender.try_send(next);
    };
    (publish, records)
}

pub(crate) trait Source {
    fn observe(&mut self) -> Reading<Snapshot>;
}

fn start<S: Source, T>(
    factory: impl FnOnce(Sender<()>) -> S + Send + 'static,
    records: Receiver<T>,
    mut publish: impl FnMut(Snapshot) + Send + 'static,
) -> Reading<Subscription<T>> {
    let (stop, shutdown) = bounded(1);
    let (wake, invalidated) = bounded(1);
    let refresh = wake.clone();
    let (ready, initialized) = bounded(1);
    let worker = thread::Builder::new()
        .name("sonoxide-observer".into())
        .spawn(move || {
            let mut source = factory(wake);
            match source.observe() {
                Ok(first) => {
                    publish(first);
                    let _ = ready.send(Ok(()));
                }
                Err(issue) => {
                    let _ = ready.send(Err(issue));
                    return;
                }
            }
            loop {
                select! {
                    recv(shutdown) -> _ => break,
                    recv(invalidated) -> signal => {
                        if signal.is_err() { break; }
                        if shutdown.recv_timeout(Duration::from_millis(40)).is_ok() { break; }
                        let _ = invalidated.try_recv();
                    }
                    default(Duration::from_secs(15)) => {}
                }
                match source.observe() {
                    Ok(snapshot) => publish(snapshot),
                    Err(_) => break,
                }
            }
        })
        .map_err(|_| Issue::Unavailable)?;
    let subscription = Subscription {
        records,
        stop,
        wake: refresh,
        worker: Some(worker),
    };
    initialized.recv().map_err(|_| Issue::Unavailable)??;
    Ok(subscription)
}

struct Publisher {
    current: Option<Snapshot>,
    sender: Sender<Event>,
    pending: Receiver<Event>,
}

impl Publisher {
    fn new(capacity: usize) -> (Self, Receiver<Event>) {
        let (sender, pending) = bounded(capacity);
        (
            Self {
                current: None,
                sender,
                pending: pending.clone(),
            },
            pending,
        )
    }

    fn publish(&mut self, mut next: Snapshot) {
        next.normalize();
        if let Some(current) = &self.current {
            let changes = current.changes(&next);
            if changes.is_empty() {
                return;
            }
            next.generation = current.generation + 1;
            let event = Event::Changes {
                schema_version: next.schema_version,
                generation: next.generation,
                observed_at_unix_ms: next.observed_at_unix_ms,
                changes,
            };
            if self.sender.try_send(event).is_ok() {
                self.current = Some(next);
                return;
            }
            // Only this worker produces records. Discard the entire backlog before rebasing.
            while self.pending.try_recv().is_ok() {}
        }
        let _ = self
            .sender
            .try_send(Event::Snapshot(Box::new(next.clone())));
        self.current = Some(next);
    }
}

#[cfg(test)]
mod tests;
