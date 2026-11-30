mod appbar;
mod appearance;
mod clipboard;
mod config;
mod connections;
mod dock_apps;
mod file_drop;
mod icons;
mod preferences;
mod productivity;
mod providers;
mod taskbar_recovery;
mod widget_windows;
mod widgets;
mod windows_list;

use tauri::{Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder};
use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2Controller4;
use windows::core::Interface;

fn settings(app: &tauri::AppHandle, connections: bool) -> tauri::Result<()> {
    let route = if connections {
        "index.html?view=settings&tab=connections"
    } else {
        "index.html?view=settings"
    };
    let theme = appearance::get_appearance(app.clone()).window_theme();
    let window = match app.get_webview_window("settings") {
        Some(window) => {
            if connections {
                let original = window.url()?;
                if original.host().is_some()
                    && original.query() != Some("view=settings&tab=connections")
                {
                    let mut target = original;
                    target.set_query(Some("view=settings&tab=connections"));
                    window.navigate(target)?;
                }
            }
            window
        }
        None => WebviewWindowBuilder::new(app, "settings", WebviewUrl::App(route.into()))
            .title("KULABAR Settings")
            .theme(theme)
            .inner_size(900.0, 650.0)
            .min_inner_size(600.0, 420.0)
            .center()
            .build()?,
    };
    window.unminimize()?;
    window.show()?;
    window.set_focus()
}

#[tauri::command]
fn open_settings(app: tauri::AppHandle) -> Result<(), String> {
    // WebView IPC commands may run on the UI thread. Queue window creation outside IPC.
    let ui = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        if let Err(error) = settings(&ui, false) {
            eprintln!("{error}");
        }
    });
    Ok(())
}

#[tauri::command]
fn size_bar(window: WebviewWindow, width: u32) -> Result<(), String> {
    if window.label() != "main" {
        return Err("only the bar can change its size".into());
    }
    let ui = window.clone();
    window
        .run_on_main_thread(move || {
            if let Ok(hwnd) = ui.hwnd() {
                appbar::resize(hwnd, width.clamp(96, 10_000) as i32);
                if !ui.is_visible().unwrap_or(false) {
                    let _ = ui.show();
                    file_drop::attach_children(hwnd);
                }
            }
        })
        .map_err(|error| error.to_string())
}

#[tauri::command]
fn quit(app: tauri::AppHandle) {
    if let Some(state) = app.try_state::<productivity::Productivity>() {
        state.enable_screen_time(false);
    }
    app.exit(0);
}

pub fn run() {
    let mut args = std::env::args().skip(1);
    let mode = args.next();
    let maintenance = match mode.as_deref() {
        Some("--restore-taskbar") => Some(taskbar_recovery::restore_now()),
        Some("--taskbar-watchdog" | "--spawn-taskbar-watchdog") => {
            let result = args
                .next()
                .and_then(|arg| arg.parse().ok())
                .ok_or_else(|| std::io::Error::other("missing watchdog parent PID"))
                .map_err(Into::into)
                .and_then(|pid| match mode.as_deref() {
                    Some("--spawn-taskbar-watchdog") => {
                        taskbar_recovery::spawn_watchdog(pid).map_err(Into::into)
                    }
                    _ => taskbar_recovery::watch(pid),
                });
            Some(result)
        }
        _ => None,
    };
    if let Some(result) = maintenance {
        if let Err(error) = result {
            eprintln!("{error}");
            std::process::exit(1);
        }
        return;
    }

    let log_panic = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        log_panic(info);
        // Closing the process handle wakes the independent taskbar watchdog.
        std::process::abort();
    }));

    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _, _| {
            let _ = open_settings(app.clone());
        }))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .invoke_handler(tauri::generate_handler![
            size_bar,
            open_settings,
            quit,
            appearance::get_appearance,
            appearance::update_appearance,
            appearance::refresh_material,
            appearance::process_millis,
            preferences::manage_profile,
            dock_apps::bar_menu,
            dock_apps::dock_snapshot,
            dock_apps::app_icon,
            dock_apps::pick_apps,
            dock_apps::import_pins,
            dock_apps::unpin_app,
            dock_apps::reorder_apps,
            dock_apps::activate_app,
            dock_apps::app_menu,
            widgets::widget_layout,
            widgets::change_widgets,
            providers::widget_provider,
            providers::integrations::test_connection,
            providers::integrations::open_widget_link,
            connections::list_connections,
            connections::save_connection,
            connections::remove_connection,
            connections::connect_oauth,
            widget_windows::open_connections,
            providers::media_control,
            productivity::timer_action,
            clipboard::clipboard_item,
            providers::widget_system_action,
            providers::search_weather_city,
            widget_windows::open_gallery,
            widget_windows::open_widget_flyout,
            widget_windows::hide_widget_flyout,
            widget_windows::drop_gallery_widget,
        ])
        .setup(|app| {
            let bar = app
                .get_webview_window("main")
                .expect("configured bar window");
            let preferences = preferences::Preferences::load(&app.path().app_config_dir()?);
            let profile = preferences.lock().clone();
            app.manage(preferences);
            profile.appearance.apply_material(&bar);
            taskbar_recovery::start_watchdog()?;
            let hwnd = bar.hwnd()?;
            appbar::attach(hwnd, profile.appearance)?;
            let dock = dock_apps::DockApps::load(
                &profile.apps,
                app.path().app_cache_dir()?.join("app-icons"),
            );
            let offer_import = dock.offer_import();
            app.manage(dock);
            app.manage(connections::Connections::default());
            app.manage(widgets::WidgetLayout::load(profile.widgets));
            app.manage(providers::Providers::new(
                app.path().app_cache_dir()?.join("providers"),
            )?);
            let handle = app.handle().clone();
            app.manage(productivity::Productivity::open(
                &app.path().app_config_dir()?.join("productivity.sqlite3"),
            )?);
            app.state::<widgets::WidgetLayout>()
                .sync_services(app.handle());
            clipboard::attach(hwnd);
            productivity::watch(app.handle().clone());
            let dock_hwnd = hwnd.0 as isize;
            bar.with_webview(move |view| {
                if let Ok(controller) = view.controller().cast::<ICoreWebView2Controller4>() {
                    let _ = unsafe { controller.SetAllowExternalDrop(false) };
                }
                let hwnd = windows::Win32::Foundation::HWND(dock_hwnd as _);
                if let Err(error) = file_drop::attach(hwnd, handle) {
                    eprintln!("{error}");
                }
            })?;
            let handle = app.handle().clone();
            windows_list::watch(hwnd.0 as isize, move |running| {
                let focused = running
                    .iter()
                    .find(|group| group.focused)
                    .and_then(|group| group.path.file_stem())
                    .map(|name| name.to_string_lossy().into_owned());
                handle
                    .state::<productivity::Productivity>()
                    .foreground(focused);
                handle
                    .state::<dock_apps::DockApps>()
                    .update_running(&handle, running);
            })?;
            if offer_import {
                let _ = open_settings(app.handle().clone());
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            if window.label() == "main" && matches!(event, tauri::WindowEvent::Destroyed) {
                if let Some(state) = window
                    .app_handle()
                    .try_state::<productivity::Productivity>()
                {
                    state.enable_screen_time(false);
                }
                window.app_handle().exit(0);
            }
        })
        .run(tauri::generate_context!())
        .expect("could not start KULABAR");
}
