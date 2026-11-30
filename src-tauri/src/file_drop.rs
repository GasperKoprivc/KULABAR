use crate::{config::pin_extension, dock_apps};
use std::{
    cell::{Cell, RefCell},
    ffi::OsString,
    os::windows::ffi::OsStringExt,
    path::PathBuf,
};
use tauri::AppHandle;
use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, POINTL},
        System::{
            Com::{CoTaskMemFree, DVASPECT_CONTENT, FORMATETC, IDataObject, TYMED_HGLOBAL},
            Ole::{
                CF_HDROP, DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_NONE, IDropTarget,
                IDropTarget_Impl, OleInitialize, OleUninitialize, RegisterDragDrop,
                ReleaseStgMedium, RevokeDragDrop,
            },
            SystemServices::MODIFIERKEYS_FLAGS,
        },
        UI::{
            Shell::{
                DragQueryFileW, HDROP, IShellItemArray, SHCreateShellItemArrayFromDataObject,
                SIGDN_FILESYSPATH,
            },
            WindowsAndMessaging::{EnumChildWindows, IsChild},
        },
    },
    core::{BOOL, Ref, implement},
};

struct Registration {
    target: IDropTarget,
    handles: Vec<HWND>,
}

thread_local! {
    static REGISTRATION: RefCell<Option<Registration>> = const { RefCell::new(None) };
}

fn register(hwnd: HWND, target: &IDropTarget) -> windows::core::Result<()> {
    let _ = unsafe { RevokeDragDrop(hwnd) };
    unsafe { RegisterDragDrop(hwnd, target) }
}

pub fn attach(hwnd: HWND, app: AppHandle) -> windows::core::Result<()> {
    unsafe { OleInitialize(None) }?;
    let target: IDropTarget = FileDrop {
        app,
        accepted: Cell::new(false),
    }
    .into();
    if let Err(error) = register(hwnd, &target) {
        unsafe { OleUninitialize() };
        return Err(error);
    }
    REGISTRATION.replace(Some(Registration {
        target,
        handles: vec![hwnd],
    }));
    Ok(())
}

pub fn attach_children(hwnd: HWND) {
    let mut children = Vec::new();
    let _ = unsafe {
        EnumChildWindows(
            Some(hwnd),
            Some(collect_child),
            LPARAM((&mut children as *mut Vec<HWND>) as isize),
        )
    };
    REGISTRATION.with_borrow_mut(|registration| {
        if let Some(registration) = registration {
            // WebView2 can create input windows when the initially hidden dock is shown.
            for child in children {
                if !registration.handles.contains(&child)
                    && register(child, &registration.target).is_ok()
                {
                    registration.handles.push(child);
                }
            }
        }
    });
}

unsafe extern "system" fn collect_child(hwnd: HWND, data: LPARAM) -> BOOL {
    // EnumChildWindows calls this synchronously with our live child list.
    unsafe { (&mut *(data.0 as *mut Vec<HWND>)).push(hwnd) };
    BOOL(1)
}

pub fn detach(hwnd: HWND) {
    if let Some(registration) = REGISTRATION.take() {
        for &handle in &registration.handles {
            if handle == hwnd || unsafe { IsChild(hwnd, handle) }.as_bool() {
                let _ = unsafe { RevokeDragDrop(handle) };
            }
        }
        drop(registration);
        unsafe { OleUninitialize() };
    }
}

fn paths(data: Ref<'_, IDataObject>) -> Vec<PathBuf> {
    let Some(data) = data.as_ref() else {
        return Vec::new();
    };
    let format = FORMATETC {
        cfFormat: CF_HDROP.0,
        dwAspect: DVASPECT_CONTENT.0,
        lindex: -1,
        tymed: TYMED_HGLOBAL.0 as u32,
        ..Default::default()
    };
    if let Ok(mut storage) = unsafe { data.GetData(&format) } {
        let handle = unsafe { HDROP(storage.u.hGlobal.0) };
        let count = unsafe { DragQueryFileW(handle, u32::MAX, None) };
        let mut files = Vec::with_capacity(count as usize);
        for index in 0..count {
            let len = unsafe { DragQueryFileW(handle, index, None) };
            if len > 0 {
                let mut name = vec![0; len as usize + 1];
                let read = unsafe { DragQueryFileW(handle, index, Some(&mut name)) };
                files.push(OsString::from_wide(&name[..read as usize]).into());
            }
        }
        unsafe { ReleaseStgMedium(&mut storage) };
        return files;
    }

    // Explorer can provide shell items in place of a CF_HDROP list.
    let Ok(items) = (unsafe { SHCreateShellItemArrayFromDataObject::<_, IShellItemArray>(data) })
    else {
        return Vec::new();
    };
    let mut files = Vec::new();
    for index in 0..unsafe { items.GetCount() }.unwrap_or_default() {
        let Ok(item) = (unsafe { items.GetItemAt(index) }) else {
            continue;
        };
        if let Ok(name) = unsafe { item.GetDisplayName(SIGDN_FILESYSPATH) } {
            files.push(unsafe { OsString::from_wide(name.as_wide()) }.into());
            unsafe { CoTaskMemFree(Some(name.0.cast())) };
        }
    }
    files
}

#[implement(IDropTarget)]
struct FileDrop {
    app: AppHandle,
    accepted: Cell<bool>,
}

fn effect(effect: *mut DROPEFFECT, accepted: bool) {
    if !effect.is_null() {
        unsafe {
            *effect = if accepted && (*effect & DROPEFFECT_COPY) != DROPEFFECT_NONE {
                DROPEFFECT_COPY
            } else {
                DROPEFFECT_NONE
            };
        }
    }
}

#[allow(non_snake_case)]
impl IDropTarget_Impl for FileDrop_Impl {
    fn DragEnter(
        &self,
        data: Ref<'_, IDataObject>,
        _: MODIFIERKEYS_FLAGS,
        _: &POINTL,
        result: *mut DROPEFFECT,
    ) -> windows::core::Result<()> {
        let accepted = paths(data).iter().any(|path| pin_extension(path).is_some());
        self.accepted.set(accepted);
        dock_apps::file_hover(&self.app, accepted);
        effect(result, accepted);
        Ok(())
    }

    fn DragOver(
        &self,
        _: MODIFIERKEYS_FLAGS,
        _: &POINTL,
        result: *mut DROPEFFECT,
    ) -> windows::core::Result<()> {
        effect(result, self.accepted.get());
        Ok(())
    }

    fn DragLeave(&self) -> windows::core::Result<()> {
        self.accepted.set(false);
        dock_apps::file_hover(&self.app, false);
        Ok(())
    }

    fn Drop(
        &self,
        data: Ref<'_, IDataObject>,
        _: MODIFIERKEYS_FLAGS,
        _: &POINTL,
        result: *mut DROPEFFECT,
    ) -> windows::core::Result<()> {
        let files = paths(data);
        let accepted = files.iter().any(|path| pin_extension(path).is_some());
        self.accepted.set(false);
        dock_apps::file_hover(&self.app, false);
        if accepted {
            dock_apps::files_dropped(&self.app, files);
        }
        effect(result, accepted);
        Ok(())
    }
}
