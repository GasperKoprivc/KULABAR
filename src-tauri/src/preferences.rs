use crate::{
    appearance::Appearance, config::Config, dock_apps::DockApps, widgets::Layout,
    widgets::WidgetLayout,
};
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    sync::{
        Mutex, MutexGuard,
        atomic::{AtomicU64, Ordering},
    },
};
use tauri::{Manager, WebviewWindow};
use tauri_plugin_dialog::DialogExt;

const MAX_BYTES: u64 = 4 * 1024 * 1024;

#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Profile {
    pub appearance: Appearance,
    pub apps: Config,
    pub widgets: Layout,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Document {
    version: u32,
    profile: Profile,
}

pub struct Preferences {
    path: PathBuf,
    data: Mutex<Profile>,
}

impl Preferences {
    pub fn load(dir: &Path) -> Self {
        let path = dir.join("profile.json");
        let profile = read_document(&path).unwrap_or_else(|_| Profile {
            appearance: Appearance::default(),
            apps: Config::load(&dir.join("settings.json")),
            widgets: Layout::load(&dir.join("widgets.json")),
        });
        Self {
            path,
            data: Mutex::new(profile),
        }
    }

    pub fn lock(&self) -> MutexGuard<'_, Profile> {
        self.data.lock().unwrap()
    }

    // Callers hold this lock through publication so all stores see the same saved profile.
    pub fn save(&self, current: &mut Profile, next: Profile) -> Result<(), String> {
        write_document(&self.path, &next)
            .map_err(|error| format!("Could not save your settings: {error}"))?;
        *current = next;
        Ok(())
    }
}

fn read_document(path: &Path) -> Result<Profile, String> {
    let bad_file = |error: io::Error| format!("Could not read the settings file: {error}");
    let mut bytes = Vec::new();
    File::open(path)
        .map_err(bad_file)?
        .take(MAX_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(bad_file)?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err("Settings files can be up to 4 MB.".into());
    }
    let document: Document = serde_json::from_slice(&bytes)
        .map_err(|error| format!("Invalid settings file: {error}"))?;
    if document.version != 1 {
        return Err("This settings file version is unsupported.".into());
    }
    let mut profile = document.profile;
    profile.appearance = profile.appearance.validate()?;
    profile.apps.validate()?;
    profile.widgets.validate()?;
    Ok(profile)
}

fn write_document(path: &Path, profile: &Profile) -> io::Result<()> {
    static FILE_ID: AtomicU64 = AtomicU64::new(0);
    let dir = path
        .parent()
        .ok_or_else(|| io::Error::other("missing settings directory"))?;
    fs::create_dir_all(dir)?;
    let temp = dir.join(format!(
        ".kulabar-{}-{}.tmp",
        std::process::id(),
        FILE_ID.fetch_add(1, Ordering::Relaxed),
    ));
    let result = (|| {
        let mut file = File::options().write(true).create_new(true).open(&temp)?;
        let bytes = serde_json::to_vec_pretty(&Document {
            version: 1,
            profile: profile.clone(),
        })?;
        if bytes.len() as u64 > MAX_BYTES {
            return Err(io::Error::other("Settings files can be up to 4 MB."));
        }
        file.write_all(&bytes)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&temp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(temp);
    }
    result
}

fn replace(window: &WebviewWindow, mut profile: Profile) -> Result<(), String> {
    let app = window.app_handle();
    let preferences = app.state::<Preferences>();
    let mut saved = preferences.lock();
    profile.widgets.rekey(saved.widgets.next())?;
    let pins = DockApps::pins_from(&profile.apps);
    let old_widgets = saved.widgets.keys();
    preferences.save(&mut saved, profile)?;
    app.state::<DockApps>()
        .replace_pins(app, pins, saved.apps.import_answered);
    app.state::<WidgetLayout>()
        .replace(app, saved.widgets.clone(), old_widgets);
    crate::appearance::publish(app, saved.appearance);
    Ok(())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ProfileAction {
    Export,
    Import,
    Reset,
}

#[tauri::command]
pub async fn manage_profile(window: WebviewWindow, action: ProfileAction) -> Result<bool, String> {
    if window.label() != "settings" {
        return Err("Open KULABAR Settings to manage your profile.".into());
    }
    tauri::async_runtime::spawn_blocking(move || {
        if matches!(action, ProfileAction::Reset) {
            replace(&window, Profile::default())?;
            return Ok(true);
        }
        let dialog = window
            .dialog()
            .file()
            .set_parent(&window)
            .add_filter("KULABAR settings", &["json"]);
        let exporting = matches!(action, ProfileAction::Export);
        let selected = if exporting {
            dialog
                .set_title("Export KULABAR settings")
                .set_file_name("kulabar-settings.json")
                .blocking_save_file()
        } else {
            dialog
                .set_title("Import KULABAR settings")
                .blocking_pick_file()
        };
        let Some(selected) = selected else {
            return Ok(false);
        };
        let path = selected.into_path().map_err(|error| error.to_string())?;
        if exporting {
            let state = window.state::<Preferences>();
            if !path
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("json"))
                || path.parent().and_then(|dir| dir.canonicalize().ok())
                    == state.path.parent().and_then(|dir| dir.canonicalize().ok())
            {
                return Err(
                    "Choose a JSON file outside the active KULABAR settings folder.".into(),
                );
            }
            let mut profile = state.lock().clone();
            profile.widgets.strip_private_urls();
            write_document(&path, &profile)
                .map_err(|error| format!("Could not export settings: {error}"))?;
        } else {
            replace(&window, read_document(&path)?)?;
        }
        Ok(true)
    })
    .await
    .map_err(|error| error.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versioned_profile_round_trips_and_rejects_bad_files() {
        let path =
            std::env::temp_dir().join(format!("kulabar-profile-check-{}.json", std::process::id()));
        let mut profile = Profile::default();
        profile.appearance.height = 66;
        write_document(&path, &profile).unwrap();
        assert_eq!(read_document(&path).unwrap().appearance.height, 66);
        let mut json: serde_json::Value =
            serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        json["version"] = 2.into();
        fs::write(&path, serde_json::to_vec(&json).unwrap()).unwrap();
        assert!(read_document(&path).is_err());
        fs::remove_file(path).unwrap();
    }
}
