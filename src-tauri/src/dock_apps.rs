use crate::{
    config::{self, Config, Pin, wide},
    icons::Icons,
    preferences::{Preferences, Profile},
    windows_list::{AppWindow, RunningApp},
};
use serde::Serialize;
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    sync::Mutex,
};
use tauri::{AppHandle, Emitter, Manager, State, WebviewWindow};
use tauri_plugin_dialog::DialogExt;
use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, POINT, WPARAM},
        UI::{Shell::ShellExecuteW, WindowsAndMessaging::*},
    },
    core::{Owned, PCWSTR, w},
};

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DockEntry {
    id: String,
    label: String,
    #[serde(skip)]
    path: PathBuf,
    pinned: bool,
    focused: bool,
    windows: Vec<AppWindow>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DockSnapshot {
    revision: u64,
    entries: Vec<DockEntry>,
    windows_pin_count: usize,
    offer_import: bool,
}

struct DockData {
    revision: u64,
    pins: Vec<Pin>,
    running: Vec<RunningApp>,
    windows_pins: Vec<PathBuf>,
    import_answered: bool,
}

pub struct DockApps {
    data: Mutex<DockData>,
    icons: Icons,
}

fn app_label(path: &Path) -> String {
    let stem = path.file_stem().unwrap_or_default().to_string_lossy();
    match stem.to_ascii_lowercase().as_str() {
        "explorer" => "File Explorer".into(),
        "chrome" => "Google Chrome".into(),
        "msedge" => "Microsoft Edge".into(),
        "code" => "Visual Studio Code".into(),
        "wt" | "windowsterminal" => "Windows Terminal".into(),
        _ => stem.into_owned(),
    }
}

impl DockData {
    fn entries(&self) -> Vec<DockEntry> {
        let pinned_ids: HashSet<_> = self.pins.iter().map(|pin| pin.id.as_str()).collect();
        let pinned = self.pins.iter().map(|pin| {
            let running = self.running.iter().find(|app| app.id == pin.id);
            DockEntry {
                id: pin.id.clone(),
                label: app_label(&pin.path),
                path: pin.path.clone(),
                pinned: true,
                focused: running.is_some_and(|app| app.focused),
                windows: running.map_or_else(Vec::new, |app| app.windows.clone()),
            }
        });
        let unpinned = self
            .running
            .iter()
            .filter(|app| !pinned_ids.contains(app.id.as_str()))
            .map(|app| DockEntry {
                id: app.id.clone(),
                label: app_label(&app.path),
                path: app.path.clone(),
                pinned: false,
                focused: app.focused,
                windows: app.windows.clone(),
            });
        pinned.chain(unpinned).collect()
    }

    fn snapshot(&self) -> DockSnapshot {
        DockSnapshot {
            revision: self.revision,
            entries: self.entries(),
            windows_pin_count: self.windows_pins.len(),
            offer_import: !self.import_answered && !self.windows_pins.is_empty(),
        }
    }

    fn publish(&mut self, app: &AppHandle) {
        self.revision += 1;
        let _ = app.emit("dock-changed", self.snapshot());
    }
}

impl DockApps {
    pub fn pins_from(config: &Config) -> Vec<Pin> {
        let mut seen = HashSet::new();
        config
            .pins
            .iter()
            .cloned()
            .filter_map(Pin::from_path)
            .filter(|pin| seen.insert(pin.id.clone()))
            .collect()
    }

    pub fn load(config: &Config, cache: PathBuf) -> Self {
        let pins = Self::pins_from(config);
        Self {
            data: Mutex::new(DockData {
                revision: 0,
                pins,
                running: Vec::new(),
                windows_pins: config::windows_pins(),
                import_answered: config.import_answered,
            }),
            icons: Icons::new(cache),
        }
    }

    pub fn replace_pins(&self, app: &AppHandle, pins: Vec<Pin>, answered: bool) {
        let mut data = self.data.lock().unwrap();
        data.pins = pins;
        data.import_answered = answered;
        data.publish(app);
    }

    pub fn offer_import(&self) -> bool {
        self.data.lock().unwrap().snapshot().offer_import
    }

    pub fn update_running(&self, app: &AppHandle, mut running: Vec<RunningApp>) {
        let mut data = self.data.lock().unwrap();
        // Keep each existing group in place while its window list or foreground state changes.
        running.sort_by_key(|group| {
            data.running
                .iter()
                .position(|old| old.id == group.id)
                .unwrap_or(usize::MAX)
        });
        if data.running != running {
            data.running = running;
            data.publish(app);
        }
    }

    fn entry(&self, id: &str) -> Result<DockEntry, String> {
        self.data
            .lock()
            .unwrap()
            .entries()
            .into_iter()
            .find(|entry| entry.id == id)
            .ok_or_else(|| "This app is no longer on the dock.".into())
    }

    fn save(
        &self,
        app: &AppHandle,
        profile: &mut Profile,
        data: &mut DockData,
        pins: Vec<Pin>,
        answered: bool,
    ) -> Result<(), String> {
        let mut next = profile.clone();
        next.apps = Config::with_pins(&pins, answered);
        next.apps.validate()?;
        app.state::<Preferences>().save(profile, next)?;
        data.pins = pins;
        data.import_answered = answered;
        data.publish(app);
        Ok(())
    }

    fn add(&self, app: &AppHandle, pins: Vec<Pin>, answer_import: bool) -> Result<(), String> {
        let preferences = app.state::<Preferences>();
        let mut profile = preferences.lock();
        let mut data = self.data.lock().unwrap();
        let mut combined = data.pins.clone();
        let mut ids: HashSet<_> = combined.iter().map(|pin| pin.id.clone()).collect();
        combined.extend(pins.into_iter().filter(|pin| ids.insert(pin.id.clone())));
        let answered = data.import_answered || answer_import;
        if combined.len() == data.pins.len() && answered == data.import_answered {
            return Ok(());
        }
        self.save(app, &mut profile, &mut data, combined, answered)
    }

    fn unpin(&self, app: &AppHandle, id: &str) -> Result<(), String> {
        let preferences = app.state::<Preferences>();
        let mut profile = preferences.lock();
        let mut data = self.data.lock().unwrap();
        let mut pins = data.pins.clone();
        pins.retain(|pin| pin.id != id);
        let answered = data.import_answered;
        self.save(app, &mut profile, &mut data, pins, answered)
    }
}

fn add_files(app: &AppHandle, paths: Vec<PathBuf>) -> Result<(), String> {
    let pins: Vec<_> = paths
        .into_iter()
        .filter(|path| path.is_file())
        .filter_map(Pin::from_path)
        .collect();
    if pins.is_empty() {
        return Err("Choose an existing Windows executable (.exe) or shortcut (.lnk).".into());
    }
    app.state::<DockApps>().add(app, pins, false)
}

#[tauri::command]
pub fn dock_snapshot(state: State<'_, DockApps>) -> DockSnapshot {
    state.data.lock().unwrap().snapshot()
}

#[tauri::command]
pub async fn app_icon(app: AppHandle, id: String) -> Option<String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<DockApps>();
        let entry = state.entry(&id).ok()?;
        state.icons.get(&entry.path)
    })
    .await
    .ok()
    .flatten()
}

#[tauri::command]
pub async fn pick_apps(window: WebviewWindow) -> Result<(), String> {
    let app = window.app_handle().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let picked = app
            .dialog()
            .file()
            .set_parent(&window)
            .set_title("Pin apps to KULABAR")
            .add_filter("Windows apps and shortcuts", &["exe", "lnk"])
            .blocking_pick_files();
        match picked {
            Some(paths) => add_files(
                &app,
                paths
                    .into_iter()
                    .filter_map(|path| path.into_path().ok())
                    .collect(),
            ),
            None => Ok(()),
        }
    })
    .await
    .map_err(|error| error.to_string())?
}

pub fn file_hover(app: &AppHandle, supported: bool) {
    let _ = app.emit("dock-file-over", supported);
}

pub fn files_dropped(app: &AppHandle, paths: Vec<PathBuf>) {
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || report(&app, add_files(&app, paths)));
}

#[tauri::command]
pub async fn import_pins(app: AppHandle, accept: bool) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        let pins = if accept {
            config::windows_pins()
                .into_iter()
                .filter_map(Pin::from_path)
                .collect()
        } else {
            Vec::new()
        };
        app.state::<DockApps>().add(&app, pins, true)
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
pub fn unpin_app(app: AppHandle, id: String) -> Result<(), String> {
    app.state::<DockApps>().unpin(&app, &id)
}

fn move_entry<T>(items: &mut Vec<T>, id_of: impl Fn(&T) -> &str, from: &str, to: &str) -> bool {
    let Some(source) = items.iter().position(|item| id_of(item) == from) else {
        return false;
    };
    let Some(target) = items.iter().position(|item| id_of(item) == to) else {
        return false;
    };
    if source == target {
        return false;
    }
    let item = items.remove(source);
    items.insert(target, item);
    true
}

#[tauri::command]
pub fn reorder_apps(app: AppHandle, from: String, to: String) -> Result<(), String> {
    let preferences = app.state::<Preferences>();
    let mut profile = preferences.lock();
    let state = app.state::<DockApps>();
    let mut data = state.data.lock().unwrap();
    let mut pins = data.pins.clone();
    if move_entry(&mut pins, |pin| &pin.id, &from, &to) {
        let answered = data.import_answered;
        return state.save(&app, &mut profile, &mut data, pins, answered);
    }
    if pins.iter().all(|pin| pin.id != from && pin.id != to)
        && move_entry(&mut data.running, |group| &group.id, &from, &to)
    {
        data.publish(&app);
    }
    Ok(())
}

fn launch(owner: HWND, path: &Path) -> Result<(), String> {
    let _apartment = config::ComApartment::enter().map_err(|error| error.to_string())?;
    let file = wide(path.as_os_str());
    let parent = path.parent().map(|dir| wide(dir.as_os_str()));
    let directory = parent
        .as_ref()
        .map_or(PCWSTR::null(), |dir| PCWSTR(dir.as_ptr()));
    let status = unsafe {
        ShellExecuteW(
            Some(owner),
            w!("open"),
            PCWSTR(file.as_ptr()),
            PCWSTR::null(),
            directory,
            SW_SHOWNORMAL,
        )
    }
    .0 as isize;
    if status <= 32 {
        return Err(format!(
            "Windows could not open {} (code {status}).",
            app_label(path)
        ));
    }
    Ok(())
}

fn activate(window: &AppWindow, minimize: bool) -> Result<(), String> {
    let hwnd = window.handle().ok_or("That window has closed.")?;
    if minimize {
        let _ = unsafe { ShowWindowAsync(hwnd, SW_MINIMIZE) };
        return Ok(());
    }
    if unsafe { IsIconic(hwnd) }.as_bool() {
        let _ = unsafe { ShowWindowAsync(hwnd, SW_RESTORE) };
    }
    if !unsafe { SetForegroundWindow(hwnd) }.as_bool() && unsafe { GetForegroundWindow() } != hwnd {
        let _ = unsafe { FlashWindow(hwnd, true) };
    }
    Ok(())
}

fn report(app: &AppHandle, result: Result<(), String>) {
    if let Err(error) = result {
        let _ = app.emit("dock-action-error", error);
    }
}

#[tauri::command]
pub fn activate_app(window: WebviewWindow, id: String, new_instance: bool) -> Result<(), String> {
    let entry = window.state::<DockApps>().entry(&id)?;
    let ui = window.clone();
    window
        .run_on_main_thread(move || {
            let result = match entry.windows.first().filter(|_| !new_instance) {
                Some(target) => activate(target, entry.focused),
                None => ui
                    .hwnd()
                    .map_err(|error| error.to_string())
                    .and_then(|hwnd| launch(hwnd, &entry.path)),
            };
            report(ui.app_handle(), result);
        })
        .map_err(|error| error.to_string())
}

enum MenuAction {
    NewInstance,
    Pin,
    Unpin,
    Focus(AppWindow),
    Close(AppWindow),
}

fn append(menu: HMENU, id: usize, title: &str) -> windows::core::Result<()> {
    let title: Vec<u16> = title
        .replace('&', "&&")
        .replace(['\t', '\r', '\n', '\0'], " ")
        .encode_utf16()
        .chain(Some(0))
        .collect();
    unsafe { AppendMenuW(menu, MF_STRING, id, PCWSTR(title.as_ptr())) }
}

fn popup(owner: HWND, app: &AppHandle, entry: DockEntry, anchor: POINT) -> Result<(), String> {
    let menu = unsafe { CreatePopupMenu().map(|menu| Owned::new(menu)) }
        .map_err(|error| error.to_string())?;
    let pin = if entry.pinned {
        (MenuAction::Unpin, "Unpin from KULABAR")
    } else {
        (MenuAction::Pin, "Pin to KULABAR")
    };
    let mut actions = vec![
        (MenuAction::NewInstance, "Open new instance".into()),
        (pin.0, pin.1.into()),
    ];

    for window in &entry.windows {
        let title: String = window.title.chars().take(58).collect();
        let close_label = if entry.windows.len() == 1 {
            "Close window".into()
        } else {
            format!("Close {title}")
        };
        actions.push((MenuAction::Focus(window.clone()), title));
        actions.push((MenuAction::Close(window.clone()), close_label));
    }
    for (index, (_, label)) in actions.iter().enumerate() {
        if index == 2 {
            unsafe { AppendMenuW(*menu, MF_SEPARATOR, 0, PCWSTR::null()) }
                .map_err(|error| error.to_string())?;
        }
        append(*menu, index + 1, label).map_err(|error| error.to_string())?;
    }

    let _ = unsafe { SetForegroundWindow(owner) };
    let selected = unsafe {
        TrackPopupMenu(
            *menu,
            TPM_RETURNCMD
                | TPM_RIGHTBUTTON
                | if app.state::<Preferences>().lock().appearance.edge
                    == crate::appearance::Edge::Top
                {
                    TPM_TOPALIGN
                } else {
                    TPM_BOTTOMALIGN
                },
            anchor.x,
            anchor.y,
            None,
            owner,
            None,
        )
    }
    .0;
    let _ = unsafe { PostMessageW(Some(owner), WM_NULL, WPARAM(0), LPARAM(0)) };
    if selected <= 0 {
        return Ok(());
    }
    let (action, _) = actions.swap_remove((selected - 1) as usize);
    match action {
        MenuAction::NewInstance => launch(owner, &entry.path),
        MenuAction::Pin => {
            let pin = Pin::from_path(entry.path).ok_or("This Windows app cannot be pinned.")?;
            app.state::<DockApps>().add(app, vec![pin], false)
        }
        MenuAction::Unpin => app.state::<DockApps>().unpin(app, &entry.id),
        MenuAction::Focus(window) => activate(&window, false),
        MenuAction::Close(window) => {
            let hwnd = window.handle().ok_or("That window has closed.")?;
            unsafe { PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0)) }
                .map_err(|error| error.to_string())
        }
    }
}

#[tauri::command]
pub fn app_menu(window: WebviewWindow, id: String, x: f64, y: f64) -> Result<(), String> {
    let entry = window.state::<DockApps>().entry(&id)?;
    let ui = window.clone();
    window
        .run_on_main_thread(move || {
            let result = (|| {
                let hwnd = ui.hwnd().map_err(|error| error.to_string())?;
                let position = ui.inner_position().map_err(|error| error.to_string())?;
                let scale = ui.scale_factor().map_err(|error| error.to_string())?;
                let anchor = POINT {
                    x: position.x + (x * scale).round() as i32,
                    y: position.y + (y * scale).round() as i32,
                };
                popup(hwnd, ui.app_handle(), entry, anchor)
            })();
            report(ui.app_handle(), result);
        })
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub fn bar_menu(window: WebviewWindow) -> Result<(), String> {
    if window.label() != "main" {
        return Err("Only the dock has a dock menu.".into());
    }
    let ui = window.clone();
    let top = window.state::<Preferences>().lock().appearance.edge == crate::appearance::Edge::Top;
    window
        .run_on_main_thread(move || {
            let result = (|| {
                let hwnd = ui.hwnd().map_err(|error| error.to_string())?;
                let menu = unsafe { CreatePopupMenu().map(|menu| Owned::new(menu)) }
                    .map_err(|error| error.to_string())?;
                for (id, label) in [
                    "Settings",
                    "Widget gallery",
                    "Edit dock",
                    "Pin an app",
                    "Quit and restore taskbar",
                ]
                .iter()
                .enumerate()
                {
                    append(*menu, id + 1, label).map_err(|error| error.to_string())?;
                }
                let mut cursor = POINT::default();
                unsafe { GetCursorPos(&mut cursor) }.map_err(|error| error.to_string())?;
                let alignment = if top { TPM_TOPALIGN } else { TPM_BOTTOMALIGN };
                let _ = unsafe { SetForegroundWindow(hwnd) };
                let selected = unsafe {
                    TrackPopupMenu(
                        *menu,
                        TPM_RETURNCMD | TPM_RIGHTBUTTON | alignment,
                        cursor.x,
                        cursor.y,
                        None,
                        hwnd,
                        None,
                    )
                }
                .0;
                let _ = unsafe { PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0)) };
                let app = ui.app_handle();
                match selected {
                    1 => crate::open_settings(app.clone())?,
                    2 => {
                        let app = app.clone();
                        tauri::async_runtime::spawn(async move {
                            let result =
                                crate::widget_windows::open_gallery(app.clone(), None).await;
                            report(&app, result);
                        });
                    }
                    3 => {
                        app.state::<crate::widgets::WidgetLayout>()
                            .change(app, crate::widgets::WidgetChange::Edit { editing: true })?;
                    }
                    4 => {
                        let window = ui.clone();
                        tauri::async_runtime::spawn(async move {
                            let result = pick_apps(window.clone()).await;
                            report(window.app_handle(), result);
                        });
                    }
                    5 => crate::quit(app.clone()),
                    _ => {}
                }
                Ok(())
            })();
            report(ui.app_handle(), result);
        })
        .map_err(|error| error.to_string())
}
