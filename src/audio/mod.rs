//! Audio device model shared by the engine, service and UI, plus the Windows backend.

pub mod com;
pub mod notify;
pub mod policy_config;
pub mod wasapi;

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Flow {
    Output,
    Input,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum DevState {
    Active,
    Disabled,
    Unplugged,
    NotPresent,
}

impl DevState {
    pub fn label(self) -> &'static str {
        match self {
            DevState::Active => "Ready",
            DevState::Disabled => "Disabled",
            DevState::Unplugged => "Not connected",
            DevState::NotPresent => "Not present",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Device {
    pub id: String,
    /// Full friendly name, e.g. "Speakers (Realtek(R) Audio)".
    pub name: String,
    /// Adapter / interface name, e.g. "Realtek(R) Audio".
    pub adapter: String,
    pub flow: Flow,
    pub state: DevState,
    pub volume: Option<f32>,
    pub muted: Option<bool>,
}

impl Device {
    pub fn active(&self) -> bool {
        self.state == DevState::Active
    }
}

/// "Default" sets Windows' console and multimedia roles together, which is what the
/// Sound settings page calls the default device.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Role {
    Default,
    Communications,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Defaults {
    pub output: Option<String>,
    pub input: Option<String>,
    pub comm_output: Option<String>,
    pub comm_input: Option<String>,
}

impl Defaults {
    pub fn get(&self, flow: Flow, role: Role) -> Option<&str> {
        match (flow, role) {
            (Flow::Output, Role::Default) => self.output.as_deref(),
            (Flow::Input, Role::Default) => self.input.as_deref(),
            (Flow::Output, Role::Communications) => self.comm_output.as_deref(),
            (Flow::Input, Role::Communications) => self.comm_input.as_deref(),
        }
    }
}

/// Events raised by Windows (from COM callback threads).
#[derive(Clone, Debug)]
pub enum AudioEvent {
    DevicesChanged,
    DefaultChanged,
    Volume { id: String, volume: f32, muted: bool },
}

/// The operations the preset engine needs, so it can be tested without hardware.
pub trait AudioBackend {
    fn set_default(&self, id: &str, flow: Flow, role: Role) -> Result<(), String>;
    fn set_volume(&self, id: &str, volume: f32) -> Result<(), String>;
    fn set_mute(&self, id: &str, mute: bool) -> Result<(), String>;
}
