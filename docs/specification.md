# Sonoxide — Technical Design

**Status:** Roadmap stages 1–4 implemented, POC validation pending · 2026-12-28  
**Target:** macOS 14.2+ (provisional, subject to API validation)

## 1. Motivation

macOS exposes Bluetooth connectivity, system audio defaults and application audio activity through different interfaces. The menu bar does not provide a complete picture of which processes are capturing or playing audio or which devices they are associated with. Automatic AirPods switching makes this particularly apparent across an iPhone, Mac mini and MacBook Pro.

Sonoxide provides a unified, local, metadata-only view of macOS audio state. It starts as an observability utility and may eventually support explicit routing and automation.

## 2. Goals and non-goals

The proof of concept will enumerate audio devices, report default input/output/system output, identify active audio processes, expose device associations where supported, and enrich devices with Bluetooth connection metadata where reliably available. It will provide a reusable Rust library, CLI and native menu bar frontend.

Deferred: daemon, IPC, persistent storage, historical analytics, dedicated inspector window, audio capture or processing, per-browser-tab instrumentation, forced switching, per-app routing, cross-device coordination, private APIs, experimental Continuity integrations, installers and automatic updates. No guarantee of per-stream routing visibility or remote iPhone state is made.

## 3. Architecture

```mermaid
flowchart TD
  CLI[sonoxide-cli] --> Core[sonoxide-core]
  UI[sonoxide-menubar] --> Core
  Core --> State[Snapshot and event engine]
  State --> Platform[macOS adapters]
  Platform --> CA[Core Audio HAL]
  Platform --> BT[IOBluetooth]
  Platform --> WS[AppKit / NSWorkspace]
```

A Cargo workspace contains three initial crates:

| Crate | Responsibility |
|---|---|
| `sonoxide-core` | Native adapters, normalized model, reconciliation, subscriptions, errors and capabilities |
| `sonoxide-cli` | Human-readable snapshots, JSON and timestamped event streaming |
| `sonoxide-menubar` | Native AppKit status item and compact dropdown |

Each frontend embeds its own core instance. No shared service or IPC is required. Keep frontend interfaces independent of native handles so a future daemon-backed implementation remains possible. A single process per frontend is sufficient; AppKit UI operations remain on the main thread.

## 4. Native integration

| Framework | Intended use | Candidate APIs |
|---|---|---|
| Core Audio HAL | Devices, defaults, process activity, associations | `AudioObjectGetPropertyData`, `AudioObjectAddPropertyListener`, `kAudioHardwarePropertyDevices`, `kAudioHardwarePropertyProcessObjectList`, `kAudioProcessPropertyDevices`, `kAudioProcessPropertyIsRunningInput`, `kAudioProcessPropertyIsRunningOutput` |
| IOBluetooth | Paired classic Bluetooth devices and local connection state | `IOBluetoothDevice`, connection notifications |
| AppKit | Menu bar and process metadata | `NSStatusBar`, `NSStatusItem`, `NSRunningApplication`, `NSWorkspace` |

Prefer maintained Rust bindings such as `objc2`, `objc2-app-kit` and `coreaudio-sys` where adequate; verify coverage and use narrowly scoped FFI for gaps. Keep unsafe code in adapters, document ownership and callback lifetimes, and avoid leaking native pointers into the model. API names and minimum OS availability above are candidates to validate against the installed SDK, not tested implementation claims.

## 5. State model

| Entity | Initial fields |
|---|---|
| AudioDevice | HAL ID, device UID, name, input/output capability, transport |
| BluetoothDevice | Local identifier, name, connection state, optional audio-device association |
| AudioProcess | HAL process object ID, PID, optional bundle ID and display name |
| AudioActivity | Process identity, input/output running flags, associated device IDs |
| SystemDefaults | Default input, output and system output device IDs |
| Snapshot | Schema version, generation, observation timestamp, entities, capabilities and warnings |

Represent unavailable values explicitly, not as false or disconnected. Track provenance and distinguish directly observed associations from inferred ones. Do not infer that a process uses the default microphone merely because it is recording. Query direction-specific device associations where supported; otherwise expose associations without claiming a direction. Treat PID and HAL IDs as session-scoped and reconcile object removal/reuse. Device UID is preferable for local identity but not a cross-device identity guarantee. Bluetooth-to-HAL correlation must not rely solely on display names.

## 6. Core interface and event processing

Illustrative Rust interface (not a finalized signature):

```rust
pub trait AudioObserver {
    fn snapshot(&self) -> Result<Snapshot, ObserveError>;
    fn subscribe(&self) -> Result<EventSubscription, ObserveError>;
}
```

Initialize native listeners and enumerate state, then reconcile changes that occurred during initialization. Native callbacks enqueue invalidation signals rather than performing expensive queries or UI work. A worker coalesces bursts, re-queries affected properties and publishes immutable snapshots and typed changes. Refresh listeners when devices or process objects appear/disappear. Use bounded queues. Start each subscription with a snapshot at generation G, then deliver one ordered batch of typed changes per subsequent generation, starting at G + 1. If overflow or a generation gap breaks continuity, discard pending changes for the affected subscription and send a fresh snapshot before resuming batches from its generation. Unregister callbacks safely on shutdown. Use a low-frequency reconciliation fallback only where notifications prove incomplete. Runtime and channel selection remain open.

Events include device added/removed, defaults changed, Bluetooth state changed, process added/removed, activity changed, associations changed and capability/error changes. Timestamp events at observation; do not imply exact hardware transition time. No persistent state is maintained.

## 7. Frontends

### CLI

Proposed commands (names provisional):

```sh
sonoxide status
sonoxide status --json
sonoxide devices
sonoxide processes
sonoxide watch --json
sonoxide watch --json > audio-events.jsonl
```

JSON snapshots and newline-delimited event output have a versioned schema. `sonoxide watch` always streams JSON, so `--json` is optional. It writes one record per line with a record type, schema version, generation and observation timestamp. The first record is a full `snapshot`. Each subsequent `changes` record contains the ordered batch for the next generation. After a gap, the stream emits a replacement `snapshot` so readers can replace their local state and continue without a separate status query.

Diagnostics go to stderr; machine-readable output stays on stdout. Handle Ctrl-C cleanly. Expose deeper native metadata opportunistically, without making it a POC requirement.

### Menu bar

Use a native status item with a compact indicator for audio input activity and optionally default device names. An active input stream may come from a virtual device and does not establish physical microphone use. Evaluate the indicator in this order:

1. **Active** if any current process observation reports input running, even when other observations are incomplete.
2. **Idle** if the process list is complete and current and every listed process has a current input flag of false.
3. **Unknown** otherwise, including when the only evidence of activity is stale.

The dropdown shows default input/output, connected audio devices, Bluetooth status, and active capture/playback processes with known device associations. Clearly label defaults versus observed process associations and unknown states. No dedicated inspector window or routing controls in v1. Exact iconography and layout remain open.

## 8. Privacy, permissions and reliability

Read metadata only; do not create audio taps, record samples, inspect content or transmit telemetry. Request only permissions actually required by the selected APIs. Validate behavior with microphone, Bluetooth and other relevant permissions denied; do not assume metadata access is permission-free. Keep state local and ephemeral. User-directed CLI redirection may persist data externally. Avoid logging device identifiers or process metadata unnecessarily. Partial failures degrade individual capabilities rather than crashing the frontend. Surface unsupported, denied, stale and unavailable states distinctly.

## 9. Testing

Use mock platform adapters to test normalization, reconciliation, event ordering, missing properties, object reuse, duplicate names, queue overflow and shutdown. Test CLI JSON schema and output separation. Reconstruct state from the initial snapshot and ordered batches, force queue overflow, and verify that the replacement snapshot and subsequent batches bring the reader back into agreement with the core. Test the input indicator with active virtual input, mixed active and unknown flags, complete inactivity, and missing or stale observations.

On real macOS hardware, exercise built-in/USB/virtual devices, AirPods connection and disconnection, default changes, browser playback, native dictation and ChatGPT voice. Compare observations with Sound settings and known controlled app configurations. Validate that observation itself does not initiate recording or trigger a Bluetooth handoff. Measure idle CPU and update latency before setting numerical performance targets.

## 10. Implementation roadmap and acceptance criteria

1. **API spike:** Build a Rust CLI that enumerates HAL devices and defaults, lists audio process objects and running flags, and probes Bluetooth state. Document SDK availability, permissions, direction-specific associations and binding gaps.
2. **Core:** Implement normalized snapshots, capabilities, mock adapters and event reconciliation. Demonstrate connect/disconnect and default/activity changes without restarting.
3. **CLI:** Deliver readable and JSON snapshots plus a JSONL stream that starts with a snapshot and recovers from gaps in place. Verify consistent schemas and graceful handling of unavailable data.
4. **Menu bar:** Build the native AppKit frontend using the same core. Display defaults and active processes, distinguish unknown associations, and update the active, idle or unknown input indicator on state changes.
5. **POC validation:** On a supported Mac, demonstrate a real AirPods handoff, playback and microphone activity scenarios; verify no audio capture or routing mutation by Sonoxide. Both frontends must build locally, function without a daemon or database, and remain usable when Bluetooth or process metadata is unavailable. If a required API cannot provide reliable observations, document the limitation and revise scope explicitly rather than fabricate a route.

## 11. Future extension points

Introduce a separate control interface only after observability is validated. Potential operations include explicit local Bluetooth connection, default device selection and application-specific routing where supported. Per-app routing may require app cooperation or additional audio infrastructure; do not assume HAL provides arbitrary route mutation. Automation policies, conflict handling, user authorization and safeguards against interrupting calls require separate design. Experimental Continuity or undocumented APIs may later live behind disabled-by-default Cargo feature flags and explicit runtime opt-in where appropriate. They are not implemented or required in v1. A daemon and persistence can be revisited when background automation or history justifies them.

## 12. Open implementation questions

- Which SDK versions and Rust bindings expose the required process properties, scopes and notifications?
- What is the actual minimum supported macOS version across all required APIs?
- Can input/output device associations be determined reliably for Chrome, dictation and ChatGPT voice, including helper processes?
- Which Bluetooth APIs and identifiers reliably correlate AirPods with HAL devices, and what happens during cross-device handoff?
- Which notifications are reliable, what threading/run-loop constraints apply, and where is reconciliation necessary?
- What permissions, entitlements, signing and app bundle configuration are required for CLI and menu bar operation?
- Which runtime, channel implementation, serialization crates and UI bindings best fit the minimal architecture?
- What performance targets are realistic on supported hardware?
- Is the Sonoxide name available for distribution? No trademark or package-name clearance has been performed.

## 13. Decision record

Agreed: Rust reusable core with CLI and menu bar; no daemon or persistent storage; general-purpose audio model with Bluetooth enrichment; deeper diagnostics optional in CLI; no inspector window; read-only metadata-first POC; defer experimental/private APIs and Continuity work behind future feature flags.

Proposed defaults requiring implementation validation: macOS 14.2+ baseline, exact crate dependencies and API selectors, command syntax, event queue design, menu layout, local build/distribution workflow and acceptance test details. Observed native behavior and remaining validation are recorded in the [API spike](api-spike.md).
