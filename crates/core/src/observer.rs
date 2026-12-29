use crate::*;
use crossbeam_channel::{Receiver, Sender, bounded, select};
use std::{
    thread::{self, JoinHandle},
    time::Duration,
};

pub struct Subscription {
    records: Receiver<Event>,
    stop: Sender<()>,
    worker: Option<JoinHandle<()>>,
}

impl Subscription {
    pub fn recv_timeout(
        &self,
        timeout: Duration,
    ) -> Result<Event, crossbeam_channel::RecvTimeoutError> {
        self.records.recv_timeout(timeout)
    }
}

impl Drop for Subscription {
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
        start(macos::Listeners::new)
    }
    #[cfg(not(target_os = "macos"))]
    {
        Err(Issue::Unsupported)
    }
}

pub(crate) trait Source {
    fn observe(&mut self) -> Reading<Snapshot>;
}

fn start<S: Source>(
    factory: impl FnOnce(Sender<()>) -> S + Send + 'static,
) -> Reading<Subscription> {
    let (stop, shutdown) = bounded(1);
    let (wake, invalidated) = bounded(1);
    let (ready, initialized) = bounded(1);
    let (mut publisher, records) = Publisher::new(32);
    let worker = thread::Builder::new()
        .name("sonoxide-observer".into())
        .spawn(move || {
            let mut source = factory(wake);
            match source.observe() {
                Ok(first) => {
                    publisher.publish(first);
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
                    Ok(snapshot) => publisher.publish(snapshot),
                    Err(_) => break,
                }
            }
        })
        .map_err(|_| Issue::Unavailable)?;
    let subscription = Subscription {
        records,
        stop,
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
