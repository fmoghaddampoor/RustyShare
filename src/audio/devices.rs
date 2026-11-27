use serde::{Deserialize, Serialize};
use windows::core::PWSTR;
use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
use windows::Win32::Foundation::{RPC_E_CHANGED_MODE, S_FALSE, S_OK};
use windows::Win32::Media::Audio::{
    eCapture, eConsole, eRender, EDataFlow, IMMDevice, IMMDeviceEnumerator, MMDeviceEnumerator,
    DEVICE_STATE_ACTIVE,
};
use windows::Win32::System::Com::StructuredStorage::PropVariantClear;
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CLSCTX_ALL, COINIT_MULTITHREADED, STGM_READ,
};

/// Whether an audio endpoint captures desktop playback or a microphone input.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AudioDeviceKind {
    DesktopOutput,
    MicrophoneInput,
}

/// Information about a single active Windows WASAPI audio device.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AudioDeviceInfo {
    pub id: String,
    pub name: String,
    pub is_default: bool,
    pub kind: AudioDeviceKind,
}

/// Initializes COM on the current thread for multithreaded WASAPI/MediaFoundation usage.
pub fn ensure_com_initialized() -> Result<(), String> {
    unsafe {
        let hr = CoInitializeEx(None, COINIT_MULTITHREADED);
        if hr == S_OK || hr == S_FALSE || hr == RPC_E_CHANGED_MODE {
            Ok(())
        } else {
            Err(format!("CoInitializeEx failed: 0x{:08X}", hr.0 as u32))
        }
    }
}

/// Enumerates active desktop playback devices suitable for WASAPI loopback recording.
pub fn list_desktop_output_devices() -> Result<Vec<AudioDeviceInfo>, String> {
    enumerate_devices_for_flow(eRender, AudioDeviceKind::DesktopOutput)
}

/// Enumerates active microphone input devices.
pub fn list_microphone_devices() -> Result<Vec<AudioDeviceInfo>, String> {
    enumerate_devices_for_flow(eCapture, AudioDeviceKind::MicrophoneInput)
}

fn enumerate_devices_for_flow(
    flow: EDataFlow,
    kind: AudioDeviceKind,
) -> Result<Vec<AudioDeviceInfo>, String> {
    ensure_com_initialized()?;
    unsafe {
        let enumerator: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)
                .map_err(|err| format!("CoCreateInstance(MMDeviceEnumerator) failed: {err}"))?;

        let default_id = enumerator
            .GetDefaultAudioEndpoint(flow, eConsole)
            .ok()
            .and_then(|dev| read_device_id(&dev).ok());

        let collection = enumerator
            .EnumAudioEndpoints(flow, DEVICE_STATE_ACTIVE)
            .map_err(|err| format!("EnumAudioEndpoints failed: {err}"))?;
        let count = collection
            .GetCount()
            .map_err(|err| format!("IMMDeviceCollection::GetCount failed: {err}"))?;

        let mut devices = Vec::with_capacity(count as usize);
        for index in 0..count {
            let Ok(device) = collection.Item(index) else {
                continue;
            };
            let Ok(id) = read_device_id(&device) else {
                continue;
            };
            let name = read_device_friendly_name(&device).unwrap_or_else(|_| id.clone());
            let is_default = default_id.as_deref() == Some(id.as_str());
            devices.push(AudioDeviceInfo {
                id,
                name,
                is_default,
                kind,
            });
        }
        Ok(devices)
    }
}

pub(crate) unsafe fn read_device_id(device: &IMMDevice) -> Result<String, String> {
    let raw: PWSTR = device
        .GetId()
        .map_err(|err| format!("IMMDevice::GetId failed: {err}"))?;
    let text = raw
        .to_string()
        .map_err(|err| format!("Invalid UTF-16 device ID: {err}"))?;
    CoTaskMemFree(Some(raw.0 as *const _));
    Ok(text)
}

unsafe fn read_device_friendly_name(device: &IMMDevice) -> Result<String, String> {
    let store = device
        .OpenPropertyStore(STGM_READ)
        .map_err(|err| format!("OpenPropertyStore failed: {err}"))?;
    let mut prop = store
        .GetValue(&PKEY_Device_FriendlyName)
        .map_err(|err| format!("GetValue(FriendlyName) failed: {err}"))?;
    let text = prop.to_string();
    let _ = PropVariantClear(&mut prop);
    if text.trim().is_empty() {
        Err("Empty device friendly name".to_string())
    } else {
        Ok(text)
    }
}