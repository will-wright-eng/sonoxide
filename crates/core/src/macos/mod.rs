mod bluetooth;
mod hal;
pub use bluetooth::{BluetoothAccessRequest, bluetooth_access};
pub use hal::{devices, processes};

use crate::*;
use std::time::{SystemTime, UNIX_EPOCH};

pub fn snapshot() -> Reading<Snapshot> {
    let observed_at = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| Issue::Unavailable)?;
    let observed_at_unix_ms =
        u64::try_from(observed_at.as_millis()).map_err(|_| Issue::InvalidData)?;
    let devices = hal::devices();
    let mut bluetooth = bluetooth::paired();
    association::match_uids(&mut bluetooth, &devices);
    Ok(Snapshot {
        schema_version: 1,
        generation: 0,
        listener_errors: vec![],
        observed_at_unix_ms,
        defaults: hal::defaults(),
        devices,
        processes: hal::processes(),
        bluetooth,
    })
}

mod listeners;
pub(crate) use listeners::Listeners;
