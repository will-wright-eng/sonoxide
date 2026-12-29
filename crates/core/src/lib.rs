use serde::Serialize;

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
pub use macos::{devices, processes, snapshot};

pub type Reading<T> = Result<T, Issue>;

#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Issue {
    Unsupported,
    Denied,
    PermissionUndetermined,
    Unavailable,
    InvalidData,
    Hal(i32),
}

#[derive(Debug, Serialize)]
pub struct Snapshot {
    pub schema_version: u32,
    pub generation: u64,
    pub observed_at_unix_ms: u64,
    pub defaults: SystemDefaults,
    pub devices: Reading<Vec<AudioDevice>>,
    pub processes: Reading<Vec<AudioProcess>>,
    pub bluetooth: Reading<Vec<BluetoothDevice>>,
}

#[derive(Debug, Serialize)]
pub struct SystemDefaults {
    pub input: Reading<Option<u32>>,
    pub output: Reading<Option<u32>>,
    pub system_output: Reading<Option<u32>>,
}

#[derive(Debug, Serialize)]
pub struct AudioDevice {
    pub id: u32,
    pub uid: Reading<String>,
    pub name: Reading<String>,
    pub input: Reading<bool>,
    pub output: Reading<bool>,
    pub transport: Reading<String>,
}

#[derive(Debug, Serialize)]
pub struct AudioProcess {
    pub id: u32,
    pub pid: Reading<i32>,
    pub bundle_id: Reading<String>,
    pub input: Activity,
    pub output: Activity,
}

#[derive(Debug, Serialize)]
pub struct Activity {
    pub running: Reading<bool>,
    pub observed_device_ids: Reading<Vec<u32>>,
}

#[derive(Debug, Serialize)]
pub struct BluetoothDevice {
    pub address: Reading<String>,
    pub name: Reading<String>,
    pub connected: bool,
}

#[cfg(not(target_os = "macos"))]
pub fn snapshot() -> Reading<Snapshot> {
    Err(Issue::Unsupported)
}

#[cfg(not(target_os = "macos"))]
pub fn devices() -> Reading<Vec<AudioDevice>> {
    Err(Issue::Unsupported)
}

#[cfg(not(target_os = "macos"))]
pub fn processes() -> Reading<Vec<AudioProcess>> {
    Err(Issue::Unsupported)
}
