use crate::widgets::{WidgetChange, WidgetLayout};
use tauri::{
    AppHandle, Manager, PhysicalPosition, State, WebviewUrl, WebviewWindow, WebviewWindowBuilder,
};
use windows::Win32::{Foundation::POINT, UI::WindowsAndMessaging::GetCursorPos};

#[tauri::command]
pub async fn open_gallery(app: AppHandle, key: Option<u32>) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || -> tauri::Result<()> {
        let handle = app;
        let url = key.map_or_else(
            || "index.html?view=gallery".to_string(),
            |key| format!("index.html?view=gallery&widget={key}"),
        );
        let theme = crate::appearance::get_appearance(handle.clone()).window_theme();
        let window = match handle.get_webview_window("gallery") {
            Some(window) => {
                let mut target = window.url()?;
                target.set_query(url.split_once('?').map(|(_, query)| query));
                if window.url()? != target {
                    window.navigate(target)?;
                }
                window
            }
            None => WebviewWindowBuilder::new(&handle, "gallery", WebviewUrl::App(url.into()))
                .title("KULABAR Widget Gallery")
                .theme(theme)
                .inner_size(1040.0, 625.0)
                .min_inner_size(610.0, 390.0)
                .center()
                .build()?,
        };
        window.unminimize()?;
        window.show()?;
        window.set_focus()
    })
    .await
    .map_err(|error| error.to_string())?
    .map_err(|error| error.to_string())
}

#[tauri::command]
pub async fn open_widget_flyout(
    app: AppHandle,
    state: State<'_, WidgetLayout>,
    key: u32,
    anchor: i32,
) -> Result<(), String> {
    state.item(key)?;
    tauri::async_runtime::spawn_blocking(move || -> tauri::Result<()> {
        let handle = app;
        let Some(bar) = handle.get_webview_window("main") else {
            return Ok(());
        };
        let Some(monitor) = bar.current_monitor()? else {
            return Ok(());
        };
        let width: f64 = 330.0;
        let height: f64 = 275.0;
        let scale = monitor.scale_factor();
        let center = bar.inner_position()?;
        let edge = monitor.position();
        let size = monitor.size();
        let left = (center.x + ((f64::from(anchor) - width / 2.0) * scale).round() as i32).clamp(
            edge.x,
            (edge.x + size.width as i32 - (width * scale).round() as i32).max(edge.x),
        );
        let appearance = handle
            .state::<crate::preferences::Preferences>()
            .lock()
            .appearance;
        let gap = (10.0 * scale).round() as i32;
        let flyout_height = (height * scale).round() as i32;
        let top = match appearance.edge {
            crate::appearance::Edge::Top => center.y + bar.inner_size()?.height as i32 + gap,
            crate::appearance::Edge::Bottom => center.y - flyout_height - gap,
        }
        .clamp(
            edge.y,
            (edge.y + size.height as i32 - flyout_height).max(edge.y),
        );
        let query = format!("view=flyout&widget={key}");
        let window = match handle.get_webview_window("widget-flyout") {
            Some(window) => {
                let mut target = window.url()?;
                target.set_query(Some(&query));
                if window.is_visible()? && window.url()? == target {
                    return window.hide();
                }
                if window.url()? != target {
                    window.navigate(target)?;
                }
                window
            }
            None => {
                let window = WebviewWindowBuilder::new(
                    &handle,
                    "widget-flyout",
                    WebviewUrl::App(format!("index.html?{query}").into()),
                )
                .title("KULABAR Widget")
                .inner_size(width, height)
                .resizable(false)
                .decorations(false)
                .transparent(true)
                .skip_taskbar(true)
                .always_on_top(true)
                .visible(false)
                .build()?;
                appearance.apply_material(&window);
                window
            }
        };
        window.set_position(PhysicalPosition::new(left, top))?;
        window.show()?;
        window.set_focus()
    })
    .await
    .map_err(|error| error.to_string())?
    .map_err(|error| error.to_string())
}

#[tauri::command]
pub fn hide_widget_flyout(window: WebviewWindow) -> Result<(), String> {
    if window.label() != "widget-flyout" {
        return Err("Not a widget flyout.".into());
    }
    window.hide().map_err(|error| error.to_string())
}

#[tauri::command]
pub fn drop_gallery_widget(
    window: WebviewWindow,
    app: AppHandle,
    state: State<'_, WidgetLayout>,
    id: String,
) -> Result<bool, String> {
    if window.label() != "gallery" {
        return Ok(false);
    }
    let Some(bar) = app.get_webview_window("main") else {
        return Ok(false);
    };
    let position = bar.inner_position().map_err(|error| error.to_string())?;
    let size = bar.inner_size().map_err(|error| error.to_string())?;
    let mut point = POINT::default();
    if unsafe { GetCursorPos(&mut point) }.is_err()
        || point.x < position.x
        || point.y < position.y
        || point.x >= position.x + size.width as i32
        || point.y >= position.y + size.height as i32
    {
        return Ok(false);
    }
    state.change(&app, WidgetChange::Add { id, before: None })?;
    Ok(true)
}

#[tauri::command]
pub async fn open_connections(app: AppHandle) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || crate::settings(&app, true))
        .await
        .map_err(|error| error.to_string())?
        .map_err(|error| error.to_string())
}
