//! COM callbacks for device and volume changes. They run on Windows-owned threads, so
//! they only forward an event; making COM calls inside them can deadlock.
#![allow(non_snake_case)]

use super::AudioEvent;
use std::sync::Arc;
use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
use windows::Win32::Foundation::PROPERTYKEY;
use windows::Win32::Media::Audio::Endpoints::{
    IAudioEndpointVolume, IAudioEndpointVolumeCallback, IAudioEndpointVolumeCallback_Impl,
};
use windows::Win32::Media::Audio::{
    AUDIO_VOLUME_NOTIFICATION_DATA, DEVICE_STATE, EDataFlow, ERole, IMMDeviceEnumerator, IMMNotificationClient,
    IMMNotificationClient_Impl,
};
use windows::core::{PCWSTR, implement};

pub type Sink = Arc<dyn Fn(AudioEvent) + Send + Sync>;

#[implement(IMMNotificationClient)]
struct DeviceWatcher {
    sink: Sink,
}

impl IMMNotificationClient_Impl for DeviceWatcher_Impl {
    fn OnDeviceStateChanged(&self, _id: &PCWSTR, _state: DEVICE_STATE) -> windows::core::Result<()> {
        (self.sink)(AudioEvent::DevicesChanged);
        Ok(())
    }
    fn OnDeviceAdded(&self, _id: &PCWSTR) -> windows::core::Result<()> {
        (self.sink)(AudioEvent::DevicesChanged);
        Ok(())
    }
    fn OnDeviceRemoved(&self, _id: &PCWSTR) -> windows::core::Result<()> {
        (self.sink)(AudioEvent::DevicesChanged);
        Ok(())
    }
    fn OnDefaultDeviceChanged(&self, _flow: EDataFlow, _role: ERole, _id: &PCWSTR) -> windows::core::Result<()> {
        (self.sink)(AudioEvent::DefaultChanged);
        Ok(())
    }
    fn OnPropertyValueChanged(&self, _id: &PCWSTR, key: &PROPERTYKEY) -> windows::core::Result<()> {
        if key.fmtid == PKEY_Device_FriendlyName.fmtid && key.pid == PKEY_Device_FriendlyName.pid {
            (self.sink)(AudioEvent::DevicesChanged);
        }
        Ok(())
    }
}

/// Keeps the device notification callback registered until dropped.
pub struct DeviceRegistration {
    enumerator: IMMDeviceEnumerator,
    client: IMMNotificationClient,
}

impl DeviceRegistration {
    pub fn register(enumerator: &IMMDeviceEnumerator, sink: Sink) -> windows::core::Result<Self> {
        let client: IMMNotificationClient = DeviceWatcher { sink }.into();
        unsafe { enumerator.RegisterEndpointNotificationCallback(&client)? };
        Ok(DeviceRegistration { enumerator: enumerator.clone(), client })
    }
}

impl Drop for DeviceRegistration {
    fn drop(&mut self) {
        let _ = unsafe { self.enumerator.UnregisterEndpointNotificationCallback(&self.client) };
    }
}

#[implement(IAudioEndpointVolumeCallback)]
struct VolumeWatcher {
    id: String,
    sink: Sink,
}

impl IAudioEndpointVolumeCallback_Impl for VolumeWatcher_Impl {
    fn OnNotify(&self, data: *mut AUDIO_VOLUME_NOTIFICATION_DATA) -> windows::core::Result<()> {
        if let Some(d) = unsafe { data.as_ref() } {
            (self.sink)(AudioEvent::Volume { id: self.id.clone(), volume: d.fMasterVolume, muted: d.bMuted.as_bool() });
        }
        Ok(())
    }
}

/// Keeps a volume callback registered on one endpoint until dropped.
pub struct VolumeRegistration {
    endpoint: IAudioEndpointVolume,
    callback: IAudioEndpointVolumeCallback,
}

impl VolumeRegistration {
    pub fn register(endpoint: IAudioEndpointVolume, id: &str, sink: Sink) -> windows::core::Result<Self> {
        let callback: IAudioEndpointVolumeCallback = VolumeWatcher { id: id.to_string(), sink }.into();
        unsafe { endpoint.RegisterControlChangeNotify(&callback)? };
        Ok(VolumeRegistration { endpoint, callback })
    }
}

impl Drop for VolumeRegistration {
    fn drop(&mut self) {
        let _ = unsafe { self.endpoint.UnregisterControlChangeNotify(&self.callback) };
    }
}
