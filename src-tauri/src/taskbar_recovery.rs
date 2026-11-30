use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File, OpenOptions},
    hash::{DefaultHasher, Hash, Hasher},
    io::{self, Read, Write},
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    thread,
    time::Duration,
};
use windows::{
    Win32::{
        Foundation::{HANDLE, HWND, LPARAM, WAIT_OBJECT_0, WPARAM},
        System::Threading::{
            CREATE_NO_WINDOW, INFINITE, OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject,
        },
        UI::{
            Shell::{
                ABM_GETSTATE, ABM_REMOVE, ABM_SETSTATE, ABS_AUTOHIDE, APPBARDATA, SHAppBarMessage,
            },
            WindowsAndMessaging::{
                FindWindowW, GetWindowThreadProcessId, SendNotifyMessageW, WM_CLOSE,
            },
        },
    },
    core::{Owned, PCWSTR, w},
};

#[derive(Deserialize, Serialize)]
struct SavedTaskbar {
    flags: u32,
    owner_pid: u32,
    bar_handle: isize,
}

fn directory() -> io::Result<PathBuf> {
    std::env::var_os("LOCALAPPDATA")
        .map(|path| PathBuf::from(path).join("com.gasperkoprivc.kulabar"))
        .ok_or_else(|| io::Error::other("LOCALAPPDATA is unavailable"))
}

fn lock(dir: &Path) -> io::Result<File> {
    fs::create_dir_all(dir)?;
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(dir.join("taskbar.lock"))?;
    file.lock()?;
    Ok(file)
}

fn saved(dir: &Path) -> io::Result<Option<SavedTaskbar>> {
    match fs::read(dir.join("taskbar-recovery.json")) {
        Ok(bytes) => Ok(Some(serde_json::from_slice(&bytes)?)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

pub fn shell_message(message: u32, data: &mut APPBARDATA) -> usize {
    unsafe { SHAppBarMessage(message, data) }
}

pub fn appbar_data(hwnd: HWND) -> APPBARDATA {
    APPBARDATA {
        cbSize: size_of::<APPBARDATA>() as u32,
        hWnd: hwnd,
        ..Default::default()
    }
}

fn shell_taskbar() -> io::Result<APPBARDATA> {
    let hwnd = unsafe { FindWindowW(w!("Shell_TrayWnd"), PCWSTR::null()) }
        .map_err(|_| io::Error::other("Explorer taskbar is not ready"))?;
    Ok(appbar_data(hwnd))
}

fn set_flags(taskbar: &mut APPBARDATA, flags: u32) -> io::Result<()> {
    if shell_message(ABM_GETSTATE, taskbar) as u32 == flags {
        return Ok(());
    }
    taskbar.lParam = LPARAM(flags as isize);
    if shell_message(ABM_SETSTATE, taskbar) == 0 {
        return Err(io::Error::other("Explorer rejected the taskbar state"));
    }
    Ok(())
}

pub fn enable_autohide(hwnd: HWND) -> io::Result<()> {
    let dir = directory()?;
    let mut taskbar = shell_taskbar()?;
    let flags = shell_message(ABM_GETSTATE, &mut taskbar) as u32;
    if saved(&dir)?.is_none() {
        let journal = SavedTaskbar {
            flags,
            owner_pid: std::process::id(),
            bar_handle: hwnd.0 as isize,
        };
        let temp = dir.join("taskbar-recovery.tmp");
        let mut file = File::create(&temp)?;
        serde_json::to_writer(&mut file, &journal)?;
        file.sync_all()?;
        fs::rename(temp, dir.join("taskbar-recovery.json"))?;
    }
    set_flags(&mut taskbar, flags | ABS_AUTOHIDE)
}

fn restore(dir: &Path) -> io::Result<()> {
    let Some(state) = saved(dir)? else {
        return Ok(());
    };
    let mut taskbar = shell_taskbar()?;
    let hwnd = HWND(state.bar_handle as _);
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
    // A stale HWND can be reused by an unrelated process.
    if pid == 0 || pid == state.owner_pid {
        shell_message(ABM_REMOVE, &mut appbar_data(hwnd));
    }
    set_flags(&mut taskbar, state.flags)?;
    fs::remove_file(dir.join("taskbar-recovery.json"))
}

fn restore_when_explorer_returns(dir: &Path) -> io::Result<()> {
    for _ in 0..30 {
        match restore(dir) {
            Ok(()) => return Ok(()),
            Err(_) => thread::sleep(Duration::from_secs(1)),
        }
    }
    restore(dir)
}

fn parent_handle(pid: u32) -> windows::core::Result<Owned<HANDLE>> {
    unsafe { OpenProcess(PROCESS_SYNCHRONIZE, false, pid).map(|handle| Owned::new(handle)) }
}

fn watchdog_executable() -> io::Result<PathBuf> {
    let source = std::env::current_exe()?;
    let metadata = fs::metadata(&source)?;
    let mut version = DefaultHasher::new();
    source.hash(&mut version);
    metadata.modified()?.hash(&mut version);
    metadata.len().hash(&mut version);

    let dir = directory()?.join("watchdog");
    fs::create_dir_all(&dir)?;
    let helper = dir.join(format!("taskbar-watchdog-{:016x}.exe", version.finish()));
    if !helper.is_file() {
        let temp = dir.join(format!("watchdog-{}.tmp", std::process::id()));
        fs::copy(source, &temp)?;
        fs::rename(temp, &helper)?;
    }

    // A helper from the previous build can finish recovery before its image is removable.
    for file in fs::read_dir(&dir)?.flatten() {
        let path = file.path();
        let name = file.file_name();
        let name = name.to_string_lossy();
        if path != helper && name.starts_with("taskbar-watchdog-") && name.ends_with(".exe") {
            let _ = fs::remove_file(path);
        }
    }
    Ok(helper)
}

pub fn spawn_watchdog(pid: u32) -> io::Result<()> {
    Command::new(watchdog_executable()?)
        .arg("--taskbar-watchdog")
        .arg(pid.to_string())
        .creation_flags(CREATE_NO_WINDOW.0)
        .spawn()?;
    Ok(())
}

pub fn start_watchdog() -> io::Result<()> {
    // The launcher exits before we alter the taskbar, so killing the dock's
    // process tree cannot include the watchdog through a live parent.
    let mut launcher = Command::new(std::env::current_exe()?)
        .arg("--spawn-taskbar-watchdog")
        .arg(std::process::id().to_string())
        .creation_flags(CREATE_NO_WINDOW.0)
        .stdout(Stdio::piped())
        .spawn()?;
    let mut ready = [0];
    launcher
        .stdout
        .take()
        .expect("watchdog pipe")
        .read_exact(&mut ready)?;
    if !launcher.wait()?.success() || ready != [1] {
        return Err(io::Error::other("taskbar watchdog did not start"));
    }
    Ok(())
}

pub fn watch(pid: u32) -> Result<(), Box<dyn std::error::Error>> {
    // Keep the process object open so PID reuse cannot redirect the wait.
    let parent = parent_handle(pid)?;
    let dir = directory()?;
    let _lock = lock(&dir)?;
    restore_when_explorer_returns(&dir)?;
    io::stdout().write_all(&[1])?;
    io::stdout().flush()?;
    if unsafe { WaitForSingleObject(*parent, INFINITE) } == WAIT_OBJECT_0 {
        restore_when_explorer_returns(&dir)?;
    }
    Ok(())
}

pub fn restore_now() -> Result<(), Box<dyn std::error::Error>> {
    let dir = directory()?;
    if let Some(state) = saved(&dir)? {
        let hwnd = HWND(state.bar_handle as _);
        let mut pid = 0;
        unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
        if pid != 0 && pid == state.owner_pid {
            unsafe { SendNotifyMessageW(hwnd, WM_CLOSE, WPARAM(0), LPARAM(0)) }?;
        }
        let _lock = lock(&dir)?;
        restore_when_explorer_returns(&dir)?;
    }
    Ok(())
}
