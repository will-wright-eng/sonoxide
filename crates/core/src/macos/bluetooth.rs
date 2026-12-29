use crate::*;
use dispatch2::DispatchQueue;
use objc2::{
    MainThreadMarker, class, msg_send,
    rc::{Retained, autoreleasepool},
    runtime::{AnyObject, NSObject},
};
use objc2_foundation::{NSArray, NSString};

#[link(name = "IOBluetooth", kind = "framework")]
unsafe extern "C" {}

#[link(name = "CoreBluetooth", kind = "framework")]
unsafe extern "C" {}

pub fn bluetooth_access() -> Reading<()> {
    // CBManager.authorization is a class property. Avoid starting a manager or prompting.
    let authorization: isize = unsafe { msg_send![class!(CBManager), authorization] };
    match authorization {
        0 => Err(Issue::PermissionUndetermined),
        1 | 2 => Err(Issue::Denied),
        3 => Ok(()),
        _ => Err(Issue::Unavailable),
    }
}

/// Keeps the system permission prompt alive. Hold it until [`bluetooth_access`] is determined.
///
/// macOS terminates a process that requests access without `NSBluetoothAlwaysUsageDescription`.
pub struct BluetoothAccessRequest {
    _manager: Retained<NSObject>,
}

impl BluetoothAccessRequest {
    pub fn new(_: MainThreadMarker) -> Self {
        // Creating a central manager is what triggers the prompt. It never scans or connects.
        let manager = unsafe {
            let delegate: Option<&AnyObject> = None;
            let queue: Option<&DispatchQueue> = None;
            msg_send![
                msg_send![class!(CBCentralManager), alloc],
                initWithDelegate: delegate,
                queue: queue
            ]
        };
        Self { _manager: manager }
    }
}

pub(super) fn paired() -> Reading<Vec<BluetoothDevice>> {
    autoreleasepool(|_| {
        bluetooth_access()?;

        // IOBluetoothDevice.pairedDevices returns a nullable NSArray of IOBluetoothDevice.
        // Retained keeps each Objective-C result alive until its contents are copied.
        let devices: Option<Retained<NSArray<AnyObject>>> =
            unsafe { msg_send![class!(IOBluetoothDevice), pairedDevices] };
        let Some(devices) = devices else {
            return Ok(Vec::new());
        };
        Ok(devices
            .iter()
            .map(|device| unsafe {
                let name: Option<Retained<NSString>> = msg_send![&*device, name];
                let address: Option<Retained<NSString>> = msg_send![&*device, addressString];
                BluetoothDevice {
                    name: name.map(|s| s.to_string()).ok_or(Issue::Unavailable),
                    address: address.map(|s| s.to_string()).ok_or(Issue::Unavailable),
                    connected: msg_send![&*device, isConnected],
                    uid_matched_device_ids: Err(Issue::Unavailable),
                }
            })
            .collect())
    })
}
