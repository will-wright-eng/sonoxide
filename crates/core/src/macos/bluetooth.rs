use crate::*;
use objc2::{
    class, msg_send,
    rc::{Retained, autoreleasepool},
    runtime::AnyObject,
};
use objc2_foundation::{NSArray, NSString};

#[link(name = "IOBluetooth", kind = "framework")]
unsafe extern "C" {}

#[link(name = "CoreBluetooth", kind = "framework")]
unsafe extern "C" {}

pub(super) fn paired() -> Reading<Vec<BluetoothDevice>> {
    autoreleasepool(|_| {
        // CBManager.authorization is a class property. Avoid starting a manager or prompting.
        let authorization: isize = unsafe { msg_send![class!(CBManager), authorization] };
        match authorization {
            0 => return Err(Issue::PermissionUndetermined),
            1 | 2 => return Err(Issue::Denied),
            3 => (),
            _ => return Err(Issue::Unavailable),
        }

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
                }
            })
            .collect())
    })
}
