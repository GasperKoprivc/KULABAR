mod calendar;
pub(crate) mod controls;
mod gpu;
pub mod integrations;
mod media;
mod spectrum;
mod system;
mod usage;
mod weather;

use crate::widgets::Fields;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    fs,
    path::PathBuf,
    sync::{Arc, Mutex},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tauri::{Manager, State};
use tokio::sync::Mutex as AsyncMutex;

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderValue {
    data: Option<Value>,
    updated: Option<u64>,
    warning: Option<String>,
}

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
enum Key {
    System,
    Weather(i32, i32),
    Air(i32, i32),
    Local(String, String),
    Usage(String, String),
    Remote {
        kind: String,
        fields: String,
        revision: u64,
    },
}

fn timestamp() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

impl Key {
    fn from_request(provider: &str, fields: &Fields) -> Result<Self, String> {
        let coord = |field: &str, max: f64| {
            fields
                .get(field)
                .and_then(Value::as_f64)
                .filter(|value| value.is_finite() && value.abs() <= max)
                .map(|value| (value * 10_000.0).round() as i32)
                .ok_or_else(|| "Set a valid weather location.".to_string())
        };
        match provider {
            "system" => Ok(Self::System),
            "air-quality" => Ok(Self::Air(
                coord("latitude", 90.0)?,
                coord("longitude", 180.0)?,
            )),
            "weather" => Ok(Self::Weather(
                coord("latitude", 90.0)?,
                coord("longitude", 180.0)?,
            )),
            "calendar" => {
                let path = fields
                    .get("path")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .trim();
                if path.len() > 4096 {
                    return Err("The calendar path is too long.".into());
                }
                Ok(Self::Local(provider.into(), path.into()))
            }
            "media" | "spectrum" => Ok(Self::Local(provider.into(), String::new())),
            "ping" => {
                let target = fields
                    .get("target")
                    .and_then(Value::as_str)
                    .unwrap_or("1.1.1.1:443")
                    .trim();
                if target.is_empty() || target.len() > 253 {
                    return Err("Enter a host and port.".into());
                }
                Ok(Self::Local(provider.into(), target.into()))
            }
            "disks" | "processes" | "network" | "battery" | "language" | "downloads" | "recent"
            | "recycle" | "launcher" | "brightness" | "theme" | "audio" | "radios" | "gpu"
            | "temperature" => Ok(Self::Local(provider.into(), String::new())),
            _ => Err("Unknown provider.".into()),
        }
    }

    fn file(&self, dir: &std::path::Path) -> Option<PathBuf> {
        match self {
            Self::Weather(lat, lon) => Some(dir.join(format!("weather-{lat}-{lon}.json"))),
            Self::Air(lat, lon) => Some(dir.join(format!("air-{lat}-{lon}.json"))),
            Self::Remote { kind, fields, .. }
                if matches!(
                    kind.as_str(),
                    "currency"
                        | "crypto"
                        | "crypto-chart"
                        | "github-public"
                        | "hacker-news"
                        | "npm-downloads"
                        | "pypi-downloads"
                ) =>
            {
                use std::hash::{DefaultHasher, Hash, Hasher};
                let mut hash = DefaultHasher::new();
                fields.hash(&mut hash);
                Some(dir.join(format!("public-{kind}-{:016x}.json", hash.finish())))
            }
            Self::System | Self::Local(..) | Self::Usage(..) | Self::Remote { .. } => None,
        }
    }

    fn ttl(&self) -> Duration {
        match self {
            Self::System => Duration::from_millis(2_500),
            Self::Remote { kind, .. } => integrations::interval(kind),
            Self::Usage(..) => Duration::from_secs(300),
            Self::Local(kind, _) if kind == "spectrum" => Duration::from_millis(240),
            Self::Local(kind, _) if kind == "media" => Duration::from_millis(1600),
            Self::Local(kind, _) => Duration::from_secs(match kind.as_str() {
                "network" | "language" | "audio" => 3,
                "processes" | "radios" | "theme" | "gpu" => 6,
                "battery" | "recycle" | "ping" => 15,
                _ => 30,
            }),
            Self::Weather(..) | Self::Air(..) => Duration::from_secs(10 * 60),
        }
    }
}

#[derive(Default)]
struct Entry {
    retry: Option<Instant>,
    value: ProviderValue,
}
type Cache = HashMap<Key, Arc<AsyncMutex<Entry>>>;

pub struct Providers {
    dir: PathBuf,
    client: reqwest::Client,
    cache: Mutex<Cache>,
    system: Arc<Mutex<sysinfo::System>>,
}

fn system_snapshot(system: &mut sysinfo::System) -> Result<Value, &'static str> {
    system.refresh_cpu_usage();
    system.refresh_memory();
    let total = system.total_memory();
    if total == 0 {
        return Err("Memory statistics are unavailable.");
    }
    let used = system.used_memory();
    Ok(json!({
        "cpu": system.global_cpu_usage(), "ram": 100.0 * used as f64 / total as f64,
        "used": used, "total": total, "uptime": sysinfo::System::uptime(),
    }))
}

impl Providers {
    pub fn new(dir: PathBuf) -> Result<Self, reqwest::Error> {
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(10))
            .redirect(reqwest::redirect::Policy::none())
            .user_agent("KULABAR/0.1")
            .build()?;
        let mut system = sysinfo::System::new();
        system.refresh_cpu_usage();
        Ok(Self {
            dir,
            client,
            cache: Mutex::default(),
            system: Arc::new(Mutex::new(system)),
        })
    }

    pub fn client(&self) -> &reqwest::Client {
        &self.client
    }

    async fn query(
        &self,
        key: Key,
        connections: &crate::connections::Connections,
    ) -> ProviderValue {
        let file = key.file(&self.dir);
        let entry = {
            let mut cache = self.cache.lock().unwrap_or_else(|e| e.into_inner());
            if cache.len() > 128 {
                cache.retain(|_, value| Arc::strong_count(value) > 1);
            }
            cache
                .entry(key.clone())
                .or_insert_with(|| {
                    let mut entry = Entry::default();
                    if let Some(value) = file
                        .as_ref()
                        .and_then(|file| fs::read(file).ok())
                        .and_then(|bytes| serde_json::from_slice::<ProviderValue>(&bytes).ok())
                    {
                        let age = timestamp().saturating_sub(value.updated.unwrap_or(0));
                        if value.data.is_some() && age < key.ttl().as_secs() {
                            entry.retry =
                                Some(Instant::now() + key.ttl() - Duration::from_secs(age));
                        }
                        entry.value = value;
                    }
                    Arc::new(AsyncMutex::new(entry))
                })
                .clone()
        };
        let mut entry = entry.lock().await;
        if entry.retry.is_some_and(|retry| retry > Instant::now()) {
            return entry.value.clone();
        }

        let ttl = key.ttl();
        let result = match key {
            Key::Usage(kind, fields) => tauri::async_runtime::spawn_blocking(move || {
                let fields = serde_json::from_str::<Fields>(&fields)
                    .map_err(|_| "Invalid usage settings.")?;
                usage::read(&kind, &fields)
            })
            .await
            .unwrap_or(Err("The usage provider is unavailable.")),
            Key::Remote { kind, fields, .. } => match serde_json::from_str::<Fields>(&fields) {
                Ok(fields) => integrations::read(&self.client, connections, &kind, &fields).await,
                Err(_) => Err("Invalid widget settings."),
            },
            Key::Air(lat, lon) => {
                weather::air(
                    &self.client,
                    f64::from(lat) / 10_000.0,
                    f64::from(lon) / 10_000.0,
                )
                .await
            }
            Key::Weather(lat, lon) => {
                weather::forecast(
                    &self.client,
                    f64::from(lat) / 10_000.0,
                    f64::from(lon) / 10_000.0,
                )
                .await
            }
            Key::Local(kind, argument) => {
                tauri::async_runtime::spawn_blocking(move || match kind.as_str() {
                    "calendar" => calendar::read(&argument),
                    "media" => media::read(),
                    "spectrum" => spectrum::read(),
                    _ => system::read(&kind, &argument),
                })
                .await
                .unwrap_or(Err(system::UNAVAILABLE))
            }
            Key::System => {
                let system = self.system.clone();
                tauri::async_runtime::spawn_blocking(move || {
                    let mut system = system
                        .lock()
                        .map_err(|_| "System statistics are unavailable.")?;
                    system_snapshot(&mut system)
                })
                .await
                .unwrap_or(Err("System statistics are unavailable."))
            }
        };
        let success = result.is_ok();
        match result {
            Ok(data) => {
                entry.value = ProviderValue {
                    data: Some(data),
                    updated: Some(timestamp()),
                    warning: None,
                };
                if let Some(file) = file {
                    let _ = crate::widgets::write_json(&file, &entry.value);
                }
            }
            Err(message) => entry.value.warning = Some(message.into()),
        }
        let retry = if success {
            ttl
        } else {
            ttl.min(Duration::from_secs(30))
        };
        entry.retry = Some(Instant::now() + retry);
        entry.value.clone()
    }
}

#[tauri::command]
pub async fn widget_provider(
    app: tauri::AppHandle,
    state: State<'_, Providers>,
    provider: String,
    fields: Fields,
) -> Result<ProviderValue, String> {
    let immediate = match provider.as_str() {
        "timer-state" => {
            let key = fields
                .get("key")
                .and_then(Value::as_u64)
                .and_then(|key| u32::try_from(key).ok())
                .ok_or("Invalid timer.")?;
            app.state::<crate::widgets::WidgetLayout>().item(key)?;
            let timer = app
                .state::<crate::productivity::Productivity>()
                .timer(key)
                .map_err(str::to_owned)?;
            Some(serde_json::to_value(timer).map_err(|_| "This timer is unavailable.")?)
        }
        "screen-time" => Some(
            app.state::<crate::productivity::Productivity>()
                .screen_time()
                .map_err(str::to_owned)?,
        ),
        "clipboard" => Some(crate::clipboard::snapshot()),
        _ => None,
    };
    if let Some(data) = immediate {
        return Ok(ProviderValue {
            data: Some(data),
            updated: Some(timestamp()),
            warning: None,
        });
    }
    let connections = app.state::<crate::connections::Connections>();
    let key = if provider == "usage" {
        let kind = fields
            .get("kind")
            .and_then(Value::as_str)
            .ok_or("Missing usage provider.")?;
        if !matches!(kind, "ai-codex" | "ai-chatgpt" | "ai-claude" | "ai-gemini") {
            return Err("Unknown usage provider.".into());
        }
        let layout = app.state::<crate::widgets::WidgetLayout>();
        let mut request = match fields
            .get("widgetKey")
            .and_then(Value::as_u64)
            .and_then(|key| u32::try_from(key).ok())
        {
            Some(key) => {
                let widget = layout.item(key)?;
                if widget.id != kind {
                    return Err("The usage widget changed.".into());
                }
                widget.fields
            }
            None => crate::widgets::integration_fields(kind, "")?,
        };
        if kind != "ai-codex" {
            request.remove("allowLocal");
        }
        Key::Usage(
            kind.into(),
            serde_json::to_string(&request).map_err(|_| "Invalid usage settings.")?,
        )
    } else if provider == "integration" {
        let kind = fields
            .get("kind")
            .and_then(Value::as_str)
            .ok_or("Missing widget type.")?;
        let kind = match kind {
            "stripe-chart" => "stripe",
            "shopify-chart" => "shopify",
            "lemon-chart" => "lemon",
            "polar-chart" => "polar",
            "paddle-chart" => "paddle",
            _ => kind,
        };
        integrations::source(kind).ok_or("Unknown integration.")?;
        let serialized =
            serde_json::to_string(&fields).map_err(|_| "Invalid integration settings.")?;
        if serialized.len() > 4096 {
            return Err("Integration settings exceed the size limit.".into());
        }
        let mut fields = fields.clone();
        fields.remove("kind");
        Key::Remote {
            kind: kind.to_owned(),
            fields: serde_json::to_string(&fields).map_err(|_| "Invalid integration settings.")?,
            revision: if integrations::needs_credential(kind) {
                connections.generation()
            } else {
                0
            },
        }
    } else {
        Key::from_request(&provider, &fields)?
    };
    Ok(state.query(key, &connections).await)
}

#[tauri::command]
pub async fn search_weather_city(
    state: State<'_, Providers>,
    query: String,
) -> Result<Vec<weather::Place>, String> {
    weather::geocode(&state.client, &query)
        .await
        .map_err(str::to_owned)
}

#[tauri::command]
pub async fn widget_system_action(
    window: tauri::WebviewWindow,
    state: State<'_, Providers>,
    action: String,
    argument: Option<String>,
    level: Option<u32>,
) -> Result<Value, String> {
    if !matches!(window.label(), "main" | "widget-flyout") {
        return Err("This control belongs on the dock or its flyout.".into());
    }
    let owner = window.hwnd().map_err(|error| error.to_string())?.0 as isize;
    let key = match action.as_str() {
        "volume" | "microphone" => Some("audio"),
        "wifi" | "bluetooth" => Some("radios"),
        "empty-bin" => Some("recycle"),
        "theme" => Some("theme"),
        "brightness" => Some("brightness"),
        _ => None,
    };
    let result = tauri::async_runtime::spawn_blocking(move || {
        if matches!(action.as_str(), "restart" | "shutdown") {
            use tauri_plugin_dialog::{DialogExt, MessageDialogButtons};
            let description = if action == "restart" {
                "Restart Windows?"
            } else {
                "Shut down Windows?"
            };
            let accepted = window
                .dialog()
                .message(description)
                .title("KULABAR")
                .buttons(MessageDialogButtons::OkCancel)
                .parent(&window)
                .blocking_show();
            if !accepted {
                return Ok(Value::Null);
            }
        }
        system::action(
            &action,
            argument.as_deref().unwrap_or_default(),
            level,
            owner,
        )
    })
    .await
    .map_err(|_| system::DENIED.to_string())?
    .map_err(str::to_owned)?;
    if let Some(key) = key {
        let entry = state
            .cache
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&Key::Local(key.into(), String::new()))
            .cloned();
        if let Some(entry) = entry {
            entry.lock().await.retry = None;
        }
    }
    Ok(result)
}

#[tauri::command]
pub async fn media_control(
    window: tauri::WebviewWindow,
    state: State<'_, Providers>,
    action: String,
) -> Result<Value, String> {
    if !matches!(window.label(), "main" | "widget-flyout") {
        return Err("Media controls belong on the dock.".into());
    }
    let result = tauri::async_runtime::spawn_blocking(move || media::control(&action))
        .await
        .map_err(|_| "The media action failed.")?
        .map_err(str::to_owned)?;
    let entry = state
        .cache
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&Key::Local("media".into(), String::new()))
        .cloned();
    if let Some(entry) = entry {
        entry.lock().await.retry = None;
    }
    Ok(result)
}

pub fn open_authorization(address: &str) -> Result<(), &'static str> {
    let url = integrations::browser_url(address)?;
    if url.scheme() != "https" {
        return Err("Authorization must use HTTPS.");
    }
    system::shell_open(std::ffi::OsStr::new(url.as_str()))
}
