# Project: <repo-name>: customizable floating taskbar for Windows 11 (Lumabar-style)

## Goal
Build a desktop app that replaces the native Windows 11 taskbar with a floating,
rounded, real Liquid Glass dock-style bar that looks like docs/reference/taskbar.png:
pinned apps, running apps with an indicator dot, grouped icons, widgets (next calendar
event, weather, clock/date, ...), and a chevron button. On top of that, a HUGE widget
system modeled after docs/reference/widget-gallery-*.png. The user can customize
everything from a settings UI.

## Stack
- Tauri 2 (Rust backend) + React + TypeScript + Vite. Target: Windows 11 x64 only.
- Rust crates: `windows` (Win32: AppBar, EnumWindows, SetWinEventHook, icons, capture),
  `window-vibrancy` (acrylic, used by the Lite quality tier), `tauri-plugin-autostart`,
  `tauri-plugin-single-instance`, `keyring` (secrets), `sysinfo` (system stats),
  `rusqlite` (local data such as screen time).
- Config: JSON file in the app config dir, with a version field, validation and
  safe defaults.

## Non-negotiable rules
1. Always verify with a RELEASE build (`npm run tauri build`), not only dev mode.
   The end result is a real installed/portable app that starts on double click.
2. The native taskbar must ALWAYS be restored when the app exits: normal quit,
   crash, panic, killed process. Add a `--restore-taskbar` CLI flag as an
   emergency fix.
3. Single instance: launching the app again must not start a second bar; it opens
   the settings window instead.
4. No admin rights required.
5. Idle CPU < 1% (< 2% with Liquid Glass on a static desktop). Use Win32 event hooks
   instead of polling where possible.
6. Modular code: src-tauri/src/{appbar,windows_list,icons,config,autostart,capture}.rs,
   src-tauri/src/providers/, frontend in src/{components,glass,widgets,settings}.

## Git workflow
- GitHub repo: <user>/<repo-name> (create with `gh repo create` if missing).
- One branch per phase: `phase/<n>-<name>`. Commit small and often using
  Conventional Commits (feat:, fix:, chore:).
- A phase is DONE only when: release build passes -> README checklist updated ->
  branch pushed -> merged into `main` -> `main` pushed.
- Never commit secrets, node_modules/ or target/.
- After each phase print a 5-line summary: what works, what is missing, how I test it.

## Visual language: Liquid Glass (bar, tiles, flyouts, gallery, settings)
NOT just blur. Implement a real Apple-style liquid glass look on Windows:
- The bar is one large glass slab; widgets are smaller, subtler glass tiles inside
  it; flyouts/popovers are glass too.
- Shader features: rounded-rect/squircle SDF with a convex bevel profile; refraction
  (backdrop sampled at an offset along the bevel normal, strongest near edges);
  configurable backdrop blur; slight chromatic dispersion at edges; saturation and
  brightness lift; directional specular rim highlight (top-left) with fresnel
  falloff; soft inner shadow on the opposite edge; 1px gradient border; optional
  1-2% grain; tint color.
- Adaptive foreground: measure backdrop luminance behind each tile and switch
  text/icon color for contrast.
- Motion: spring animations (add/remove/resize, hover lift, press squish,
  iOS-style jiggle in edit mode).
- Quality tiers: High (full refraction + dispersion), Balanced (half-res backdrop,
  no dispersion), Lite (window-vibrancy acrylic + CSS gradients, no capture).
  Auto-pick by measured frame time, user can override.
- Performance: idle < 2% CPU on a static desktop; render only when backdrop or
  content changed; cap at 30/60 fps; pause capture when the bar is hidden or a
  fullscreen app/game is active (SHQueryUserNotificationState).

## Widget system
- Goal: a HUGE catalog, at least 120 widgets (more than Lumabar's ~87).
- Manifest per widget: id, name, category, sizes (1x1, 2x1, 3x1, 4x1), tier
  (T1 local/no auth, T2 API key/OAuth, T3 experimental), configSchema (generates
  the settings form), providers, refresh policy, compact view (in the bar) and
  optional flyout view (opens on click).
- Data providers live in Rust with a shared cache and subscriptions (no duplicate
  polling), exposed to React via a `useProvider()` hook. On failure show the last
  good value + a small warning glyph. Never crash the bar.
- Secrets (tokens, API keys) ONLY in Windows Credential Manager (`keyring` crate).
  Never in config JSON or exports. OAuth via loopback redirect + PKCE.
- Every widget has: a live preview in the gallery, provider unit tests with
  recorded fixtures, and empty / offline / error states.
- A registry test asserts the catalog has >= 120 widgets before phase 4f is done.

## Widget catalog (build by tiers; T3 = experimental, may break)
CLOCKS: digital, flip clock, segment clock, analog classic / dark / minimal,
  world clock (city list), world clocks (round dials), world time (city + offset),
  day number, date, today (date+time+weather), clock & weather tile
PRODUCTIVITY: calendar 7 days, next event (ICS T1, Google/Outlook T2), today agenda,
  focus/pomodoro, timer, stopwatch, screen time (per app, local SQLite), to-do
  (local T1, Todoist/MS To Do T2), quick notes, countdown, habit streak,
  month/day/year progress (dot grids), clipboard history, calculator, unit converter
SYSTEM: system stats (CPU+RAM rings), CPU, RAM, GPU (usage/VRAM/temp), disk usage,
  temperature (CPU/GPU, T3), network speed (sparkline), ping, battery (number /
  ring / time left), tray (T3), language/keyboard layout, quick toggles (Wi-Fi,
  Bluetooth, airplane, hotspot), brightness slider, volume slider + output switch,
  mic mute, theme toggle (light/dark), uptime, power menu, show desktop,
  top CPU processes, top RAM processes
APPS & FILES: pinned apps, running apps, app group/folder, recently opened files,
  folder shortcuts, downloads (recent), recycle bin (count + empty), drives
  (with eject), start/launcher grid, search
MEDIA & AUDIO: now playing tile, now playing bar (progress + controls), audio
  output, audio visualizer, compact media controls
AI: Claude / ChatGPT / Codex / Gemini usage bars (session + weekly) (T3),
  AI launcher (opens web app), API credit balance (only with an official endpoint, T2)
ANALYTICS: Plausible, Dub, Umami, Google Analytics 4, PostHog (value + delta + sparkline)
DEVELOPER: GitHub activity grid + streak, GitHub overview (unread/PRs/stars),
  GitHub notifications, GitHub Actions status, Linear, Supabase,
  Vercel/Netlify/Cloudflare deploy status, Sentry, uptime monitor, Docker
  containers, LeetCode solved, WakaTime, npm/PyPI downloads
SOCIAL: YouTube channel stats, Twitch live status, Instagram / TikTok / X
  followers (T3, only via official APIs with the user's own token, else "coming soon")
STOCKS & FINANCE: stocks watchlist, single stock + sparkline, crypto (public APIs),
  currency rates (Frankfurter/ECB), portfolio total (manual entries), revenue
  charts: Stripe, Shopify, Lemon Squeezy, Polar, Paddle (read-only API keys)
WEATHER: weather status card, today & forecast, compact, hourly, air quality,
  UV index, sunrise/sunset, wind, moon phase (all Open-Meteo, no key)
ONLINE & MAIL: Gmail unread, Outlook unread, RSS headlines, Hacker News top,
  internet status, public IP / VPN status, bookmarks launcher


Phase 1: project setup.
- Create a Tauri 2 + React + TypeScript + Vite project in this folder.
- git init, .gitignore, MIT LICENSE, README.md (with a phase checklist),
  AGENTS.md (content from Phase 0), docs/reference/ with all the reference
  screenshots I attached (taskbar.png, widget-gallery-1..4.png).
- Create the GitHub repo and push `main`.
- Add .github/workflows/ci.yml: on push and PR, run on windows-latest:
  npm ci, lint, `npm run tauri build`.
- Hello-world window is enough.
Acceptance: `npm run tauri build` works locally and CI is green.
Then follow the git workflow from AGENTS.md.

Phase 2: the floating bar window.
- Frameless, transparent, always-on-top window without a taskbar entry,
  placed bottom-center on the primary monitor, 8px margin from the screen edge,
  rounded corners (20px), temporary acrylic blur via window-vibrancy (Phase 2b
  replaces it with the Liquid Glass renderer; acrylic stays as the Lite tier),
  subtle 1px border. Width fits its content. Look at docs/reference/taskbar.png.
- Reserve screen space with SHAppBarMessage (ABM_NEW, ABM_QUERYPOS, ABM_SETPOS)
  so maximized windows do not go under the bar.
- Put the native taskbar into auto-hide (ABM_SETSTATE), remember the previous
  state and restore it on quit, panic hook, and the `--restore-taskbar` flag.
- Per-monitor DPI awareness. Handle WM_DISPLAYCHANGE and the "TaskbarCreated"
  message (explorer.exe restart) by re-registering the bar.
- Placeholder content is fine (a few dummy icons and a clock).
Acceptance: the bar looks close to the reference, maximized windows stop above it,
the native taskbar comes back after closing or killing the app.

Phase 2b: real Liquid Glass renderer.
This is the riskiest part: START WITH A SPIKE, measure, then decide.
1. Backdrop capture (Rust): DXGI Desktop Duplication of the monitor under the bar
   (fallback: Windows.Graphics.Capture), cropped to the bar rect + ~64px padding so
   refraction can sample outside the edges. Copy only dirty rects that intersect
   that area. Exclude our own windows from the capture with
   SetWindowDisplayAffinity(WDA_EXCLUDEFROMCAPTURE) (required for High/Balanced,
   otherwise the glass captures itself; Lite mode has no capture and keeps the bar
   visible in screenshots). Handle DXGI_ERROR_ACCESS_LOST (UAC prompt, lock screen,
   resolution change) by re-creating the duplication.
2. Delivery + render: preferred = WebView2 shared buffer -> WebGL2 canvas behind
   the DOM in the same Tauri window. Fallback = a separate native window that renders
   the glass with wgpu/D3D11 + DirectComposition behind a transparent webview window,
   kept in sync. Build the spike for the preferred option first, measure fps / CPU /
   GPU, and write the decision into docs/adr-liquid-glass.md.
3. Shader: implement everything in "Visual language" from AGENTS.md. Expose all
   parameters (refraction strength, bevel width, blur radius, dispersion,
   saturation, specular intensity, tint, grain, corner radius) as a typed
   `GlassStyle` object that the settings UI will control later. Build a reusable
   `<Glass>` React component (variants: slab, tile, flyout).
4. Quality tiers with auto-fallback to Lite (window-vibrancy acrylic) when capture
   fails or frame time is too high. Pause when the bar is hidden or a fullscreen
   app/game is active.
Acceptance: moving a bright, colorful window behind the bar visibly bends and blurs
it through the glass edges; idle CPU < 2% on a static desktop; all three tiers work.

Phase 3: apps on the bar.
- Pinned apps: add via file picker or drag & drop (.exe / .lnk). On first run,
  offer to import the current Windows pinned apps from
  %AppData%\Microsoft\Internet Explorer\Quick Launch\User Pinned\TaskBar.
- Extract icons natively (SHGetFileInfo / ExtractIconEx), convert to PNG, cache them.
- Detect running apps: top-level visible windows, without WS_EX_TOOLWINDOW,
  skip cloaked windows (DWM). Group windows by exe. Live updates through
  SetWinEventHook (create, destroy, focus, title change), no polling.
- Indicator dot under the icon: small = running, longer/brighter = focused.
- Click: launch if not running, otherwise focus / restore / minimize toggle.
  Middle click: new instance. Right click: menu (close window, unpin, pin).
  Drag to reorder. Tooltip with the window title on hover.
Acceptance: it behaves like a normal taskbar for everyday apps (Chrome, VS Code, Explorer).

Phase 4a: widget framework, gallery and edit mode (see "Widget system" in AGENTS.md).
- Registry + manifest + provider architecture + `useProvider()` hook.
- Wrap the Phase 3 pinned apps and running apps sections as registry widgets too.
- Widget gallery window like docs/reference/widget-gallery-*.png: left sidebar with
  categories and icons, search field, header "All Widgets · N widgets · M in bar",
  grid of LIVE previews with the name below, grouped by category. Click or drag a
  preview to add it to the bar.
- Edit mode on the bar: red minus badge on each widget to remove it, drag to reorder,
  resize between the manifest's allowed sizes, iOS-style jiggle, spring animations.
- Clicking a widget opens a glass flyout when its manifest defines one.
- Per-widget settings panel generated from configSchema.
- Implement 3 widgets end-to-end to prove the architecture: digital clock,
  system stats (CPU/RAM rings), weather status card.
Acceptance: gallery + edit mode feel like the reference; add/remove/reorder persists.

Phase 4b: CLOCKS, WEATHER and the date/progress widgets from the catalog (all T1).
- Clocks: flip, segment, analog (classic / dark / minimal), world clock list, world
  clocks dials, world time, day number, date, today, clock & weather tile.
  Use IANA time zones; smooth animations; respect 12h/24h.
- Month / day / year progress dot grids.
- Weather: Open-Meteo forecast + air quality + geocoding. Widgets: status card with
  condition-based gradient, today & forecast, compact, hourly, air quality, UV,
  sunrise/sunset, wind, moon phase. Location: manual city search or Windows
  location (optional). Cache 10-15 min, offline fallback.
Acceptance: every widget from these categories is in the gallery, looks like the
references and works offline with stale data.

Phase 4c: SYSTEM and APPS & FILES widgets (all T1 except where marked).
Implementation hints:
- CPU/RAM/disk/processes/uptime: `sysinfo` crate. GPU: NVML (`nvml-wrapper`) with a
  fallback to PDH counters. Temperature = T3 (optional LibreHardwareMonitor integration,
  show "unavailable" gracefully).
- Network speed: GetIfTable2 deltas. Ping: ICMP or TCP connect to a configurable host.
- Battery: GetSystemPowerStatus. Language: GetKeyboardLayout of the foreground thread.
- Quick toggles: Wi-Fi/Bluetooth/airplane via WinRT Windows.Devices.Radios.
- Brightness: DDC/CI (dxva2) for external monitors, WMI for laptop panels.
- Volume/mic/output device: Core Audio (IAudioEndpointVolume).
- Theme toggle: registry AppsUseLightTheme/SystemUsesLightTheme + WM_SETTINGCHANGE.
- Recycle bin: SHQueryRecycleBinW / SHEmptyRecycleBinW. Recent files:
  %AppData%\Microsoft\Windows\Recent. Drives with safe eject.
- Power menu with confirmation for restart/shutdown.
- Tray widget: time-boxed spike, ship as T3 only if it works reliably.
Acceptance: all listed widgets work in a release build, with flyouts where useful
(e.g. quick toggles panel, volume + device list, top processes list).

Phase 4d: MEDIA & AUDIO and PRODUCTIVITY widgets.
- Now playing: GlobalSystemMediaTransportControlsSessionManager (WinRT): title,
  artist, thumbnail, progress, play/pause/next/prev, works with Spotify and browsers.
  Audio visualizer: WASAPI loopback + FFT.
- Focus/pomodoro (cycles like "1/4"), timer, stopwatch: store absolute end times so
  they survive app restarts; toast notification when done.
- Screen time: SetWinEventHook foreground tracking -> local SQLite, per-app totals,
  tiny bar chart. Data stays local.
- Calendar: ICS parsing incl. recurring events (RRULE), 7-day strip, next event with
  "in 1h 25m", today agenda. Google/Outlook calendars come in phase 4e.
- To-do (local), quick notes, countdown, habit streak, calculator, unit converter.
- Clipboard history: OFF by default, in-memory only unless enabled, max N items,
  respect the "ExcludeClipboardContentFromMonitorProcessing" clipboard format so
  password managers are ignored.
Acceptance: widgets survive restarts; timers are correct after sleep/wake.

Phase 4e: integrations framework + T2 widgets.
- Settings > Connections page: add/remove tokens and OAuth accounts, test connection,
  per-provider rate limit + backoff + cache. Secrets only in Credential Manager.
- OAuth: loopback redirect + PKCE. Note: Google OAuth in "Testing" mode expires
  refresh tokens after ~7 days, so for Gmail also offer IMAP + app password as the
  simpler main path (unread count only).
- No-key first: crypto (public APIs), currency (Frankfurter/ECB), Hacker News, RSS,
  public IP / internet status, GitHub public stats by username.
- Token-based: GitHub (fine-grained PAT, GraphQL contribution grid, notifications,
  Actions status), Linear, Supabase, Vercel/Netlify/Cloudflare, Sentry, uptime monitor,
  Plausible, Umami, Dub, GA4, PostHog, Stripe / Shopify / Lemon Squeezy / Polar /
  Paddle revenue (restricted read-only keys, value + delta + sparkline),
  YouTube Data API, Twitch, stocks (user-provided key for a provider with a free tier),
  Gmail/Outlook unread, Google/Outlook calendar, Todoist / MS To Do.
- Instagram / TikTok / X: only through official APIs with the user's own token;
  if that is not possible, list them in the gallery as "coming soon". No scraping.
Acceptance: each widget shows a clear "connect" state, works with real tokens,
and never leaks secrets into config, logs or exports.

Phase 4f: AI widgets and catalog completion.
- AI usage widgets (Claude / ChatGPT / Codex / Gemini: session + weekly bars) are T3.
  Investigate which endpoints or local data the official apps/CLIs use for their usage
  display. Put each provider behind a `UsageProvider` interface in its own file, so a
  breaking change only disables that one widget ("unsupported/changed" state).
  Credentials: only with explicit opt-in or a token the user pastes, stored in
  Credential Manager, never sent anywhere except the provider's own endpoint.
  If no stable way exists for a provider, ship a manual-% widget instead.
- AI launcher widget (opens the web app) and API credit balance (only where an
  official endpoint exists).
- Finish the remaining catalog items, run the registry test (>= 120 widgets), make
  sure every widget has gallery preview + empty/offline/error states.
Acceptance: registry test passes, gallery shows all widgets by category with search.

Phase 5: settings window and customization.
- Separate settings window, opened from the bar's right-click menu and when the
  app is launched a second time.
- Edit mode (from 4a) is also reachable from settings: drag & drop reorder,
  add/remove items, widget gallery, resize widgets.
- Appearance: bar height, icon size, corner radius, opacity, accent color,
  light/dark/auto, position (top/bottom), alignment (left/center/right), margin.
  Live preview while changing.
- Appearance > Glass page: live sliders for every GlassStyle parameter (refraction
  strength, bevel width, blur radius, dispersion, saturation, specular intensity,
  tint, grain, corner radius), presets (Clear, Frosted, Tinted dark, Apple-like),
  quality tier selector, and a small performance readout (fps, capture time, CPU).
- Connections page (from 4e) and per-widget settings (from 4a).
- Export / import config as JSON (secrets are never exported), reset to defaults.
- Config changes apply instantly and are saved atomically (write temp file, rename).
Acceptance: I can rebuild the look of the reference screenshots only from the settings UI.

Phase 6: startup behavior.
- tauri-plugin-autostart (HKCU Run key, no admin). Toggle in settings, enabled by
  default after the first run. When started with `--autostart`, show only the bar
  (no settings window) and wait until explorer.exe is running.
- Double click on the exe / installed shortcut starts the bar. If it is already
  running, open the settings window (single-instance plugin).
- Global hotkey (configurable, default Ctrl+Alt+T) to show/hide the bar.
- Bar context menu: Settings, Restore Windows taskbar, Quit.
Acceptance: after a real Windows restart the bar appears on its own, and a second
double click opens settings instead of a second bar.

Phase 7: release.
- .github/workflows/release.yml: on tag `v*`, run on windows-latest with
  tauri-apps/tauri-action. Publish to GitHub Releases: the NSIS installer (.exe),
  plus a portable .zip with the release exe. Auto-generate release notes.
- Set app name, icon, version and identifier in tauri.conf.json.
- README: screenshots, features (Liquid Glass, 120+ widgets), install steps,
  uninstall, known limitations (unsigned exe -> SmartScreen, system tray support is
  experimental, the bar is hidden from screenshots/screen recordings in High and
  Balanced quality because of capture exclusion, some widgets need your own API
  tokens), and the `--restore-taskbar` emergency flag.
- Create tag v0.1.0 and push it.
Acceptance: I can download the installer from GitHub Releases, install it, and it
runs on double click and at Windows startup.
