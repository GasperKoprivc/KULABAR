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

## Phases

- [x] 1 — project setup
- [ ] 2 — acrylic floating bar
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
