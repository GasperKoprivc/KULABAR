mod appbar;
mod taskbar_recovery;

use tauri::{Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

fn settings(app: &tauri::AppHandle) -> tauri::Result<()> {
    let window = match app.get_webview_window("settings") {
        Some(window) => window,
        None => WebviewWindowBuilder::new(
            app,
            "settings",
            WebviewUrl::App("index.html?view=settings".into()),
        )
        .title("KULABAR Settings")
        .inner_size(480.0, 340.0)
        .min_inner_size(360.0, 250.0)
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
    app.run_on_main_thread(move || {
        if let Err(error) = settings(&ui) {
            eprintln!("{error}");
        }
    })
    .map_err(|error| error.to_string())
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
                }
            }
        })
        .map_err(|error| error.to_string())
}

#[tauri::command]
fn quit(app: tauri::AppHandle) {
    app.exit(0);
}

pub fn run() {
    let mut args = std::env::args().skip(1);
    let maintenance = match args.next().as_deref() {
        Some("--restore-taskbar") => Some(taskbar_recovery::restore_now()),
        Some("--taskbar-watchdog") => {
            let result = args
                .next()
                .and_then(|arg| arg.parse().ok())
                .ok_or_else(|| std::io::Error::other("missing watchdog parent PID"))
                .map_err(Into::into)
                .and_then(taskbar_recovery::watch);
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
        .invoke_handler(tauri::generate_handler![size_bar, open_settings, quit])
        .setup(|app| {
            let bar = app
                .get_webview_window("main")
                .expect("configured bar window");
            let _ = window_vibrancy::apply_acrylic(&bar, Some((25, 35, 48, 170)));
            taskbar_recovery::start_watchdog()?;
            appbar::attach(bar.hwnd()?)?;
            Ok(())
        })
        .on_window_event(|window, event| {
            if window.label() == "main" && matches!(event, tauri::WindowEvent::Destroyed) {
                window.app_handle().exit(0);
            }
        })
        .run(tauri::generate_context!())
        .expect("could not start KULABAR");
}
