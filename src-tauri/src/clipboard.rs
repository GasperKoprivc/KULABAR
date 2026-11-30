use serde_json::{Value, json};
use std::{
    collections::VecDeque,
    ffi::OsStr,
    os::windows::ffi::OsStrExt,
    sync::{
        Mutex,
        atomic::{AtomicUsize, Ordering},
    },
};
use tauri::WebviewWindow;
use windows::{
    Win32::{
        Foundation::{HANDLE, HGLOBAL, HWND},
        System::{
            DataExchange::{
                AddClipboardFormatListener, CloseClipboard, EmptyClipboard, GetClipboardData,
                IsClipboardFormatAvailable, OpenClipboard, RegisterClipboardFormatW,
                RemoveClipboardFormatListener, SetClipboardData,
            },
            Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock},
            Ole::CF_UNICODETEXT,
        },
    },
    core::w,
};

static LIMIT: AtomicUsize = AtomicUsize::new(0);
static ITEMS: Mutex<VecDeque<String>> = Mutex::new(VecDeque::new());

pub fn set_limit(limit: usize) {
    LIMIT.store(limit.min(30), Ordering::Relaxed);
    if let Ok(mut items) = ITEMS.lock() {
        items.truncate(limit);
    }
}
pub fn attach(hwnd: HWND) {
    let _ = unsafe { AddClipboardFormatListener(hwnd) };
}
pub fn detach(hwnd: HWND) {
    let _ = unsafe { RemoveClipboardFormatListener(hwnd) };
}

struct Clipboard;
impl Drop for Clipboard {
    fn drop(&mut self) {
        let _ = unsafe { CloseClipboard() };
    }
}

pub fn receive(hwnd: HWND) {
    let limit = LIMIT.load(Ordering::Relaxed);
    if limit == 0 {
        return;
    }
    let exclude =
        unsafe { RegisterClipboardFormatW(w!("ExcludeClipboardContentFromMonitorProcessing")) };

    if unsafe { OpenClipboard(Some(hwnd)) }.is_err() {
        return;
    }
    let _clipboard = Clipboard;
    if exclude != 0 && unsafe { IsClipboardFormatAvailable(exclude) }.is_ok() {
        return;
    }
    let Ok(handle) = (unsafe { GetClipboardData(u32::from(CF_UNICODETEXT.0)) }) else {
        return;
    };
    let global = HGLOBAL(handle.0);
    let length = (unsafe { GlobalSize(global) } / 2).min(32768);
    let ptr = unsafe { GlobalLock(global) }.cast::<u16>();
    if ptr.is_null() {
        return;
    }
    let slice = unsafe { std::slice::from_raw_parts(ptr, length) };
    let end = slice.iter().position(|&ch| ch == 0).unwrap_or(length);
    let text = String::from_utf16_lossy(&slice[..end]);
    let _ = unsafe { GlobalUnlock(global) };
    if !text.trim().is_empty() {
        if let Ok(mut items) = ITEMS.lock() {
            let limit = LIMIT.load(Ordering::Relaxed);
            if limit > 0 {
                items.retain(|item| item != &text);
                items.push_front(text);
                items.truncate(limit);
            }
        }
    }
}
pub fn snapshot() -> Value {
    let enabled = LIMIT.load(Ordering::Relaxed) > 0;
    let items = ITEMS
        .lock()
        .map(|items| {
            items
                .iter()
                .map(|text| json!({"text":text}))
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    json!({"enabled":enabled,"items":items})
}

#[tauri::command]
pub fn clipboard_item(window: WebviewWindow, index: Option<usize>) -> Result<(), String> {
    if window.label() != "widget-flyout" || LIMIT.load(Ordering::Relaxed) == 0 {
        return Err("Clipboard history is disabled.".into());
    }
    let Some(index) = index else {
        ITEMS
            .lock()
            .map_err(|_| "Clipboard history is unavailable.")?
            .clear();
        return Ok(());
    };
    let text = ITEMS
        .lock()
        .map_err(|_| "Clipboard history is unavailable.")?
        .get(index)
        .cloned()
        .ok_or("This item is no longer available.")?;
    let hwnd = window.hwnd().map_err(|_| "Clipboard is unavailable.")?;
    unsafe {
        OpenClipboard(Some(hwnd)).map_err(|_| "Clipboard is busy.")?;
        let _clipboard = Clipboard;
        let buffer: Vec<u16> = OsStr::new(&text).encode_wide().chain(Some(0)).collect();
        let global = GlobalAlloc(GMEM_MOVEABLE, buffer.len() * 2)
            .map_err(|_| "Clipboard is unavailable.")?;
        let ptr = GlobalLock(global).cast::<u16>();
        if ptr.is_null() {
            let _ = windows::Win32::Foundation::GlobalFree(Some(global));
            return Err("Clipboard is unavailable.".into());
        }
        std::ptr::copy_nonoverlapping(buffer.as_ptr(), ptr, buffer.len());
        let _ = GlobalUnlock(global);
        if EmptyClipboard().is_err()
            || SetClipboardData(u32::from(CF_UNICODETEXT.0), Some(HANDLE(global.0))).is_err()
        {
            let _ = windows::Win32::Foundation::GlobalFree(Some(global));
            return Err("Clipboard could not be updated.".into());
        }
    }
    Ok(())
}
