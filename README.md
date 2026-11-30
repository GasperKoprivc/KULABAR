# KULABAR

A floating Windows 11 taskbar built with Tauri, Rust, React, and TypeScript.

## Build on Windows 11 x64

Install Node.js 24, Rust stable with the MSVC toolchain, Visual Studio Build Tools with Desktop development with C++, and WebView2 Runtime.

```powershell
npm ci
npm run lint
npm run tauri build
```

The release executable is in `src-tauri/target/release/`. Installers are in `src-tauri/target/release/bundle/`.

## Try the dock

1. Start `kulabar.exe`. The dock appears above the bottom edge and Windows switches its taskbar to auto-hide.
2. Maximize a window. Its bottom edge should stop above the dock.
3. Start `kulabar.exe` again to open KULABAR Settings. Use **Quit and restore taskbar** there to exit.
4. To exercise crash recovery, end the main dock process. Its independent watchdog restores the previous Windows taskbar state and removes the dock's reservation.
5. For manual recovery, run `.\kulabar.exe --restore-taskbar` from PowerShell. If the dock is running, it closes first so it cannot reapply auto-hide.

The dock uses acrylic in this phase. Per-monitor DPI changes and Explorer's `TaskbarCreated` broadcast trigger repositioning and registration.

## Apps on the dock

- Use **Pin an app** in the dock's right-click menu or **Add apps** in Settings. You can also drag `.exe` or `.lnk` files onto the dock.
- On first run, KULABAR offers to import Windows taskbar shortcuts when it finds any. File Explorer is pinned by default.
- Click an icon to launch, focus, restore, or minimize its window. Middle-click asks Windows to launch it again. Some apps decide to reuse an existing instance.
- A dot marks a running app. A longer mark shows the focused app, and a count shows how many windows share that icon. Use the right-click menu to select or close a window, or to pin or unpin an app.
- Drag pinned icons within their group to change their saved order. Unpinned running groups can be reordered for the current session.
- Pins and their order are saved in the dock profile. Cached icons are stored separately.

## Widgets

Open the gallery with the grid button. Search by name or category, then click a preview or drag it on to the dock. Open **Edit dock** from the dock's right-click menu or **Edit on the dock** from Settings. While editing, the minus removes the widget and the grip reorders it. Focus the grip and use Left or Right to reorder from the keyboard. The gear opens the selected widget's settings and sizes.

The layout and per-widget settings are saved alongside the pinned-app configuration. Widget detail views open towards the center of the screen.

## Customize the dock

- Open **Settings** from the dock's right-click menu or chevron. Starting KULABAR again opens the same settings window.
- **Appearance** controls the dock's position, alignment, margin, height, icon size, radius, opacity, accent, and theme. Changes apply to the dock as you adjust them.
- **Glass** provides four material presets, individual controls, and a live sample over a test backdrop. The performance readout reports the preview refresh rate and KULABAR's native-process CPU usage. The desktop uses Lite acrylic. High and Balanced are available in the sample and require the Phase 2b capture renderer on the desktop.
- **Dock layout** opens the gallery and lets you reorder by dragging or using the arrow keys on a row's grip. Resize, configure, or remove widgets there.
- **Backup & reset** exports or imports a versioned JSON profile and can restore default appearance, layout, and pins. Profiles are written atomically to `%APPDATA%\com.gasperkoprivc.kulabar\profile.json`. Older `settings.json` and `widgets.json` are read on first use. Account secrets stay in Windows Credential Manager. Backup files omit URLs carrying credentials, query strings or fragments, along with timer and screen-time history.

### Clock and weather widgets

World clocks use IANA time zone names such as `Europe/Ljubljana`. Choose a 12-hour or 24-hour clock per widget. Weather settings can search by city or accept coordinates directly. Forecast and air quality readings are cached for 10 minutes and a warning appears when the app falls back to the last saved reading. The moon tile estimates the phase locally.

### System and file widgets

System widgets use Windows counters and Shell data. Available controls depend on the installed hardware and Windows permissions. Wi-Fi and Bluetooth use the Windows radio API, while airplane mode, hotspot, output device selection and safe eject open the corresponding Windows controls. GPU monitoring uses NVML when available and falls back to Windows performance counters. CPU temperature requires LibreHardwareMonitor. The experimental tray is omitted.

### Media and productivity

KULABAR reads media sessions exposed to Windows by your player. The audio visualizer samples the current output with WASAPI loopback only while it has an active subscriber. Timers store absolute deadlines in a local SQLite database and display a completed state independently of toast delivery. Screen time tracks foreground apps when its widget is on the bar and lives in the same local database.

For the calendar widgets, enter the local path to an `.ics` file. Recurrences use RRULE and EXDATE. Clipboard history requires explicit opt-in in its widget settings and is cleared at app exit. It honors Windows clipboard exclusions and does not read the clipboard while disabled.

### Connections

Open **Settings → Connections** to save or remove a key and test a provider. For some services, select a widget and enter its project, site or account reference before testing. Use read-only access for analytics and revenue providers. Keys and OAuth tokens are kept in Windows Credential Manager. Public data can be cached on disk. Authenticated widget readings are cached in memory.

Google supports a desktop OAuth client. Enable the Calendar and Analytics Data APIs for the services you use. Google refresh tokens for an external OAuth app in Testing can expire after seven days. For Gmail unread counts, use your Gmail address and an app password. For Microsoft, register a public desktop application with the redirect `http://localhost/oauth` and delegated read access for mail, calendar and To Do. Both browser sign-in flows use PKCE and a local loopback callback.

Stock prices show the latest available daily close. Revenue widgets compare two 30-day windows in the selected currency. If a service returns more orders than the widget reads per refresh, the widget labels its total as partial.

### Catalog and AI usage

The gallery contains 136 widgets across 13 categories. The Rust registry test requires at least 120 unique widgets and checks preview coverage, allowed sizes and integration routing. See [AI usage widget behavior](docs/ai-usage.md) for the supported data sources and manual modes.

Codex App Server access is opt-in per widget. The other subscription usage meters accept manually entered values. Instagram, TikTok and X use their official APIs and require a user token with the relevant account permissions. OpenRouter credit balance requires a management key.

## Phases

- [x] 1 — project setup
- [x] 2 — acrylic floating bar
- [ ] 2b — Liquid Glass renderer
- [x] 3 — pinned and running apps
- [x] 4a — widget framework and gallery
- [x] 4b — clocks and weather
- [x] 4c — system and file widgets
- [x] 4d — media and productivity
- [x] 4e — connections
- [x] 4f — AI widgets and catalog completion
- [x] 5 — customization with Lite acrylic and Glass quality previews
- [ ] 6 — startup
- [ ] 7 — release

Design references are in [docs/reference](docs/reference). The MIT license applies to the source code.
