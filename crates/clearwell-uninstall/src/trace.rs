//! Install tracing: runs a setup program and records what it and its descendants change,
//! from the events Windows itself reports (ETW). Needs administrator rights, nothing else.

use serde::Serialize;
#[cfg(windows)]
mod etw;
#[cfg(windows)]
mod fields;
#[cfg(windows)]
mod names;
#[cfg(windows)]
pub use names::Names;
#[cfg(windows)]
mod platform;
#[cfg(windows)]
pub use platform::record;

#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Change {
    Created {
        path: String,
        dir: bool,
    },
    Renamed {
        from: String,
        to: String,
    },
    Deleted {
        path: String,
    },
    KeyCreated {
        key: String,
    },
    KeyDeleted {
        key: String,
    },
    ValueSet {
        key: String,
        name: String,
    },
    ValueDeleted {
        key: String,
        name: String,
    },
    /// `followed`: traced as the Windows Installer service, not as a descendant of the setup program.
    ProcessStarted {
        image: String,
        followed: bool,
    },
    ProcessExited,
}

#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
pub struct Event {
    pub pid: u32,
    #[serde(flatten)]
    pub change: Change,
}

#[derive(Serialize, Debug, Default)]
pub struct Recording {
    pub events: Vec<Event>,
    /// Events Windows could not deliver. Non-zero means the recording is incomplete and
    /// should not be trusted for removal.
    pub dropped: u32,
}
