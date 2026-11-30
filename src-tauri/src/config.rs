use serde::{Deserialize, Serialize};
use std::{
    env, fs,
    os::windows::ffi::OsStrExt,
    path::{Path, PathBuf},
};
use windows::{
    Win32::{
        Foundation::RPC_E_CHANGED_MODE,
        System::Com::{
            CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
            CoUninitialize, IPersistFile, STGM_READ,
        },
        UI::Shell::{IShellLinkW, ShellLink},
    },
    core::{Interface, PCWSTR},
};

const VERSION: u32 = 1;

#[derive(Clone, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
pub struct Config {
    pub version: u32,
    pub pins: Vec<PathBuf>,
    pub import_answered: bool,
}

impl Default for Config {
    fn default() -> Self {
        let pins = env::var_os("WINDIR")
            .map(|dir| PathBuf::from(dir).join("explorer.exe"))
            .filter(|path| path.is_file())
            .into_iter()
            .collect();
        Self {
            version: VERSION,
            pins,
            import_answered: false,
        }
    }
}

#[derive(Clone)]
pub struct Pin {
    pub id: String,
    pub path: PathBuf,
}

pub fn pin_extension(path: &Path) -> Option<&str> {
    let ext = path.extension()?.to_str()?;
    (path.is_absolute() && (ext.eq_ignore_ascii_case("exe") || ext.eq_ignore_ascii_case("lnk")))
        .then_some(ext)
}

impl Pin {
    pub fn from_path(path: PathBuf) -> Option<Self> {
        let ext = pin_extension(&path)?;
        let target = if ext.eq_ignore_ascii_case("lnk") {
            shortcut_target(&path)
        } else {
            None
        };
        let id = crate::windows_list::identity(target.as_deref().unwrap_or(&path));
        Some(Self { id, path })
    }
}

impl Config {
    pub fn load(file: &Path) -> Self {
        let Ok(bytes) = fs::read(file) else {
            return Self::default();
        };
        serde_json::from_slice::<Self>(&bytes)
            .ok()
            .filter(|config| config.version == VERSION)
            .map(|mut config| {
                config.pins.retain(|path| pin_extension(path).is_some());
                config.pins.truncate(1024);
                config
            })
            .unwrap_or_default()
    }

    pub fn validate(&self) -> Result<(), String> {
        if self.version != VERSION
            || self.pins.len() > 1024
            || self.pins.iter().any(|path| pin_extension(path).is_none())
        {
            return Err("Invalid pinned apps configuration.".into());
        }
        Ok(())
    }

    pub fn with_pins(pins: &[Pin], import_answered: bool) -> Self {
        Self {
            version: VERSION,
            pins: pins.iter().map(|pin| pin.path.clone()).collect(),
            import_answered,
        }
    }
}

pub fn windows_pins() -> Vec<PathBuf> {
    let Some(appdata) = env::var_os("APPDATA") else {
        return Vec::new();
    };
    let dir = PathBuf::from(appdata)
        .join(r"Microsoft\Internet Explorer\Quick Launch\User Pinned\TaskBar");
    let Ok(files) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut paths: Vec<_> = files
        .flatten()
        .map(|file| file.path())
        .filter(|path| {
            path.is_file()
                && path
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("lnk"))
        })
        .collect();
    paths.sort_unstable();
    paths
}

pub fn wide(path: &std::ffi::OsStr) -> Vec<u16> {
    path.encode_wide().chain(Some(0)).collect()
}

pub struct ComApartment(bool);

impl ComApartment {
    pub fn enter() -> windows::core::Result<Self> {
        let result = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        if result == RPC_E_CHANGED_MODE {
            return Ok(Self(false));
        }
        result.ok()?;
        Ok(Self(true))
    }
}

impl Drop for ComApartment {
    fn drop(&mut self) {
        if self.0 {
            unsafe { CoUninitialize() };
        }
    }
}

fn shortcut_target(path: &Path) -> Option<PathBuf> {
    let _apartment = ComApartment::enter().ok()?;
    let short_path = wide(path.as_os_str());
    let mut target = vec![0u16; 32_768];
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        let persist: IPersistFile = link.cast().ok()?;
        persist.Load(PCWSTR(short_path.as_ptr()), STGM_READ).ok()?;
        link.GetPath(&mut target, std::ptr::null_mut(), 0).ok()?;
    }

    let len = target.iter().position(|&ch| ch == 0)?;
    let target = PathBuf::from(String::from_utf16_lossy(&target[..len]));
    target.is_absolute().then_some(target)
}
