use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::{
    collections::{HashMap, HashSet},
    fs, io,
    path::Path,
    sync::{Mutex, OnceLock},
};
use tauri::{AppHandle, Emitter, Manager, State};

pub type Fields = Map<String, Value>;

#[derive(Deserialize)]
struct Manifest {
    id: String,
    sizes: Vec<u8>,
    fields: HashMap<String, Field>,
}

#[derive(Deserialize)]
struct Field {
    kind: String,
    initial: Value,
    min: Option<f64>,
    max: Option<f64>,
    options: Option<Vec<String>>,
}

fn manifest(id: &str) -> Result<&'static Manifest, String> {
    static REGISTRY: OnceLock<Vec<Manifest>> = OnceLock::new();
    REGISTRY
        .get_or_init(|| {
            serde_json::from_str(include_str!("../../src/widgets/catalog.json"))
                .expect("valid widget catalog")
        })
        .iter()
        .find(|item| item.id == id)
        .ok_or_else(|| "Unknown widget.".into())
}

#[derive(Clone, Deserialize, Serialize)]
pub struct Widget {
    pub key: u32,
    pub id: String,
    pub size: u8,
    pub fields: Fields,
}

#[derive(Clone, Deserialize, Serialize)]
pub struct Layout {
    version: u32,
    next: u32,
    items: Vec<Widget>,
}

impl Default for Layout {
    fn default() -> Self {
        let items = ["pinned-apps", "running-apps", "clock"]
            .into_iter()
            .enumerate()
            .filter_map(|(i, id)| create(id, i as u32 + 1).ok())
            .collect();
        Self {
            version: 1,
            next: 4,
            items,
        }
    }
}

#[derive(Clone, Serialize)]
pub struct LayoutSnapshot {
    revision: u64,
    editing: bool,
    items: Vec<Widget>,
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum WidgetChange {
    Edit {
        editing: bool,
    },
    Add {
        id: String,
        before: Option<u32>,
    },
    Remove {
        key: u32,
    },
    Move {
        key: u32,
        before: Option<u32>,
    },
    Resize {
        key: u32,
        size: u8,
    },
    Configure {
        key: u32,
        fields: Fields,
        size: Option<u8>,
    },
}

struct Saved {
    layout: Layout,
    revision: u64,
    editing: bool,
}

impl Saved {
    fn snapshot(&self) -> LayoutSnapshot {
        LayoutSnapshot {
            revision: self.revision,
            editing: self.editing,
            items: self.layout.items.clone(),
        }
    }
}

pub struct WidgetLayout {
    data: Mutex<Saved>,
}

fn is_apps(id: &str) -> bool {
    matches!(id, "pinned-apps" | "running-apps")
}

fn normalized(item: &Manifest, fields: &Fields) -> Fields {
    item.fields
        .iter()
        .map(|(name, field)| {
            let valid = fields.get(name).filter(|value| match field.kind.as_str() {
                "number" => value.as_f64().is_some_and(|v| {
                    v.is_finite()
                        && v >= field.min.unwrap_or(f64::MIN)
                        && v <= field.max.unwrap_or(f64::MAX)
                }),
                "boolean" => value.is_boolean(),
                "select" => value.as_str().is_some_and(|v| {
                    field
                        .options
                        .as_ref()
                        .is_some_and(|opts| opts.iter().any(|o| o == v))
                }),
                "text" | "textarea" => value.as_str().is_some_and(|v| v.len() <= 32_768),
                _ => false,
            });
            (name.clone(), valid.unwrap_or(&field.initial).clone())
        })
        .collect()
}

fn create(id: &str, key: u32) -> Result<Widget, String> {
    let item = manifest(id)?;
    Ok(Widget {
        key,
        id: id.into(),
        size: item.sizes[0],
        fields: normalized(item, &Fields::new()),
    })
}

pub fn integration_fields(id: &str, reference: &str) -> Result<Fields, String> {
    let manifest = manifest(id)?;
    let mut settings = Fields::new();
    if !reference.trim().is_empty() && manifest.fields.contains_key("reference") {
        settings.insert("reference".into(), Value::String(reference.trim().into()));
    }
    Ok(normalized(manifest, &settings))
}

pub fn write_json(path: &Path, value: &impl Serialize) -> io::Result<()> {
    fs::create_dir_all(
        path.parent()
            .ok_or_else(|| io::Error::other("missing config directory"))?,
    )?;
    let temp = path.with_extension("tmp");
    let mut file = fs::File::create(&temp)?;
    serde_json::to_writer_pretty(&mut file, value)?;
    file.sync_all()?;
    drop(file);
    fs::rename(temp, path)
}

impl Layout {
    pub fn load(path: &Path) -> Self {
        fs::read(path)
            .ok()
            .and_then(|json| serde_json::from_slice::<Self>(&json).ok())
            .and_then(|mut layout| layout.validate().ok().map(|()| layout))
            .unwrap_or_default()
    }

    pub fn validate(&mut self) -> Result<(), String> {
        if self.version != 1 || self.items.len() > 48 || self.next >= u32::MAX - 48 {
            return Err("Invalid widget layout.".into());
        }
        let mut keys = HashSet::new();
        let mut groups = HashSet::new();
        for widget in &mut self.items {
            let item = manifest(&widget.id)?;
            if widget.key == 0
                || widget.key >= u32::MAX - 49
                || !keys.insert(widget.key)
                || (is_apps(&widget.id) && !groups.insert(widget.id.clone()))
                || !item.sizes.contains(&widget.size)
            {
                return Err("Invalid widget identifier or size.".into());
            }
            widget.fields = normalized(item, &widget.fields);
        }
        self.next = self.next.max(keys.into_iter().max().unwrap_or(0) + 1);
        Ok(())
    }

    pub fn keys(&self) -> Vec<u32> {
        self.items.iter().map(|item| item.key).collect()
    }

    pub fn next(&self) -> u32 {
        self.next
    }

    pub fn rekey(&mut self, start: u32) -> Result<(), String> {
        self.next = start
            .checked_add(self.items.len() as u32)
            .ok_or("No more widget IDs are available.")?;
        for (index, item) in self.items.iter_mut().enumerate() {
            item.key = start + index as u32;
        }
        self.validate()
    }

    pub fn strip_private_urls(&mut self) {
        for item in &mut self.items {
            for field in item.fields.values_mut() {
                let Some(url) = field
                    .as_str()
                    .and_then(|value| tauri::Url::parse(value).ok())
                else {
                    continue;
                };
                if matches!(url.scheme(), "http" | "https")
                    && (!url.username().is_empty()
                        || url.password().is_some()
                        || url.query().is_some()
                        || url.fragment().is_some())
                {
                    *field = Value::String(String::new());
                }
            }
        }
    }
}

impl WidgetLayout {
    pub fn load(layout: Layout) -> Self {
        Self {
            data: Mutex::new(Saved {
                layout,
                revision: 0,
                editing: false,
            }),
        }
    }

    pub fn replace(&self, app: &AppHandle, layout: Layout, old_keys: Vec<u32>) {
        let snapshot = {
            let mut data = self.data.lock().unwrap();
            data.layout = layout;
            data.editing = false;
            data.revision += 1;
            data.snapshot()
        };
        if let Some(state) = app.try_state::<crate::productivity::Productivity>() {
            for key in old_keys {
                state.remove(key);
            }
        }
        self.sync_services(app);
        let _ = app.emit("widgets-changed", snapshot);
    }

    pub fn item(&self, key: u32) -> Result<Widget, String> {
        self.data
            .lock()
            .map_err(|_| "Layout is unavailable.")?
            .layout
            .items
            .iter()
            .find(|item| item.key == key)
            .cloned()
            .ok_or_else(|| "This widget was removed.".into())
    }

    pub fn sync_services(&self, app: &AppHandle) {
        let Ok(data) = self.data.lock() else { return };
        let tracking = data
            .layout
            .items
            .iter()
            .any(|item| item.id == "screen-time");
        let clipboard = data
            .layout
            .items
            .iter()
            .filter(|item| {
                item.id == "clipboard-history"
                    && item.fields.get("enabled").and_then(Value::as_bool) == Some(true)
            })
            .map(|item| {
                item.fields
                    .get("limit")
                    .and_then(Value::as_f64)
                    .unwrap_or(12.0) as usize
            })
            .max()
            .unwrap_or(0);
        drop(data);
        crate::clipboard::set_limit(clipboard);
        if let Some(state) = app.try_state::<crate::productivity::Productivity>() {
            state.enable_screen_time(tracking);
        }
    }

    pub fn change(&self, app: &AppHandle, change: WidgetChange) -> Result<LayoutSnapshot, String> {
        let preferences = app.state::<crate::preferences::Preferences>();
        let mut profile = preferences.lock();
        let removed = match &change {
            WidgetChange::Remove { key } => Some(*key),
            _ => None,
        };
        let snapshot = {
            let mut data = self.data.lock().map_err(|_| "Layout is unavailable.")?;
            if let WidgetChange::Edit { editing } = change {
                data.editing = editing;
            } else {
                let mut layout = data.layout.clone();
                apply(&mut layout, change)?;
                let mut next = profile.clone();
                next.widgets = layout.clone();
                preferences.save(&mut profile, next)?;
                data.layout = layout;
            }
            data.revision += 1;
            data.snapshot()
        };
        if let (Some(key), Some(state)) = (
            removed,
            app.try_state::<crate::productivity::Productivity>(),
        ) {
            state.remove(key);
        }
        self.sync_services(app);
        let _ = app.emit("widgets-changed", &snapshot);
        Ok(snapshot)
    }
}

fn apply(layout: &mut Layout, change: WidgetChange) -> Result<(), String> {
    let pos = |items: &[Widget], key| {
        items
            .iter()
            .position(|item| item.key == key)
            .ok_or_else(|| "This widget was removed.".to_string())
    };
    let before = |items: &[Widget], key: Option<u32>| {
        key.and_then(|key| pos(items, key).ok())
            .unwrap_or(items.len())
    };
    match change {
        WidgetChange::Edit { .. } => {}
        WidgetChange::Add { id, before: key } => {
            if layout.items.len() >= 48 {
                return Err("The bar can hold up to 48 widgets.".into());
            }
            if is_apps(&id) && layout.items.iter().any(|item| item.id == id) {
                return Err("This app group is already on the bar.".into());
            }
            let widget = create(&id, layout.next)?;
            layout.next = layout
                .next
                .checked_add(1)
                .ok_or("No more widget IDs are available.")?;
            layout.items.insert(before(&layout.items, key), widget);
        }
        WidgetChange::Remove { key } => {
            layout.items.remove(pos(&layout.items, key)?);
        }
        WidgetChange::Move {
            key,
            before: destination,
        } => {
            if Some(key) != destination {
                let widget = layout.items.remove(pos(&layout.items, key)?);
                layout
                    .items
                    .insert(before(&layout.items, destination), widget);
            }
        }
        WidgetChange::Resize { key, size } => {
            let position = pos(&layout.items, key)?;
            let widget = &mut layout.items[position];
            if !manifest(&widget.id)?.sizes.contains(&size) {
                return Err("Unsupported widget size.".into());
            }
            widget.size = size;
        }
        WidgetChange::Configure { key, fields, size } => {
            let position = pos(&layout.items, key)?;
            let widget = &mut layout.items[position];
            let item = manifest(&widget.id)?;
            if let Some(size) = size {
                if !item.sizes.contains(&size) {
                    return Err("Unsupported widget size.".into());
                }
                widget.size = size;
            }
            widget.fields = normalized(item, &fields);
        }
    }
    Ok(())
}

#[tauri::command]
pub fn widget_layout(state: State<'_, WidgetLayout>) -> Result<LayoutSnapshot, String> {
    Ok(state
        .data
        .lock()
        .map_err(|_| "Layout is unavailable.")?
        .snapshot())
}

#[tauri::command]
pub fn change_widgets(
    app: AppHandle,
    state: State<'_, WidgetLayout>,
    change: WidgetChange,
) -> Result<LayoutSnapshot, String> {
    state.change(&app, change)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_release_has_at_least_120_unique_widgets_with_supported_previews() {
        let catalog: Vec<Value> =
            serde_json::from_str(include_str!("../../src/widgets/catalog.json")).unwrap();
        assert!(
            catalog.len() >= 120,
            "widget catalog has only {}",
            catalog.len()
        );
        let mut names = HashSet::new();
        for widget in catalog {
            let id = widget["id"].as_str().unwrap();
            assert!(names.insert(id.to_string()), "duplicate widget {id}");
            let manifest = manifest(id).unwrap();
            assert!(
                !manifest.sizes.is_empty()
                    && manifest.sizes.iter().all(|size| (1..=4).contains(size)),
                "{id} has invalid sizes"
            );
            assert!(matches!(widget["tier"].as_str(), Some("T1" | "T2" | "T3")));
            let view = widget["view"].as_str().unwrap();
            assert!(
                matches!(
                    view,
                    "apps"
                        | "clock"
                        | "rings"
                        | "weather"
                        | "system"
                        | "productivity"
                        | "media"
                        | "integration"
                        | "ai"
                        | "catalog"
                ),
                "{id} has no preview"
            );
            let providers = widget["providers"].as_array().unwrap();
            assert!(!providers.is_empty(), "{id} has no provider");
            if providers.iter().any(|provider| provider == "integration") {
                let source = crate::providers::integrations::source(id)
                    .unwrap_or_else(|| panic!("{id} has no integration routing"));
                if crate::providers::integrations::needs_credential(id) {
                    assert_eq!(widget["connection"], source);
                    assert!(crate::connections::service(source).is_ok());
                }
            }
            assert!(create(id, 7).is_ok());
        }
    }

    #[test]
    fn layout_edits_preserve_identifiers_and_reject_invalid_fields() {
        let mut layout = Layout::default();
        apply(
            &mut layout,
            WidgetChange::Add {
                id: "weather-status".into(),
                before: Some(3),
            },
        )
        .unwrap();
        let key = layout.items[2].key;
        assert!(apply(&mut layout, WidgetChange::Resize { key, size: 1 }).is_err());
        apply(&mut layout, WidgetChange::Resize { key, size: 4 }).unwrap();
        apply(
            &mut layout,
            WidgetChange::Configure {
                key,
                size: None,
                fields: serde_json::from_value(
                    serde_json::json!({"latitude": 110, "city":"Maribor","apiKey":"ignored"}),
                )
                .unwrap(),
            },
        )
        .unwrap();
        apply(&mut layout, WidgetChange::Move { key, before: None }).unwrap();
        let item = layout.items.last().unwrap();
        assert_eq!(item.fields["latitude"], 46.0569);
        assert_eq!(item.fields["city"], "Maribor");
        assert!(!item.fields.contains_key("apiKey"));
        assert_eq!(item.size, 4);
        assert!(
            apply(
                &mut layout,
                WidgetChange::Add {
                    id: "pinned-apps".into(),
                    before: None
                }
            )
            .is_err()
        );
        apply(&mut layout, WidgetChange::Remove { key }).unwrap();
        assert_eq!(layout.items.len(), 3);
    }
}
