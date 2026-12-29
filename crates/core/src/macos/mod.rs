mod bluetooth;
mod hal;
pub use hal::{devices, processes};

use crate::*;
use std::time::{SystemTime, UNIX_EPOCH};

pub fn snapshot() -> Reading<Snapshot> {
    Ok(Snapshot {
        schema_version: 1,
        generation: 0,
        observed_at_unix_ms: SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|_| Issue::Unavailable)?
            .as_millis() as u64,
        defaults: hal::defaults(),
        devices: hal::devices(),
        processes: hal::processes(),
        bluetooth: bluetooth::paired(),
    })
}
