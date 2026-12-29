# macOS audio API spike

Run from the workspace root with Rust and the macOS Command Line Tools installed.

```sh
cargo run -- status
cargo run -- status --json
cargo run -- devices
cargo run -- processes
cargo test --workspace
```

All three commands accept `--json`. Each invocation takes one sample. Full snapshots start at generation zero and timestamp the start of observation in Unix milliseconds. HAL reads are sequential, so a device or process may disappear during a sample. The provisional schema wraps readings in `{"Ok": value}` or `{"Err": reason}`. A successful null default means HAL returned object ID zero. An empty successful association list means the query returned no IDs. Numeric HAL errors preserve the OSStatus.

## Findings

Tested on macOS 27.3.1 with SDK 27.3. The unrestricted CLI observed seven devices, all three defaults and 29 process objects in one sample. The development sandbox returned successful empty lists and zero defaults on the same machine. Empty results alone cannot establish inactivity in a restricted environment.

- `objc2-core-audio` 0.3.2 covers the HAL getters and selectors used here. The adapter reads stream IDs by scope for device capabilities and exposes transport codes as FourCC strings.
- `kAudioProcessPropertyDevices` explicitly supports input and output scopes in the installed header. The CLI reads each independently of running flags. Idle clients returned successful empty arrays in the sample. Active routing accuracy, including browser helpers, remains unverified.
- The adapter checks `CBManager.authorization` before calling IOBluetooth. This conservative gate avoids requesting access. It reported denied in the sandbox and undetermined outside it. Whether this check accurately predicts IOBluetooth access needs validation. The authorized path uses typed Objective-C messages through `objc2` for paired devices, addresses, names and local connection flags. The SDK documents a nil paired list when no devices are paired.
- Only `status` queries Bluetooth. Its JSON can contain system-wide paired device addresses, HAL UIDs and process metadata. Treat redirected output as private. No association is inferred from names or defaults.

## Remaining validation

Test the provisional macOS 14.2 baseline, microphone access denied, Bluetooth access granted and denied in a signed app, empty paired lists, active input and output, and AirPods handoff. The spike creates no taps, starts no audio streams and makes no routing or connection requests. It does not yet test notification coverage or provide a live activity indicator.

## References

Paths relative to `$(xcrun --show-sdk-path)/System/Library/Frameworks` in SDK 27.3

- `CoreAudio.framework/Headers/AudioHardware.h` — system, device and process properties
- `CoreBluetooth.framework/Headers/CBManager.h` — authorization states
- `IOBluetooth.framework/Headers/objc/IOBluetoothDevice.h` — paired device and connection metadata
- [Sonoxide technical design](specification.md)
