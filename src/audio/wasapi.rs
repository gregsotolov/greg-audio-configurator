//! Windows Core Audio (MMDevice API) backend. Must be used on a thread with COM initialized.

use super::policy_config::{CLSID_POLICY_CONFIG_CLIENT, IPolicyConfig};
use super::{AudioBackend, Defaults, DevState, Device, Flow, Role};
use windows::Win32::Devices::FunctionDiscovery::{PKEY_Device_FriendlyName, PKEY_DeviceInterface_FriendlyName};
use windows::Win32::Foundation::PROPERTYKEY;
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::{
    DEVICE_STATE, DEVICE_STATE_ACTIVE, DEVICE_STATE_DISABLED, DEVICE_STATE_UNPLUGGED, EDataFlow, ERole, IMMDevice,
    IMMDeviceEnumerator, IMMEndpoint, MMDeviceEnumerator, eAll, eCapture, eCommunications, eConsole, eMultimedia,
    eRender,
};
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance, CoTaskMemFree, STGM_READ};
use windows::Win32::UI::Shell::PropertiesSystem::IPropertyStore;
use windows::core::{GUID, Interface, PCWSTR, PWSTR};

/// Tags volume changes made by this app so their notifications can be told apart.
pub const EVENT_CONTEXT: GUID = GUID::from_u128(0x5b0c1e2a_7d4f_4c8e_9a61_3f2d8e9b7c10);

pub struct Wasapi {
    enumerator: IMMDeviceEnumerator,
    policy: IPolicyConfig,
}

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

unsafe fn take_pwstr(p: PWSTR) -> String {
    let s = unsafe { p.to_string() }.unwrap_or_default();
    unsafe { CoTaskMemFree(Some(p.0 as *const _)) };
    s
}

fn prop_string(store: &IPropertyStore, key: &PROPERTYKEY) -> String {
    unsafe { store.GetValue(key) }.map(|v| v.to_string()).unwrap_or_default()
}

fn edata(flow: Flow) -> EDataFlow {
    match flow {
        Flow::Output => eRender,
        Flow::Input => eCapture,
    }
}

impl Wasapi {
    pub fn new() -> windows::core::Result<Self> {
        unsafe {
            let enumerator: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let policy: IPolicyConfig = CoCreateInstance(&CLSID_POLICY_CONFIG_CLIENT, None, CLSCTX_ALL)?;
            Ok(Wasapi { enumerator, policy })
        }
    }

    pub fn enumerator(&self) -> &IMMDeviceEnumerator {
        &self.enumerator
    }

    /// Lists render and capture endpoints that are active, disabled or unplugged.
    pub fn list(&self) -> Vec<Device> {
        let mask = DEVICE_STATE(DEVICE_STATE_ACTIVE.0 | DEVICE_STATE_DISABLED.0 | DEVICE_STATE_UNPLUGGED.0);
        let mut out = Vec::new();
        let Ok(coll) = (unsafe { self.enumerator.EnumAudioEndpoints(eAll, mask) }) else {
            return out;
        };
        let count = unsafe { coll.GetCount() }.unwrap_or(0);
        for i in 0..count {
            if let Ok(dev) = unsafe { coll.Item(i) }
                && let Some(d) = self.describe(&dev)
            {
                out.push(d);
            }
        }
        out.sort_by_key(|d| d.name.to_lowercase());
        out
    }

    fn describe(&self, dev: &IMMDevice) -> Option<Device> {
        unsafe {
            let id = take_pwstr(dev.GetId().ok()?);
            let flow = match dev.cast::<IMMEndpoint>().ok()?.GetDataFlow().ok()? {
                f if f == eRender => Flow::Output,
                _ => Flow::Input,
            };
            let state = match dev.GetState().ok()? {
                s if s == DEVICE_STATE_ACTIVE => DevState::Active,
                s if s == DEVICE_STATE_DISABLED => DevState::Disabled,
                s if s == DEVICE_STATE_UNPLUGGED => DevState::Unplugged,
                _ => DevState::NotPresent,
            };
            let (name, adapter) = match dev.OpenPropertyStore(STGM_READ) {
                Ok(store) => (
                    prop_string(&store, &PKEY_Device_FriendlyName),
                    prop_string(&store, &PKEY_DeviceInterface_FriendlyName),
                ),
                Err(_) => (String::new(), String::new()),
            };
            let name = if name.is_empty() { "Unknown device".to_string() } else { name };
            let (volume, muted) = if state == DevState::Active {
                match dev.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None) {
                    Ok(ep) => (ep.GetMasterVolumeLevelScalar().ok(), ep.GetMute().ok().map(|b| b.as_bool())),
                    Err(_) => (None, None),
                }
            } else {
                (None, None)
            };
            Some(Device { id, name, adapter, flow, state, volume, muted })
        }
    }

    pub fn default_id(&self, flow: Flow, role: ERole) -> Option<String> {
        unsafe {
            let dev = self.enumerator.GetDefaultAudioEndpoint(edata(flow), role).ok()?;
            Some(take_pwstr(dev.GetId().ok()?))
        }
    }

    pub fn defaults(&self) -> Defaults {
        Defaults {
            output: self.default_id(Flow::Output, eConsole),
            input: self.default_id(Flow::Input, eConsole),
            comm_output: self.default_id(Flow::Output, eCommunications),
            comm_input: self.default_id(Flow::Input, eCommunications),
        }
    }

    pub fn device(&self, id: &str) -> windows::core::Result<IMMDevice> {
        let w = wide(id);
        unsafe { self.enumerator.GetDevice(PCWSTR(w.as_ptr())) }
    }

    pub fn endpoint_volume(&self, id: &str) -> windows::core::Result<IAudioEndpointVolume> {
        unsafe { self.device(id)?.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None) }
    }
}

impl AudioBackend for Wasapi {
    fn set_default(&self, id: &str, _flow: Flow, role: Role) -> Result<(), String> {
        let w = wide(id);
        let roles: &[ERole] = match role {
            Role::Default => &[eConsole, eMultimedia],
            Role::Communications => &[eCommunications],
        };
        for r in roles {
            unsafe { self.policy.SetDefaultEndpoint(PCWSTR(w.as_ptr()), *r) }
                .ok()
                .map_err(|e| format!("Could not set default device: {}", e.message()))?;
        }
        Ok(())
    }

    fn set_volume(&self, id: &str, volume: f32) -> Result<(), String> {
        let ep = self.endpoint_volume(id).map_err(|e| e.message().to_string())?;
        unsafe { ep.SetMasterVolumeLevelScalar(volume.clamp(0.0, 1.0), &EVENT_CONTEXT) }
            .map_err(|e| e.message().to_string())
    }

    fn set_mute(&self, id: &str, mute: bool) -> Result<(), String> {
        let ep = self.endpoint_volume(id).map_err(|e| e.message().to_string())?;
        unsafe { ep.SetMute(mute, &EVENT_CONTEXT) }.map_err(|e| e.message().to_string())
    }
}
