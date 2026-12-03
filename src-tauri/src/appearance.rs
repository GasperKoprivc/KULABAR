use crate::preferences::Preferences;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::cell::Cell;
use tauri::{AppHandle, Emitter, Manager, WebviewWindow};
use windows::Win32::{
    Foundation::FILETIME,
    System::Threading::{GetCurrentProcess, GetProcessTimes},
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Theme {
    #[default]
    Auto,
    Light,
    Dark,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Edge {
    Top,
    #[default]
    Bottom,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Alignment {
    Left,
    #[default]
    Center,
    Right,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Quality {
    #[default]
    Auto,
    High,
    Balanced,
    Lite,
}

#[derive(Clone, Copy, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct GlassStyle {
    refraction: u8,
    bevel: u8,
    blur: u8,
    dispersion: u8,
    saturation: u8,
    specular: u8,
    tint: Color,
    grain: u8,
    pub radius: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Deserialize, Serialize)]
#[serde(try_from = "String", into = "String")]
struct Color([u8; 3]);

impl TryFrom<String> for Color {
    type Error = &'static str;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        let bytes = value.as_bytes();
        if bytes.len() != 7 || bytes[0] != b'#' || !bytes[1..].iter().all(u8::is_ascii_hexdigit) {
            return Err("Use a six-digit hex color.");
        }
        let byte = |index| u8::from_str_radix(&value[index..index + 2], 16).unwrap();
        Ok(Self([byte(1), byte(3), byte(5)]))
    }
}
impl From<Color> for String {
    fn from(Color([r, g, b]): Color) -> Self {
        format!("#{r:02x}{g:02x}{b:02x}")
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Appearance {
    pub height: u8,
    icon_size: u8,
    opacity: u8,
    accent: Color,
    theme: Theme,
    pub edge: Edge,
    pub alignment: Alignment,
    pub margin: u8,
    quality: Quality,
    pub glass: GlassStyle,
}

impl Default for Appearance {
    fn default() -> Self {
        Self {
            height: 54,
            icon_size: 28,
            opacity: 64,
            accent: Color([117, 207, 194]),
            theme: Theme::Auto,
            edge: Edge::Bottom,
            alignment: Alignment::Center,
            margin: 8,
            quality: Quality::Auto,
            glass: GlassStyle {
                refraction: 36,
                bevel: 10,
                blur: 20,
                dispersion: 13,
                saturation: 124,
                specular: 58,
                tint: Color([128, 147, 155]),
                grain: 1,
                radius: 19,
            },
        }
    }
}

impl Appearance {
    pub fn validate(self) -> Result<Self, String> {
        let glass = self.glass;
        if !(40..=88).contains(&self.height)
            || !(16..=52).contains(&self.icon_size)
            || self.opacity > 100
            || self.margin > 48
            || glass.refraction > 100
            || !(1..=28).contains(&glass.bevel)
            || glass.blur > 48
            || glass.dispersion > 100
            || !(50..=200).contains(&glass.saturation)
            || glass.specular > 100
            || glass.grain > 4
            || !(4..=36).contains(&glass.radius)
        {
            return Err("An appearance setting is out of range.".into());
        }
        Ok(self)
    }

    pub fn window_theme(self) -> Option<tauri::Theme> {
        match self.theme {
            Theme::Auto => None,
            Theme::Light => Some(tauri::Theme::Light),
            Theme::Dark => Some(tauri::Theme::Dark),
        }
    }

    fn light(self) -> bool {
        match self.theme {
            Theme::Light => true,
            Theme::Dark => false,
            Theme::Auto => crate::providers::controls::theme(None)
                .ok()
                .and_then(|value| value["light"].as_bool())
                .unwrap_or(false),
        }
    }

    pub fn apply_material(self, window: &WebviewWindow) {
        let light = self.light();
        let base = if light { 237.0 } else { 9.0 };
        let tint = self
            .glass
            .tint
            .0
            .map(|channel| (base * 0.78 + f32::from(channel) * 0.22) as u8);
        // The WebView draws the tinted face and rim; acrylic supplies backdrop blur.
        let alpha = (f32::from(self.opacity) * if light { 1.55 } else { 1.25 }).round() as u8;
        if alpha == 0 {
            let _ = window_vibrancy::clear_acrylic(window);
        } else {
            let _ =
                window_vibrancy::apply_acrylic(window, Some((tint[0], tint[1], tint[2], alpha)));
        }
    }

    fn patch(self, patch: Map<String, Value>) -> Result<Self, String> {
        let mut next = serde_json::to_value(self).map_err(|error| error.to_string())?;
        for (key, value) in patch {
            if key == "glass" {
                let items = value.as_object().ok_or("Invalid glass settings.")?;
                for (field, value) in items {
                    next["glass"][field] = value.clone();
                }
            } else {
                next[key] = value;
            }
        }
        serde_json::from_value::<Self>(next)
            .map_err(|error| format!("Invalid appearance settings: {error}"))?
            .validate()
    }
}

fn apply(app: &AppHandle, appearance: Appearance) {
    thread_local! {
        static MATERIAL: Cell<Option<(bool, u8, Color)>> = const { Cell::new(None) };
        static WINDOW_THEME: Cell<Option<Theme>> = const { Cell::new(None) };
    }
    if let Some(window) = app.get_webview_window("main") {
        let ui = window.clone();
        let _ = window.run_on_main_thread(move || {
            let material = (
                appearance.light(),
                appearance.opacity,
                appearance.glass.tint,
            );
            let repaint =
                MATERIAL.with(|previous| previous.replace(Some(material)) != Some(material));
            let theme_changed = WINDOW_THEME.with(|previous| {
                previous.replace(Some(appearance.theme)) != Some(appearance.theme)
            });
            if theme_changed {
                for label in ["settings", "gallery"] {
                    if let Some(window) = ui.app_handle().get_webview_window(label) {
                        let _ = window.set_theme(appearance.window_theme());
                    }
                }
            }
            let moved = ui
                .hwnd()
                .is_ok_and(|hwnd| crate::appbar::configure(hwnd, appearance));
            if repaint {
                appearance.apply_material(&ui);
            }
            if let Some(flyout) = ui.app_handle().get_webview_window("widget-flyout") {
                if moved {
                    let _ = flyout.hide();
                }
                if repaint {
                    appearance.apply_material(&flyout);
                }
            }
        });
    }
}

pub fn publish(app: &AppHandle, appearance: Appearance) {
    apply(app, appearance);
    let _ = app.emit("appearance-changed", appearance);
}

#[tauri::command]
pub fn get_appearance(app: AppHandle) -> Appearance {
    app.state::<Preferences>().lock().appearance
}

#[tauri::command]
pub async fn update_appearance(
    window: WebviewWindow,
    patch: Map<String, Value>,
) -> Result<Appearance, String> {
    if window.label() != "settings" {
        return Err("Appearance can only be changed from Settings.".into());
    }
    tauri::async_runtime::spawn_blocking(move || {
        let app = window.app_handle();
        let preferences = app.state::<Preferences>();
        let mut saved = preferences.lock();
        let mut next = saved.clone();
        next.appearance = next.appearance.patch(patch)?;
        if saved.appearance != next.appearance {
            preferences.save(&mut saved, next)?;
            publish(app, saved.appearance);
        }
        Ok(saved.appearance)
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
pub fn refresh_material(window: WebviewWindow) {
    if window.label() == "main" {
        apply(
            window.app_handle(),
            get_appearance(window.app_handle().clone()),
        );
    }
}

#[tauri::command]
pub fn process_millis() -> Result<f64, String> {
    let (mut creation, mut exit, mut kernel, mut user) = (
        FILETIME::default(),
        FILETIME::default(),
        FILETIME::default(),
        FILETIME::default(),
    );
    unsafe {
        GetProcessTimes(
            GetCurrentProcess(),
            &mut creation,
            &mut exit,
            &mut kernel,
            &mut user,
        )
    }
    .map_err(|error| error.to_string())?;
    let ticks =
        |value: FILETIME| (u64::from(value.dwHighDateTime) << 32) + u64::from(value.dwLowDateTime);
    Ok((ticks(kernel) + ticks(user)) as f64 / 10_000.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn appearance_patch_only_changes_valid_fields() {
        let original = Appearance::default();
        let patch = |value: Value| original.patch(value.as_object().unwrap().clone());
        let next = patch(json!({"edge": "top", "glass": {"blur": 33}})).unwrap();
        assert_eq!(next.edge, Edge::Top);
        assert_eq!(next.glass.blur, 33);
        assert_eq!(next.glass.radius, original.glass.radius);
        assert!(patch(json!({"glass": {"tint": "var(--bad)"}})).is_err());
        assert!(patch(json!({"margin": 90})).is_err());
        assert!(patch(json!({"glass": {"key": "ignored"}})).is_err());
    }
}
