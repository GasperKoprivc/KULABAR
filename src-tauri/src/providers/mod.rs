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
use tauri::State;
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
            _ => Err("Unknown provider.".into()),
        }
    }

    fn file(&self, dir: &std::path::Path) -> Option<PathBuf> {
        match self {
            Self::Weather(lat, lon) => Some(dir.join(format!("weather-{lat}-{lon}.json"))),
            Self::Air(lat, lon) => Some(dir.join(format!("air-{lat}-{lon}.json"))),
            Self::System => None,
        }
    }

    fn ttl(&self) -> Duration {
        match self {
            Self::System => Duration::from_millis(2_500),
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

    async fn query(&self, key: Key) -> ProviderValue {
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

        let result = match key {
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
            key.ttl()
        } else {
            key.ttl().min(Duration::from_secs(30))
        };
        entry.retry = Some(Instant::now() + retry);
        entry.value.clone()
    }
}

#[tauri::command]
pub async fn widget_provider(
    state: State<'_, Providers>,
    provider: String,
    fields: Fields,
) -> Result<ProviderValue, String> {
    Ok(state.query(Key::from_request(&provider, &fields)?).await)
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
