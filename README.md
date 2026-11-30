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

## Phases

- [x] 1 — project setup
- [x] 2 — acrylic floating bar
- [ ] 2b — Liquid Glass renderer
- [ ] 3 — pinned and running apps
- [ ] 4a — widget framework and gallery
- [ ] 4b — clocks and weather
- [ ] 4c — system and file widgets
- [ ] 4d — media and productivity
- [ ] 4e — connections
- [ ] 4f — AI widgets and catalog completion
- [ ] 5 — customization
- [ ] 6 — startup
- [ ] 7 — release

Design references are in [docs/reference](docs/reference). The MIT license applies to the source code.
