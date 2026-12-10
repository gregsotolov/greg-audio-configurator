//! The undocumented `IPolicyConfig` interface Windows uses internally to change the
//! default audio endpoint. It has been stable since Windows 7 and is used by tools such
//! as SoundSwitch, EarTrumpet and NirCmd. Everything that depends on it lives here.
#![allow(non_snake_case, clippy::upper_case_acronyms)]

use std::ffi::c_void;
use windows::Win32::Media::Audio::ERole;
use windows::core::{GUID, HRESULT, IUnknown, PCWSTR, interface};

/// CLSID of `CPolicyConfigClient`.
pub const CLSID_POLICY_CONFIG_CLIENT: GUID = GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);

/// Only `SetDefaultEndpoint` is called. The other methods are declared so the vtable
/// slots line up; their parameter types are irrelevant because they are never invoked.
#[interface("f8679f50-850a-41cf-9c72-430f290290c8")]
pub unsafe trait IPolicyConfig: IUnknown {
    pub fn GetMixFormat(&self, id: PCWSTR, format: *mut *mut c_void) -> HRESULT;
    pub fn GetDeviceFormat(&self, id: PCWSTR, default: i32, format: *mut *mut c_void) -> HRESULT;
    pub fn ResetDeviceFormat(&self, id: PCWSTR) -> HRESULT;
    pub fn SetDeviceFormat(&self, id: PCWSTR, endpoint: *mut c_void, mix: *mut c_void) -> HRESULT;
    pub fn GetProcessingPeriod(&self, id: PCWSTR, default: i32, def: *mut i64, min: *mut i64) -> HRESULT;
    pub fn SetProcessingPeriod(&self, id: PCWSTR, period: *mut i64) -> HRESULT;
    pub fn GetShareMode(&self, id: PCWSTR, mode: *mut c_void) -> HRESULT;
    pub fn SetShareMode(&self, id: PCWSTR, mode: *mut c_void) -> HRESULT;
    pub fn GetPropertyValue(&self, id: PCWSTR, fx: i32, key: *const c_void, value: *mut c_void) -> HRESULT;
    pub fn SetPropertyValue(&self, id: PCWSTR, fx: i32, key: *const c_void, value: *mut c_void) -> HRESULT;
    pub fn SetDefaultEndpoint(&self, id: PCWSTR, role: ERole) -> HRESULT;
    pub fn SetEndpointVisibility(&self, id: PCWSTR, visible: i32) -> HRESULT;
}
