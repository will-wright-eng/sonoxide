use crate::*;

fn hex_octets(address: &str) -> Option<[u8; 6]> {
    let mut octets = [0; 6];
    let mut parts = address.split(['-', ':']);
    for octet in &mut octets {
        let part = parts.next().filter(|p| p.len() == 2)?;
        *octet = u8::from_str_radix(part, 16).ok()?;
    }
    parts.next().is_none().then_some(octets)
}

fn uid_address(device: &AudioDevice) -> Option<[u8; 6]> {
    if !matches!(device.transport.as_deref(), Ok("blue" | "blea")) {
        return None;
    }
    // Bluetooth HAL UIDs observed on macOS 27.3 are "<address>:input" and "<address>:output".
    let uid = device.uid.as_ref().ok()?;
    hex_octets(
        uid.strip_suffix(":input")
            .or_else(|| uid.strip_suffix(":output"))?,
    )
}

pub(crate) fn match_uids(
    bluetooth: &mut Reading<Vec<BluetoothDevice>>,
    devices: &Reading<Vec<AudioDevice>>,
) {
    let Ok(bluetooth) = bluetooth else { return };
    for b in bluetooth {
        b.uid_matched_device_ids = match (devices, &b.address) {
            (Err(e), _) | (_, Err(e)) => Err(*e),
            (Ok(devices), Ok(address)) => hex_octets(address)
                .map(|address| {
                    devices
                        .iter()
                        .filter(|d| uid_address(d) == Some(address))
                        .map(|d| d.id)
                        .collect()
                })
                .ok_or(Issue::InvalidData),
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn audio(id: u32, uid: &str, transport: &str) -> AudioDevice {
        AudioDevice {
            id,
            uid: Ok(uid.into()),
            name: Ok("Headphones".into()),
            input: Ok(true),
            output: Ok(true),
            transport: Ok(transport.into()),
        }
    }

    fn paired(address: Reading<String>) -> Reading<Vec<BluetoothDevice>> {
        Ok(vec![BluetoothDevice {
            address,
            name: Ok("Headphones".into()),
            connected: true,
            uid_matched_device_ids: Err(Issue::Unavailable),
        }])
    }

    fn matched(address: Reading<String>, devices: Reading<Vec<AudioDevice>>) -> Reading<Vec<u32>> {
        let mut bluetooth = paired(address);
        match_uids(&mut bluetooth, &devices);
        bluetooth.unwrap().remove(0).uid_matched_device_ids
    }

    #[test]
    fn address_matches_both_directions_but_never_names_or_other_transports() {
        let devices = vec![
            audio(1, "02-00-00-AA-BB-CC:input", "blue"),
            audio(2, "02-00-00-AA-BB-CC:output", "blue"),
            audio(3, "02-00-00-AA-BB-CD:output", "blue"),
            audio(4, "02-00-00-AA-BB-CC:output", "usb "),
            audio(5, "Headphones", "blue"),
        ];
        assert_eq!(
            matched(Ok("02-00-00-aa-bb-cc".into()), Ok(devices)),
            Ok(vec![1, 2])
        );
    }

    #[test]
    fn missing_evidence_is_not_reported_as_no_match() {
        assert_eq!(
            matched(Err(Issue::Unavailable), Ok(vec![])),
            Err(Issue::Unavailable)
        );
        assert_eq!(
            matched(Ok("02-00-00-aa-bb-cc".into()), Err(Issue::Denied)),
            Err(Issue::Denied)
        );
        assert_eq!(
            matched(Ok("garbled".into()), Ok(vec![])),
            Err(Issue::InvalidData)
        );
    }
}
