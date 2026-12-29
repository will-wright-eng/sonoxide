use crate::*;
use dispatch2::DispatchQueue;
use objc2::{
    MainThreadMarker, class, msg_send,
    rc::{Allocated, Retained, autoreleasepool},
    runtime::{AnyObject, NSObject},
};
use objc2_foundation::{NSArray, NSString};

#[link(name = "IOBluetooth", kind = "framework")]
unsafe extern "C" {}

#[link(name = "CoreBluetooth", kind = "framework")]
unsafe extern "C" {}

pub fn bluetooth_access() -> Reading<()> {
    // Avoid starting a manager or prompting.
    // SAFETY: CBManager.authorization is a class property returning an NSInteger-backed enum.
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
        let delegate: Option<&AnyObject> = None;
        let queue: Option<&DispatchQueue> = None;
        // SAFETY: CBCentralManager is an NSObject subclass, and alloc takes no arguments.
        let manager: Allocated<NSObject> = unsafe { msg_send![class!(CBCentralManager), alloc] };
        // SAFETY: The delegate and queue are both nullable, and nil selects the main queue.
        let manager = unsafe { msg_send![manager, initWithDelegate: delegate, queue: queue] };
        Self { _manager: manager }
    }
}

pub(super) fn paired() -> Reading<Vec<BluetoothDevice>> {
    autoreleasepool(|_| {
        bluetooth_access()?;

        // Retained keeps each Objective-C result alive until its contents are copied.
        // SAFETY: pairedDevices returns a nullable NSArray of IOBluetoothDevice.
        let devices: Option<Retained<NSArray<AnyObject>>> =
            unsafe { msg_send![class!(IOBluetoothDevice), pairedDevices] };
        let Some(devices) = devices else {
            return Ok(Vec::new());
        };
        Ok(devices
            .iter()
            .map(|device| {
                // SAFETY: IOBluetoothDevice.name is a nullable NSString.
                let name: Option<Retained<NSString>> = unsafe { msg_send![&*device, name] };
                // SAFETY: IOBluetoothDevice.addressString is a nullable NSString.
                let address: Option<Retained<NSString>> =
                    unsafe { msg_send![&*device, addressString] };
                // SAFETY: IOBluetoothDevice.isConnected takes no arguments and returns BOOL.
                let connected = unsafe { msg_send![&*device, isConnected] };
                BluetoothDevice {
                    name: name.map(|s| s.to_string()).ok_or(Issue::Unavailable),
                    address: address.map(|s| s.to_string()).ok_or(Issue::Unavailable),
                    connected,
                    uid_matched_device_ids: Err(Issue::Unavailable),
                }
            })
            .collect())
    })
}
