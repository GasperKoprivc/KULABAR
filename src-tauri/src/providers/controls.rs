use crate::{
    config::ComApartment,
    providers::system::{DENIED, UNAVAILABLE},
};
use serde_json::{Value, json};
use windows::{
    Devices::Radios::{Radio, RadioAccessStatus, RadioKind, RadioState},
    Win32::{
        Devices::FunctionDiscovery::PKEY_Device_FriendlyName,
        Foundation::{LPARAM, WPARAM},
        Media::Audio::{
            DEVICE_STATE_ACTIVE, Endpoints::IAudioEndpointVolume, IMMDevice, IMMDeviceEnumerator,
            MMDeviceEnumerator, eCapture, eConsole, eRender,
        },
        System::{
            Com::{
                CLSCTX_INPROC_SERVER, CoCreateInstance, CoTaskMemFree, STGM_READ,
                StructuredStorage::{PropVariantClear, PropVariantToStringAlloc},
            },
            WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize},
        },
        UI::WindowsAndMessaging::{
            HWND_BROADCAST, SMTO_ABORTIFHUNG, SendMessageTimeoutW, WM_SETTINGCHANGE,
        },
    },
    core::w,
};

pub fn theme(light: Option<bool>) -> Result<Value, &'static str> {
    let user = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER);
    let path = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";
    if let Some(light) = light {
        let (key, _) = user.create_subkey(path).map_err(|_| DENIED)?;
        let mode = u32::from(light);
        key.set_value("AppsUseLightTheme", &mode)
            .map_err(|_| DENIED)?;
        key.set_value("SystemUsesLightTheme", &mode)
            .map_err(|_| DENIED)?;
        unsafe {
            SendMessageTimeoutW(
                HWND_BROADCAST,
                WM_SETTINGCHANGE,
                WPARAM(0),
                LPARAM(w!("ImmersiveColorSet").as_ptr() as isize),
                SMTO_ABORTIFHUNG,
                150,
                None,
            )
        };
        return Ok(json!({"light":light}));
    }
    let light = user
        .open_subkey(path)
        .ok()
        .and_then(|key| key.get_value::<u32, _>("AppsUseLightTheme").ok())
        .unwrap_or(1)
        != 0;
    Ok(json!({"light":light}))
}

fn device_name(device: &IMMDevice) -> Option<String> {
    unsafe {
        let store = device.OpenPropertyStore(STGM_READ).ok()?;
        let mut value = store.GetValue(&PKEY_Device_FriendlyName).ok()?;
        let name = PropVariantToStringAlloc(&value);
        let _ = PropVariantClear(&mut value);
        let name = name.ok()?;
        let result = name.to_string().ok();
        CoTaskMemFree(Some(name.0.cast()));
        result
    }
}

pub fn audio(change: Option<(&str, u32)>) -> Result<Value, &'static str> {
    let _com = ComApartment::enter().map_err(|_| UNAVAILABLE)?;
    unsafe {
        let enumerator: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_INPROC_SERVER)
                .map_err(|_| UNAVAILABLE)?;
        let speaker = enumerator.GetDefaultAudioEndpoint(eRender, eConsole).ok();
        let microphone = enumerator.GetDefaultAudioEndpoint(eCapture, eConsole).ok();
        let render: Option<IAudioEndpointVolume> = speaker
            .as_ref()
            .and_then(|device| device.Activate(CLSCTX_INPROC_SERVER, None).ok());
        let capture: Option<IAudioEndpointVolume> = microphone
            .as_ref()
            .and_then(|device| device.Activate(CLSCTX_INPROC_SERVER, None).ok());
        if let Some((action, level)) = change {
            match action {
                "volume" => render
                    .as_ref()
                    .ok_or("No audio output is available.")?
                    .SetMasterVolumeLevelScalar(level.min(100) as f32 / 100.0, std::ptr::null())
                    .map_err(|_| DENIED)?,
                "microphone" => capture
                    .as_ref()
                    .ok_or("No microphone is available.")?
                    .SetMute(level != 0, std::ptr::null())
                    .map_err(|_| DENIED)?,
                _ => return Err(DENIED),
            }
        }
        let mut devices = Vec::new();
        if let Ok(collection) = enumerator.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE) {
            for i in 0..collection.GetCount().unwrap_or_default() {
                if let Ok(device) = collection.Item(i) {
                    if let Some(name) = device_name(&device) {
                        devices.push(name);
                    }
                }
            }
        }
        let volume = render
            .as_ref()
            .and_then(|endpoint| endpoint.GetMasterVolumeLevelScalar().ok())
            .map(|level| (level * 100.0).round());
        let muted = render
            .as_ref()
            .and_then(|endpoint| endpoint.GetMute().ok())
            .map(|value| value.as_bool());
        let mic_muted = capture
            .as_ref()
            .and_then(|endpoint| endpoint.GetMute().ok())
            .map(|value| value.as_bool());
        Ok(json!({"volume":volume, "muted":muted, "micMuted":mic_muted,
            "output":speaker.as_ref().and_then(device_name), "devices":devices}))
    }
}

struct WinRt;
impl WinRt {
    pub fn new() -> windows::core::Result<Self> {
        unsafe { RoInitialize(RO_INIT_MULTITHREADED) }?;
        Ok(Self)
    }
}
impl Drop for WinRt {
    fn drop(&mut self) {
        unsafe { RoUninitialize() };
    }
}

pub fn radios(change: Option<&str>) -> Result<Value, &'static str> {
    let _winrt = winrt_apartment()?;
    let radios = Radio::GetRadiosAsync()
        .and_then(|reply| reply.join())
        .map_err(|_| UNAVAILABLE)?;
    let mut wifi = None;
    let mut bluetooth = None;
    let mut changed = false;
    for device in radios {
        let (label, state) = match device.Kind() {
            Ok(RadioKind::WiFi) => ("wifi", &mut wifi),
            Ok(RadioKind::Bluetooth) => ("bluetooth", &mut bluetooth),
            _ => continue,
        };
        let before = device.State().map_err(|_| UNAVAILABLE)?;
        if change == Some(label) && !changed {
            let access = Radio::RequestAccessAsync()
                .and_then(|reply| reply.join())
                .map_err(|_| DENIED)?;
            if access != RadioAccessStatus::Allowed {
                return Err("Windows denied access to this radio.");
            }
            let requested = if before == RadioState::On {
                RadioState::Off
            } else {
                RadioState::On
            };
            let result = device
                .SetStateAsync(requested)
                .and_then(|reply| reply.join())
                .map_err(|_| DENIED)?;
            if result != RadioAccessStatus::Allowed {
                return Err("Windows could not change this radio.");
            }
            changed = true;
        }
        let observed = device.State().ok().map(|value| value == RadioState::On);
        *state = (*state).or(observed);
    }
    if change.is_some() && !changed {
        return Err("This radio is unavailable.");
    }
    Ok(json!({"wifi":wifi,"bluetooth":bluetooth}))
}

pub fn winrt_apartment() -> Result<impl Drop, &'static str> {
    WinRt::new().map_err(|_| UNAVAILABLE)
}
