use crate::config::ComApartment;
use serde_json::{Value, json};
use std::{
    ffi::{OsStr, OsString},
    fs,
    net::{TcpStream, ToSocketAddrs},
    os::windows::{ffi::OsStringExt, process::CommandExt},
    path::{Path, PathBuf},
    process::Command,
    sync::{Mutex, OnceLock},
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Devices::Display::{
            DestroyPhysicalMonitors, GetMonitorBrightness, GetNumberOfPhysicalMonitorsFromHMONITOR,
            GetPhysicalMonitorsFromHMONITOR, PHYSICAL_MONITOR, SetMonitorBrightness,
        },
        Foundation::{HWND, POINT},
        Globalization::LCIDToLocaleName,
        Graphics::Gdi::{MONITOR_DEFAULTTOPRIMARY, MonitorFromPoint},
        System::{
            Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, CoTaskMemFree},
            Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS},
            Threading::CREATE_NO_WINDOW,
        },
        UI::{
            Input::KeyboardAndMouse::GetKeyboardLayout,
            Shell::{
                FOLDERID_CommonPrograms, FOLDERID_Downloads, FOLDERID_Programs, FOLDERID_Recent,
                IShellDispatch4, KNOWN_FOLDER_FLAG, SHEmptyRecycleBinW, SHGetKnownFolderPath,
                SHQUERYRBINFO, SHQueryRecycleBinW, Shell, ShellExecuteW,
            },
            WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId, SW_SHOWNORMAL},
        },
    },
    core::{PCWSTR, w},
};

pub const UNAVAILABLE: &str = "Windows did not provide this reading.";
pub const DENIED: &str = "Windows could not perform this action.";

fn disks() -> Value {
    let disks = sysinfo::Disks::new_with_refreshed_list();
    let items: Vec<_> = disks
        .list()
        .iter()
        .map(|disk| {
            json!({
                "label": disk.name().to_string_lossy(),
                "path": disk.mount_point(),
                "total": disk.total_space(),
                "available": disk.available_space(),
                "removable": disk.is_removable(),
            })
        })
        .collect();
    json!({ "items": items })
}

struct Samples {
    system: sysinfo::System,
    networks: sysinfo::Networks,
    network_sampled: Option<Instant>,
    history: Vec<f64>,
}

static SAMPLES: OnceLock<Mutex<Samples>> = OnceLock::new();
fn samples() -> &'static Mutex<Samples> {
    SAMPLES.get_or_init(|| {
        Mutex::new(Samples {
            system: sysinfo::System::new(),
            networks: sysinfo::Networks::new(),
            network_sampled: None,
            history: Vec::new(),
        })
    })
}

fn processes() -> Result<Value, &'static str> {
    let mut samples = samples().lock().map_err(|_| UNAVAILABLE)?;
    samples.system.refresh_processes_specifics(
        sysinfo::ProcessesToUpdate::All,
        true,
        sysinfo::ProcessRefreshKind::nothing()
            .with_cpu()
            .with_memory(),
    );
    let cores = std::thread::available_parallelism().map_or(1, |value| value.get()) as f32;
    let mut entries: Vec<_> = samples
        .system
        .processes()
        .values()
        .map(|process| {
            (
                process.name().to_string_lossy().to_string(),
                process.cpu_usage() / cores,
                process.memory(),
            )
        })
        .collect();
    entries.sort_unstable_by(|a, b| b.1.total_cmp(&a.1));
    let cpu: Vec<_> = entries
        .iter()
        .take(8)
        .map(|(name, usage, _)| json!({"name":name,"value":usage}))
        .collect();
    entries.sort_unstable_by(|a, b| b.2.cmp(&a.2));
    let ram: Vec<_> = entries
        .iter()
        .take(8)
        .map(|(name, _, bytes)| json!({"name":name,"value":bytes}))
        .collect();
    Ok(json!({"cpu":cpu, "ram":ram}))
}

fn network() -> Result<Value, &'static str> {
    let mut samples = samples().lock().map_err(|_| UNAVAILABLE)?;
    let now = Instant::now();
    let elapsed = samples
        .network_sampled
        .replace(now)
        .map(|then| now.duration_since(then).as_secs_f64());
    samples.networks.refresh(true);
    let elapsed = elapsed.unwrap_or_default();
    let (mut rx, mut tx) = (0.0, 0.0);
    if elapsed > 0.0 && elapsed < 30.0 {
        for (_, interface) in &samples.networks {
            rx += interface.received() as f64 / elapsed;
            tx += interface.transmitted() as f64 / elapsed;
        }
    }
    samples.history.push(rx);
    if samples.history.len() > 30 {
        samples.history.remove(0);
    }
    Ok(json!({"down":rx, "up":tx,"history":samples.history}))
}

fn battery() -> Result<Value, &'static str> {
    let mut status = SYSTEM_POWER_STATUS::default();
    unsafe { GetSystemPowerStatus(&mut status) }.map_err(|_| UNAVAILABLE)?;
    let battery = status.BatteryFlag != 128 && status.BatteryLifePercent <= 100;
    Ok(json!({
        "percent": battery.then_some(status.BatteryLifePercent), "plugged": status.ACLineStatus == 1,
        "seconds": (status.BatteryLifeTime != u32::MAX).then_some(status.BatteryLifeTime)
    }))
}

fn language() -> Result<Value, &'static str> {
    let foreground = unsafe { GetForegroundWindow() };
    let thread = unsafe { GetWindowThreadProcessId(foreground, None) };
    let layout = unsafe { GetKeyboardLayout(thread) };
    let mut name = [0; 85];
    let length =
        unsafe { LCIDToLocaleName((layout.0 as usize & 0xffff) as u32, Some(&mut name), 0) };
    if length <= 1 {
        return Err(UNAVAILABLE);
    }
    let name = String::from_utf16_lossy(&name[..length as usize - 1]);
    Ok(json!({ "locale": name }))
}

fn ping(address: &str) -> Result<Value, &'static str> {
    let addresses = address
        .to_socket_addrs()
        .map_err(|_| "The ping host could not be resolved.")?;
    let started = Instant::now();
    for address in addresses.take(3) {
        if TcpStream::connect_timeout(&address, Duration::from_millis(850)).is_ok() {
            return Ok(json!({ "ms": started.elapsed().as_secs_f64() * 1000.0 }));
        }
    }
    Err("The configured host did not respond.")
}

fn known_folder(id: &windows::core::GUID) -> Result<PathBuf, &'static str> {
    let name =
        unsafe { SHGetKnownFolderPath(id, KNOWN_FOLDER_FLAG(0), None) }.map_err(|_| UNAVAILABLE)?;
    let path: PathBuf = unsafe { OsString::from_wide(name.as_wide()) }.into();
    unsafe { CoTaskMemFree(Some(name.0.cast())) };
    Ok(path)
}

fn files(id: &windows::core::GUID, recent: bool) -> Result<Value, &'static str> {
    let folder = known_folder(id)?;
    let mut entries: Vec<_> = fs::read_dir(&folder)
        .map_err(|_| UNAVAILABLE)?
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            if path
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("ini"))
            {
                return None;
            }
            let info = entry.metadata().ok()?;
            if (recent
                && path
                    .extension()
                    .is_none_or(|ext| !ext.eq_ignore_ascii_case("lnk")))
                || !info.is_file()
            {
                return None;
            }
            Some((info.modified().ok()?, path))
        })
        .collect();
    entries.sort_unstable_by(|a, b| b.0.cmp(&a.0));
    let items: Vec<_> = entries.into_iter().take(20).map(|(_, path)| json!({
        "name": if recent { path.file_stem() } else { path.file_name() }.unwrap_or_default().to_string_lossy(),
        "path":path,
    })).collect();
    Ok(json!({"items":items,"folder":folder}))
}

fn launcher() -> Value {
    let mut items = Vec::new();
    for root in [FOLDERID_Programs, FOLDERID_CommonPrograms]
        .iter()
        .filter_map(|id| known_folder(id).ok())
    {
        let mut folders = vec![root];
        while let Some(path) = folders.pop() {
            let Ok(entries) = fs::read_dir(path) else {
                continue;
            };
            for entry in entries.flatten() {
                let Ok(kind) = entry.file_type() else {
                    continue;
                };
                let path = entry.path();
                if kind.is_dir() && !kind.is_symlink() {
                    if folders.len() < 80 {
                        folders.push(path);
                    }
                } else if crate::config::pin_extension(&path).is_some() {
                    items.push(json!({"name":path.file_stem().unwrap_or_default().to_string_lossy(),"path":path}));
                }
                if items.len() >= 400 {
                    break;
                }
            }
            if items.len() >= 400 {
                break;
            }
        }
    }
    items.sort_by(|a, b| {
        a["name"]
            .as_str()
            .unwrap_or_default()
            .to_lowercase()
            .cmp(&b["name"].as_str().unwrap_or_default().to_lowercase())
    });
    json!({"items":items})
}

fn recycle() -> Result<Value, &'static str> {
    let mut info = SHQUERYRBINFO {
        cbSize: size_of::<SHQUERYRBINFO>() as u32,
        ..Default::default()
    };
    unsafe { SHQueryRecycleBinW(PCWSTR::null(), &mut info) }.map_err(|_| UNAVAILABLE)?;
    let (count, bytes) = (info.i64NumItems, info.i64Size);
    Ok(json!({"count": count, "bytes": bytes}))
}

fn primary_brightness(level: Option<u32>) -> Option<u32> {
    let monitor = unsafe { MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY) };
    let mut count = 0;
    unsafe { GetNumberOfPhysicalMonitorsFromHMONITOR(monitor, &mut count) }.ok()?;
    let mut monitors = vec![PHYSICAL_MONITOR::default(); count as usize];
    unsafe { GetPhysicalMonitorsFromHMONITOR(monitor, &mut monitors) }.ok()?;
    let result = monitors.iter().find_map(|monitor| {
        let (mut min, mut now, mut max) = (0, 0, 0);
        let handle = monitor.hPhysicalMonitor;
        if unsafe { GetMonitorBrightness(handle, &mut min, &mut now, &mut max) } == 0 || max <= min
        {
            return None;
        }
        if let Some(level) = level {
            let new = min + (max - min) * level.min(100) / 100;
            if unsafe { SetMonitorBrightness(handle, new) } == 0 {
                return None;
            }
            Some(level)
        } else {
            Some((now.saturating_sub(min)) * 100 / (max - min))
        }
    });
    let _ = unsafe { DestroyPhysicalMonitors(&monitors) };
    result
}

fn brightness(level: Option<u32>) -> Result<Value, &'static str> {
    if let Some(value) = primary_brightness(level) {
        return Ok(json!({"level":value}));
    }
    let script = match level {
        Some(level) => format!(
            "$m=Get-CimInstance -Namespace root/wmi -ClassName WmiMonitorBrightnessMethods -ErrorAction Stop | Select-Object -First 1; if (!$m) {{ exit 1 }}; $r=Invoke-CimMethod -InputObject $m -MethodName WmiSetBrightness -Arguments @{{Timeout=[uint32]1;Brightness=[byte]{level}}}; if ($r.ReturnValue -ne 0) {{ exit 1 }}; {level}"),
        None => "(Get-CimInstance -Namespace root/wmi -ClassName WmiMonitorBrightness -ErrorAction Stop | Select-Object -First 1).CurrentBrightness".to_string(),
    };
    let output = Command::new("powershell.exe")
        .args([
            "-NoLogo",
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            &script,
        ])
        .creation_flags(CREATE_NO_WINDOW.0)
        .output()
        .map_err(|_| UNAVAILABLE)?;
    if !output.status.success() {
        return Err("Brightness control is unavailable on this display.");
    }
    let value = String::from_utf8_lossy(&output.stdout)
        .trim()
        .parse::<u32>()
        .map_err(|_| "Brightness control is unavailable on this display.")?;
    Ok(json!({"level":value}))
}

pub fn read(kind: &str, argument: &str) -> Result<Value, &'static str> {
    match kind {
        "disks" => Ok(disks()),
        "processes" => processes(),
        "network" => network(),
        "battery" => battery(),
        "language" => language(),
        "ping" => ping(argument),
        "downloads" => files(&FOLDERID_Downloads, false),
        "recent" => files(&FOLDERID_Recent, true),
        "recycle" => recycle(),
        "launcher" => Ok(launcher()),
        "brightness" => brightness(None),
        "theme" => crate::providers::controls::theme(None),
        "audio" => crate::providers::controls::audio(None),
        "radios" => crate::providers::controls::radios(None),
        "gpu" => crate::providers::gpu::sample(),
        "temperature" => crate::providers::gpu::temperatures(),
        _ => Err(UNAVAILABLE),
    }
}

pub fn shell_open(value: &OsStr) -> Result<(), &'static str> {
    let _com = ComApartment::enter().map_err(|_| DENIED)?;
    let target = crate::config::wide(value);
    let result = unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            PCWSTR(target.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    }
    .0 as isize;
    if result <= 32 { Err(DENIED) } else { Ok(()) }
}

pub fn action(
    action: &str,
    argument: &str,
    level: Option<u32>,
    owner: isize,
) -> Result<Value, &'static str> {
    let open = |value: &str| -> Result<Value, &'static str> {
        shell_open(OsStr::new(value))?;
        Ok(Value::Null)
    };
    match action {
        "open-path" => {
            let path = Path::new(argument);
            if !path.is_absolute() || !path.exists() {
                return Err("That shortcut is unavailable.");
            }
            open(argument)
        }
        "volume" | "microphone" => {
            crate::providers::controls::audio(Some((action, level.ok_or(DENIED)?)))
        }
        "audio-settings" => open("ms-settings:sound"),
        "wifi" | "bluetooth" => crate::providers::controls::radios(Some(action)),
        "airplane" => open("ms-settings:network-airplanemode"),
        "hotspot" => open("ms-settings:network-mobilehotspot"),
        "input-settings" => open("ms-settings:typing"),
        "network-settings" => open("ms-settings:network-status"),
        "empty-bin" => {
            unsafe { SHEmptyRecycleBinW(Some(HWND(owner as _)), PCWSTR::null(), 0) }
                .map_err(|_| DENIED)?;
            recycle()
        }
        "eject-picker" => {
            Command::new("rundll32.exe")
                .args(["shell32.dll,Control_RunDLL", "hotplug.dll"])
                .creation_flags(CREATE_NO_WINDOW.0)
                .spawn()
                .map_err(|_| DENIED)?;
            Ok(Value::Null)
        }
        "brightness" => brightness(Some(level.ok_or(DENIED)?.min(100))),
        "theme" => crate::providers::controls::theme(Some(level.ok_or(DENIED)? != 0)),
        "desktop" => {
            let _com = ComApartment::enter().map_err(|_| DENIED)?;
            let shell: IShellDispatch4 =
                unsafe { CoCreateInstance(&Shell, None, CLSCTX_INPROC_SERVER) }
                    .map_err(|_| DENIED)?;
            unsafe { shell.ToggleDesktop() }.map_err(|_| DENIED)?;
            Ok(Value::Null)
        }
        "shutdown" | "restart" => {
            let verb = if action == "restart" { "/r" } else { "/s" };
            Command::new("shutdown.exe")
                .args([verb, "/t", "0"])
                .creation_flags(CREATE_NO_WINDOW.0)
                .spawn()
                .map_err(|_| DENIED)?;
            Ok(Value::Null)
        }
        _ => Err("Unknown widget action."),
    }
}
