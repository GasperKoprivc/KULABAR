use crate::taskbar_recovery::{appbar_data, enable_autohide, shell_message};
use std::{cell::Cell, io};
use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
        Graphics::Gdi::{
            CreateRoundRectRgn, DeleteObject, GetMonitorInfoW, MONITOR_DEFAULTTOPRIMARY,
            MONITORINFO, MonitorFromPoint, SetWindowRgn,
        },
        UI::{
            HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI},
            Shell::{
                ABE_BOTTOM, ABM_ACTIVATE, ABM_NEW, ABM_QUERYPOS, ABM_REMOVE, ABM_SETPOS,
                ABN_POSCHANGED, DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass,
            },
            WindowsAndMessaging::{
                GetWindowRect, HWND_TOPMOST, PostMessageW, RegisterWindowMessageW, SWP_NOACTIVATE,
                SetWindowPos, WA_INACTIVE, WM_ACTIVATE, WM_APP, WM_CLIPBOARDUPDATE, WM_DESTROY,
                WM_DISPLAYCHANGE, WM_DPICHANGED, WM_NCDESTROY,
            },
        },
    },
    core::w,
};

const CALLBACK: u32 = WM_APP + 1;
const LAYOUT: u32 = WM_APP + 2;
const SUBCLASS_ID: usize = 1;
const HEIGHT: i32 = 56;
const MARGIN: i32 = 8;
const CORNER_RADIUS: i32 = 20;

#[derive(Clone, Copy)]
struct BarState {
    explorer_message: u32,
    registered: bool,
    reserved: Option<RECT>,
    width: i32,
}

thread_local! {
    static BAR: Cell<BarState> = const { Cell::new(BarState {
        explorer_message: 0, registered: false, reserved: None, width: 320,
    }) };
}

pub fn attach(hwnd: HWND) -> io::Result<()> {
    let explorer_message = unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) };
    if explorer_message == 0
        || !unsafe { SetWindowSubclass(hwnd, Some(window_proc), SUBCLASS_ID, 0) }.as_bool()
    {
        return Err(io::Error::last_os_error());
    }
    BAR.with(|bar| {
        bar.set(BarState {
            explorer_message,
            ..bar.get()
        })
    });
    if let Err(error) = enable_autohide(hwnd) {
        eprintln!("{error}");
    }
    position(hwnd);
    Ok(())
}

pub fn resize(hwnd: HWND, width: i32) {
    let changed = BAR.with(|bar| {
        let state = bar.get();
        bar.set(BarState { width, ..state });
        width != state.width
    });
    if changed {
        position(hwnd);
    }
}

fn unregister(hwnd: HWND) {
    BAR.with(|bar| {
        let state = bar.get();
        bar.set(BarState {
            registered: false,
            reserved: None,
            ..state
        });
        if state.registered {
            shell_message(ABM_REMOVE, &mut appbar_data(hwnd));
        }
    });
}

fn position(hwnd: HWND) {
    let monitor = unsafe { MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY) };
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    if !unsafe { GetMonitorInfoW(monitor, &mut info) }.as_bool() {
        return;
    }

    let mut dpi = 96;
    let mut dpi_y = 96;
    let _ = unsafe { GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut dpi_y) };
    let px = |dip: i32| (dip * dpi as i32 + 48) / 96;
    let screen = info.rcMonitor;
    let height = px(HEIGHT);
    let margin = px(MARGIN);

    let mut data = appbar_data(hwnd);
    let mut state = BAR.with(Cell::get);
    if !state.registered {
        data.uCallbackMessage = CALLBACK;
        state.registered = shell_message(ABM_NEW, &mut data) != 0;
        BAR.with(|bar| bar.set(state));
    }

    let mut bottom = info.rcWork.bottom;
    if state.registered {
        data.uEdge = ABE_BOTTOM;
        data.rc = screen;
        shell_message(ABM_QUERYPOS, &mut data);
        data.rc.top = data.rc.bottom - height - margin;
        if state.reserved != Some(data.rc) {
            if shell_message(ABM_SETPOS, &mut data) != 0 {
                state.reserved = Some(data.rc);
                BAR.with(|bar| bar.set(state));
            }
        }
        if let Some(reserved) = state.reserved {
            bottom = reserved.bottom;
        }
    }

    let width = px(state.width)
        .min(screen.right - screen.left - 2 * margin)
        .max(1);
    let left = screen.left + (screen.right - screen.left - width) / 2;
    let top = bottom - margin - height;
    let mut current = RECT::default();
    let _ = unsafe { GetWindowRect(hwnd, &mut current) };
    let target = RECT {
        left,
        top,
        right: left + width,
        bottom: top + height,
    };
    if current != target {
        let _ = unsafe {
            SetWindowPos(
                hwnd,
                Some(HWND_TOPMOST),
                left,
                top,
                width,
                height,
                SWP_NOACTIVATE,
            )
        };
    }
    let diameter = px(2 * CORNER_RADIUS);
    let region = unsafe { CreateRoundRectRgn(0, 0, width + 1, height + 1, diameter, diameter) };
    if !region.is_invalid() && unsafe { SetWindowRgn(hwnd, Some(region), true) } == 0 {
        let _ = unsafe { DeleteObject(region.into()) };
    }
}

fn request_position(hwnd: HWND) {
    let _ = unsafe { PostMessageW(Some(hwnd), LAYOUT, WPARAM(0), LPARAM(0)) };
}

unsafe extern "system" fn window_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _subclass: usize,
    _data: usize,
) -> LRESULT {
    match message {
        CALLBACK if wparam.0 == ABN_POSCHANGED as usize => {
            request_position(hwnd);
            return LRESULT(0);
        }
        LAYOUT => {
            position(hwnd);
            return LRESULT(0);
        }
        WM_DISPLAYCHANGE => {
            unregister(hwnd);
            let _ = enable_autohide(hwnd);
            request_position(hwnd);
        }
        WM_DPICHANGED => {
            BAR.with(|bar| {
                bar.set(BarState {
                    reserved: None,
                    ..bar.get()
                })
            });
            request_position(hwnd);
        }
        WM_ACTIVATE if BAR.with(|bar| bar.get().registered) => {
            let mut data = appbar_data(hwnd);
            data.lParam = LPARAM((wparam.0 & 0xFFFF != WA_INACTIVE as usize) as isize);
            shell_message(ABM_ACTIVATE, &mut data);
        }
        WM_CLIPBOARDUPDATE => crate::clipboard::receive(hwnd),
        WM_DESTROY => {
            crate::clipboard::detach(hwnd);
            crate::file_drop::detach(hwnd);
        }
        WM_NCDESTROY => {
            unregister(hwnd);
            let _ = unsafe { RemoveWindowSubclass(hwnd, Some(window_proc), SUBCLASS_ID) };
        }
        message if message == BAR.with(|bar| bar.get().explorer_message) => {
            BAR.with(|bar| {
                bar.set(BarState {
                    registered: false,
                    reserved: None,
                    ..bar.get()
                })
            });
            let _ = enable_autohide(hwnd);
            request_position(hwnd);
        }
        _ => {}
    }
    unsafe { DefSubclassProc(hwnd, message, wparam, lparam) }
}
