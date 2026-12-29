# macOS audio API spike

Run from the workspace root with Rust and the macOS Command Line Tools installed.

```sh
cargo run -- status
cargo run -- status --json
cargo run -- devices
cargo run -- processes
cargo test --workspace
```

All three snapshot commands accept `--json`. Each snapshot command takes one sample. Full snapshots start at generation zero and timestamp the start of observation in Unix milliseconds. HAL reads are sequential, so a device or process may disappear during a sample. The provisional schema wraps readings in `{"Ok": value}` or `{"Err": reason}`. A successful null default means HAL returned object ID zero. An empty successful association list means the query returned no IDs. Numeric HAL errors preserve the OSStatus.

## Findings

Tested on macOS 27.3.1 with SDK 27.3. The unrestricted CLI observed seven devices, all three defaults and 29 process objects in one sample. The development sandbox returned successful empty lists and zero defaults on the same machine. Empty results alone cannot establish inactivity in a restricted environment.

- `objc2-core-audio` 0.3.2 covers the HAL getters and selectors used here. The adapter reads stream IDs by scope for device capabilities and exposes transport codes as FourCC strings.
- `kAudioProcessPropertyDevices` explicitly supports input and output scopes in the installed header. The CLI reads each independently of running flags. Idle clients returned successful empty arrays in the sample. A muted `afplay` run reported output activity and the default output's HAL ID, then removal of the process. Input routing and browser helpers remain unverified.
- The adapter checks `CBManager.authorization` before calling IOBluetooth. This conservative gate avoids requesting access. It reported denied in the sandbox and undetermined outside it. Whether this check accurately predicts IOBluetooth access needs validation. The authorized path uses typed Objective-C messages through `objc2` for paired devices, addresses, names and local connection flags. The SDK documents a nil paired list when no devices are paired.
- Only `status` queries Bluetooth. Its JSON can contain system-wide paired device addresses, HAL UIDs and process metadata. Treat redirected output as private. No association is inferred from names or defaults.
- On macOS 27.3.1, AirPods appear as two HAL devices whose UIDs are the Bluetooth address followed by `:input` and `:output`. Each paired device reports `uid_matched_device_ids`, the HAL devices with a Bluetooth transport and an equal address in that UID format. An empty list means no match. Missing or malformed evidence is an error. This UID format is observed, not documented by Apple.

## Live observation

Run `make watch` or `cargo run -- watch --json`. Both stream JSON Lines to stdout. Stop with Ctrl-C. A new subscription starts its own observer and generation sequence.

1. Replace local state on every `snapshot`, including the first record.
2. Apply each `changes` array in order as one generation. Each record includes `schema_version`, `generation` and `observed_at_unix_ms`. Unchanged samples emit nothing.
3. Key devices and processes by HAL ID. Additions and metadata changes carry whole objects. A removal carries the ID. Activity and association updates replace both directions of the corresponding process field. Defaults, Bluetooth, listener errors and list resets replace their entire section. An absent `listener_errors` field on a snapshot means no registration errors were reported.
4. The worker queues up to 32 records. On overflow it discards pending records and queues a current snapshot. The next batch follows that snapshot's generation. A consumer that independently loses records must resubscribe to obtain a new baseline.

Core Audio notifications trigger a fresh sample after a 40 ms coalescing window. The worker also samples after 15 seconds without notifications to cover Bluetooth and unavailable listeners. Short transitions can be missed. Bluetooth has no dedicated notification listener yet.

On the unrestricted test Mac, starting a second watcher produced a `process_added` event in the first watcher. Stopping the second produced `process_removed` in the following generation. Neither watcher reported registration errors. Both exited successfully on SIGINT. `watch` always emits JSON Lines, with or without `--json`, and exits when its reader closes the pipe.

## Menu bar

Run `make menubar` to start the AppKit accessory from the terminal, or `make run-app` to build and open `target/Sonoxide.app`. Open the status item for system defaults, active processes and their observed devices, audio devices and Bluetooth status. Choose **Quit Sonoxide** or press Ctrl-C in the terminal to exit.

| Indicator | Meaning |
|---|---|
| Filled microphone | At least one process reports active input, including virtual input. |
| Outlined microphone | All current input flags are false and the process list appears complete. |
| Outlined microphone with `?` | Activity is unknown, including stale observations and the restricted HAL result described above. |

The main run loop checks for the latest snapshot every 250 ms. The observer refreshes the timestamp even when state is unchanged. Observations older than 30 seconds expire. These timings are provisional. Active input alone cannot identify a physical microphone.

The app launched on macOS 27.3.1 and exited cleanly on SIGINT. The menu model has automated coverage for incomplete observations, duplicate device names and virtual input.

The Bluetooth section lists connected devices that match an audio device, plus connected devices whose match is unknown. HAL devices matched to the same Bluetooth device share one row under **Audio devices**. The CLI still lists every paired and HAL device.

### Bluetooth access

Only the bundled app can request Bluetooth access. Choose **Allow Bluetooth Access…** in its menu. The item appears while permission is undetermined and is hidden when the process has no usage description, because macOS terminates such a process on request. The request creates a `CBCentralManager` and never scans or connects. The CLI never prompts and reports the authorization macOS gives it.

The bundle is ad hoc signed by default, so macOS may ask again after a rebuild. Pass a certificate for a stable identity:

```sh
make app SIGN_IDENTITY="<certificate name>"
```

## Remaining validation

Test the provisional macOS 14.2 baseline, microphone access denied, Bluetooth access granted and denied in a signed app, empty paired lists, active input and output, and AirPods handoff. The spike creates no taps, starts no audio streams and makes no routing or connection requests. In one test the default input and output moved to AirPods about two seconds after muted playback ended. The cause is unknown. Repeat AirPods handoff with and without Sonoxide running.

Confirm the Bluetooth prompt, and that paired devices load from the observer thread once access is granted. Verify the visible menu and activity transitions against controlled playback and capture sessions.

## References

Paths relative to `$(xcrun --show-sdk-path)/System/Library/Frameworks` in SDK 27.3

- `CoreAudio.framework/Headers/AudioHardware.h` — system, device and process properties
- `CoreBluetooth.framework/Headers/CBManager.h` — authorization states
- `IOBluetooth.framework/Headers/objc/IOBluetoothDevice.h` — paired device and connection metadata
- [Sonoxide technical design](specification.md)
