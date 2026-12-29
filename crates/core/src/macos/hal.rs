use crate::*;
use objc2_core_audio::*;
use objc2_core_foundation::{CFRetained, CFString};
use std::ptr::{self, NonNull};

const SYSTEM: u32 = kAudioObjectSystemObject as u32;
const GLOBAL: u32 = kAudioObjectPropertyScopeGlobal;
const INPUT: u32 = kAudioObjectPropertyScopeInput;
const OUTPUT: u32 = kAudioObjectPropertyScopeOutput;

fn check(status: i32) -> Reading<()> {
    match status {
        0 => Ok(()),
        s if s == kAudioHardwareUnknownPropertyError => Err(Issue::Unsupported),
        s if s == kAudioDevicePermissionsError => Err(Issue::Denied),
        s => Err(Issue::Hal(s)),
    }
}

pub(super) fn address(selector: u32, scope: u32) -> AudioObjectPropertyAddress {
    AudioObjectPropertyAddress {
        mSelector: selector,
        mScope: scope,
        mElement: kAudioObjectPropertyElementMain,
    }
}

/// # Safety
///
/// The selector must match the buffer's element type and ownership convention.
unsafe fn read<T>(
    id: u32,
    property: &AudioObjectPropertyAddress,
    buffer: &mut [T],
) -> Reading<usize> {
    let capacity = size_of_val(buffer);
    let mut bytes = u32::try_from(capacity).map_err(|_| Issue::InvalidData)?;
    // SAFETY: HAL writes synchronously, with ioDataSize bounding the write in bytes.
    check(unsafe {
        AudioObjectGetPropertyData(
            id,
            NonNull::from(property),
            0,
            ptr::null(),
            NonNull::from(&mut bytes),
            NonNull::from(&mut buffer[0]).cast(),
        )
    })?;
    let bytes = bytes as usize;
    if bytes > capacity || !bytes.is_multiple_of(size_of::<T>()) {
        return Err(Issue::InvalidData);
    }
    Ok(bytes / size_of::<T>())
}

fn number(id: u32, selector: u32) -> Reading<u32> {
    let mut value = [0u32];
    // SAFETY: All numeric properties queried here are 32-bit, including pid_t.
    match unsafe { read(id, &address(selector, GLOBAL), &mut value) }? {
        1 => Ok(value[0]),
        _ => Err(Issue::InvalidData),
    }
}

fn string(id: u32, selector: u32) -> Reading<String> {
    let mut value = [ptr::null_mut::<CFString>()];
    // SAFETY: UID, name and bundle ID transfer a +1 CFStringRef to the caller.
    if unsafe { read(id, &address(selector, GLOBAL), &mut value) }? != 1 {
        return Err(Issue::InvalidData);
    }
    let raw = NonNull::new(value[0]).ok_or(Issue::Unavailable)?;
    // SAFETY: The pointer is non-null and owns the +1 reference returned by read.
    let text = unsafe { CFRetained::from_raw(raw) }.to_string();
    if text.is_empty() {
        Err(Issue::Unavailable)
    } else {
        Ok(text)
    }
}

fn ids(id: u32, selector: u32, scope: u32) -> Reading<Vec<u32>> {
    let property = address(selector, scope);
    // A process or device can appear between the size and data queries.
    for _ in 0..3 {
        let mut bytes = 0;
        // SAFETY: HAL reads the property and writes one u32 synchronously. Both outlive the call.
        check(unsafe {
            AudioObjectGetPropertyDataSize(
                id,
                NonNull::from(&property),
                0,
                ptr::null(),
                NonNull::from(&mut bytes),
            )
        })?;
        if bytes == 0 {
            return Ok(vec![]);
        }
        if !bytes.is_multiple_of(4) {
            return Err(Issue::InvalidData);
        }
        let mut values = vec![0u32; bytes as usize / 4];
        // SAFETY: Device, process and stream lists are arrays of AudioObjectID.
        match unsafe { read(id, &property, &mut values) } {
            Err(Issue::Hal(s)) if s == kAudioHardwareBadPropertySizeError => continue,
            result => {
                values.truncate(result?);
                return Ok(values);
            }
        }
    }
    Err(Issue::Unavailable)
}

pub(super) fn defaults() -> SystemDefaults {
    let default = |selector| number(SYSTEM, selector).map(|id| (id != 0).then_some(id));
    SystemDefaults {
        input: default(kAudioHardwarePropertyDefaultInputDevice),
        output: default(kAudioHardwarePropertyDefaultOutputDevice),
        system_output: default(kAudioHardwarePropertyDefaultSystemOutputDevice),
    }
}

pub fn devices() -> Reading<Vec<AudioDevice>> {
    Ok(ids(SYSTEM, kAudioHardwarePropertyDevices, GLOBAL)?
        .into_iter()
        .map(|id| {
            let capability =
                |scope| ids(id, kAudioDevicePropertyStreams, scope).map(|v| !v.is_empty());
            AudioDevice {
                id,
                name: string(id, kAudioObjectPropertyName),
                uid: string(id, kAudioDevicePropertyDeviceUID),
                input: capability(INPUT),
                output: capability(OUTPUT),
                transport: number(id, kAudioDevicePropertyTransportType).map(|code| {
                    if code == 0 {
                        "unknown".into()
                    } else {
                        String::from_utf8_lossy(&code.to_be_bytes()).into_owned()
                    }
                }),
            }
        })
        .collect())
}

pub fn processes() -> Reading<Vec<AudioProcess>> {
    Ok(
        ids(SYSTEM, kAudioHardwarePropertyProcessObjectList, GLOBAL)?
            .into_iter()
            .map(|id| {
                let activity = |selector, scope| Activity {
                    running: number(id, selector).map(|value| value != 0),
                    observed_device_ids: ids(id, kAudioProcessPropertyDevices, scope),
                };
                AudioProcess {
                    id,
                    pid: number(id, kAudioProcessPropertyPID).map(u32::cast_signed),
                    bundle_id: string(id, kAudioProcessPropertyBundleID),
                    input: activity(kAudioProcessPropertyIsRunningInput, INPUT),
                    output: activity(kAudioProcessPropertyIsRunningOutput, OUTPUT),
                }
            })
            .collect(),
    )
}
