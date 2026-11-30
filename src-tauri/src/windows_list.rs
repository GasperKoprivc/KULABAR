use serde::Serialize;
use std::{
    cell::{Cell, RefCell},
    collections::{HashMap, HashSet},
    io,
    path::{Path, PathBuf},
    thread,
};
use windows::{
    Win32::{
        Foundation::{HANDLE, HWND, LPARAM},
        Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute},
        System::Threading::{
            OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
            QueryFullProcessImageNameW,
        },
        UI::{
            Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent},
            WindowsAndMessaging::*,
        },
    },
    core::{BOOL, Owned, PWSTR},
};

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct AppWindow {
    #[serde(skip)]
    pub hwnd: isize,
    #[serde(skip)]
    pid: u32,
    pub title: String,
}

impl AppWindow {
    pub fn handle(&self) -> Option<HWND> {
        let hwnd = HWND(self.hwnd as _);
        let mut pid = 0;
        unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
        (pid == self.pid).then_some(hwnd)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunningApp {
    pub id: String,
    pub path: PathBuf,
    pub windows: Vec<AppWindow>,
    pub focused: bool,
}

pub fn identity(path: &Path) -> String {
    let path = path.to_string_lossy();
    path.strip_prefix(r"\\?\")
        .unwrap_or(&path)
        .replace('/', "\\")
        .to_lowercase()
}

struct Enumeration {
    windows: Vec<(PathBuf, AppWindow)>,
    executables: HashMap<u32, Option<PathBuf>>,
}

fn executable(pid: u32) -> Option<PathBuf> {
    let process: Owned<HANDLE> =
        unsafe { Owned::new(OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?) };
    let mut path = vec![0u16; 32_768];
    let mut len = path.len() as u32;
    unsafe {
        QueryFullProcessImageNameW(
            *process,
            PROCESS_NAME_WIN32,
            PWSTR(path.as_mut_ptr()),
            &mut len,
        )
    }
    .ok()?;
    Some(PathBuf::from(String::from_utf16_lossy(
        &path[..len as usize],
    )))
}

fn candidate(hwnd: HWND) -> bool {
    if !unsafe { IsWindowVisible(hwnd) }.as_bool() {
        return false;
    }
    let style = unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) } as u32;
    if style & (WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0) != 0 {
        return false;
    }
    if style & WS_EX_APPWINDOW.0 == 0 && unsafe { GetWindow(hwnd, GW_OWNER) }.is_ok() {
        return false;
    }
    (unsafe { GetWindowTextLengthW(hwnd) }) > 0
}

unsafe extern "system" fn collect(hwnd: HWND, data: LPARAM) -> BOOL {
    if !candidate(hwnd) {
        return BOOL(1);
    }

    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
    if pid == 0 || pid == std::process::id() {
        return BOOL(1);
    }

    let mut cloaked = 0u32;
    let _ = unsafe {
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED,
            (&mut cloaked as *mut u32).cast(),
            size_of::<u32>() as u32,
        )
    };
    if cloaked != 0 {
        return BOOL(1);
    }

    let mut title = [0u16; 1024];
    let count = unsafe { GetWindowTextW(hwnd, &mut title) };
    if count > 0 {
        // EnumWindows delivers the callback synchronously on this thread.
        let data = unsafe { &mut *(data.0 as *mut Enumeration) };
        if let Some(path) = data
            .executables
            .entry(pid)
            .or_insert_with(|| executable(pid))
        {
            data.windows.push((
                path.clone(),
                AppWindow {
                    hwnd: hwnd.0 as isize,
                    pid,
                    title: String::from_utf16_lossy(&title[..count as usize]),
                },
            ));
        }
    }
    BOOL(1)
}

thread_local! {
    static LAST_FOREGROUND: Cell<isize> = const { Cell::new(0) };
    static DOCK: Cell<isize> = const { Cell::new(0) };
    static TIMER: Cell<usize> = const { Cell::new(0) };
    static TRACKED: RefCell<HashSet<isize>> = RefCell::new(HashSet::new());
}

fn foreground() -> isize {
    let hwnd = unsafe { GetForegroundWindow() };
    let root = unsafe { GetAncestor(hwnd, GA_ROOTOWNER) };
    if hwnd.0 as isize == DOCK.get() || root.0 as isize == DOCK.get() {
        return LAST_FOREGROUND.get();
    }
    let hwnd = if root.is_invalid() { hwnd } else { root };
    LAST_FOREGROUND.set(hwnd.0 as isize);
    hwnd.0 as isize
}

fn snapshot() -> Vec<RunningApp> {
    let mut found = Enumeration {
        windows: Vec::new(),
        executables: HashMap::new(),
    };
    let _ = unsafe {
        EnumWindows(
            Some(collect),
            LPARAM((&mut found as *mut Enumeration) as isize),
        )
    };
    let focused = foreground();

    TRACKED.with_borrow_mut(|tracked| {
        tracked.clear();
        tracked.extend(found.windows.iter().map(|(_, window)| window.hwnd));
    });

    let mut groups = HashMap::<String, RunningApp>::new();
    for (path, window) in found.windows {
        let id = identity(&path);
        let group = groups.entry(id.clone()).or_insert_with(|| RunningApp {
            id,
            path,
            windows: Vec::new(),
            focused: false,
        });
        group.focused |=
            window.hwnd == focused && !unsafe { IsIconic(HWND(window.hwnd as _)) }.as_bool();
        group.windows.push(window);
    }

    let mut groups: Vec<_> = groups.into_values().collect();
    groups.sort_unstable_by(|left, right| left.id.cmp(&right.id));
    groups
}

unsafe extern "system" fn window_event(
    _hook: HWINEVENTHOOK,
    event: u32,
    hwnd: HWND,
    object_id: i32,
    child_id: i32,
    _thread: u32,
    _time: u32,
) {
    if hwnd.is_invalid() || object_id != OBJID_WINDOW.0 || child_id != 0 {
        return;
    }
    if event == EVENT_SYSTEM_FOREGROUND {
        let root = unsafe { GetAncestor(hwnd, GA_ROOTOWNER) };
        if hwnd.0 as isize != DOCK.get() && root.0 as isize != DOCK.get() {
            LAST_FOREGROUND.set(if root.is_invalid() {
                hwnd.0 as isize
            } else {
                root.0 as isize
            });
        }
    } else {
        let tracked = TRACKED.with_borrow(|handles| handles.contains(&(hwnd.0 as isize)));
        if !tracked
            && (event == EVENT_OBJECT_DESTROY
                || event == EVENT_OBJECT_HIDE
                || unsafe { GetAncestor(hwnd, GA_ROOT) } != hwnd
                || !candidate(hwnd))
        {
            return;
        }
    }
    if TIMER.get() == 0 {
        // Burst coalescing only. The thread sleeps in GetMessageW between events.
        TIMER.set(unsafe { SetTimer(None, 0, 55, None) });
    }
}

pub fn watch(
    dock: isize,
    mut update: impl FnMut(Vec<RunningApp>) + Send + 'static,
) -> io::Result<()> {
    thread::Builder::new()
        .name("window-events".into())
        .spawn(move || {
            DOCK.set(dock);
            let events = [
                (EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND),
                (EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MINIMIZEEND),
                (EVENT_OBJECT_CREATE, EVENT_OBJECT_HIDE),
                (EVENT_OBJECT_NAMECHANGE, EVENT_OBJECT_NAMECHANGE),
                (EVENT_OBJECT_CLOAKED, EVENT_OBJECT_UNCLOAKED),
            ];
            let hooks = events.map(|(start, end)| unsafe {
                SetWinEventHook(
                    start,
                    end,
                    None,
                    Some(window_event),
                    0,
                    0,
                    WINEVENT_OUTOFCONTEXT,
                )
            });
            update(snapshot());

            let mut message = MSG::default();
            while unsafe { GetMessageW(&mut message, None, 0, 0) }.0 > 0 {
                if message.message == WM_TIMER && message.wParam.0 == TIMER.get() {
                    let _ = unsafe { KillTimer(None, TIMER.replace(0)) };
                    update(snapshot());
                } else {
                    unsafe { DispatchMessageW(&message) };
                }
            }
            for hook in hooks {
                let _ = unsafe { UnhookWinEvent(hook) };
            }
        })?;
    Ok(())
}
