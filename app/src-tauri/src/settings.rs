//! User settings: stored here, applied by the UI (`lib/settings.svelte.ts`).
//!
//! `settings.json` in the config directory holds `{ "version": 1, ...fields }`.
//! Loading is lenient field by field: a missing or invalid field falls back
//! to its default or is clamped while the others are kept, a file from a
//! newer version is read for the fields this one understands, and a file
//! that is not a JSON object is set aside as `settings.json.bad`.

use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};

use serde::de::{DeserializeOwned, Error as _};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Map, Value};
use tauri::State;

use crate::commands::CommandError;
use crate::profile;

/// Schema version written to the file.
pub const VERSION: u32 = 1;

const FILE_NAME: &str = "settings.json";
const BAD_FILE_NAME: &str = "settings.json.bad";

const UI_SCALE_MIN: f64 = 0.9;
const UI_SCALE_MAX: f64 = 1.3;
const SLIDESHOW_SECONDS_MIN: u32 = 2;
const SLIDESHOW_SECONDS_MAX: u32 = 60;

/// The screenshot delays offered, in seconds; 0 is none.
const SCREENSHOT_DELAYS: [u32; 4] = [0, 3, 5, 10];

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Theme {
    #[default]
    System,
    Light,
    Dark,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Accent {
    #[default]
    Blue,
    Purple,
    Pink,
    Red,
    Orange,
    Yellow,
    Green,
    Graphite,
}

/// What is drawn behind the image; `Auto` follows the theme.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CanvasColor {
    #[default]
    Auto,
    Black,
    Dark,
    Light,
    Checkerboard,
}

/// The interface language; `System` follows the system's preferred
/// languages (`app/src/lib/i18n/format.ts`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Language {
    #[default]
    #[serde(rename = "system")]
    System,
    #[serde(rename = "en")]
    En,
    #[serde(rename = "zh-CN")]
    ZhCn,
}

/// The title bar's buttons by action ID, in order, on each side of the
/// title (`app/src/lib/title-bar.ts` knows the IDs).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TitleBar {
    pub leading: Vec<String>,
    pub trailing: Vec<String>,
}

/// Mirrors `Settings` in `app/src/lib/ipc/api.ts`.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    pub language: Language,
    pub theme: Theme,
    pub accent: Accent,
    pub canvas: CanvasColor,
    /// Size of the chrome: 0.9 to 1.3 in steps of 0.1.
    pub ui_scale: f64,
    /// Automatic update checks; `None` until the user has been asked.
    pub update_checks: Option<bool>,
    /// 2 to 60.
    pub slideshow_seconds: u32,
    pub filmstrip: bool,
    pub inspector: bool,
    /// Shortcut overrides by action ID: one chord, or `None` for none.
    pub shortcuts: BTreeMap<String, Option<String>>,
    /// The title bar's buttons; `None` shows the default ones.
    pub title_bar: Option<TitleBar>,
    /// Seconds Take Screenshot waits inside picos: 0, 3, 5, or 10.
    pub screenshot_delay: u32,
    /// Whether picos shows its icon in the menu bar, notification area, or
    /// tray while it runs (`tray.rs`).
    pub tray_icon: bool,
    /// The folder an open dialog last used, kept separate from saves.
    pub last_open_dir: Option<String>,
    /// The folder a save dialog last used, kept separate from opens.
    pub last_save_dir: Option<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            language: Language::default(),
            theme: Theme::default(),
            accent: Accent::default(),
            canvas: CanvasColor::default(),
            ui_scale: 1.0,
            update_checks: None,
            slideshow_seconds: 4,
            filmstrip: true,
            inspector: false,
            shortcuts: BTreeMap::new(),
            title_bar: None,
            screenshot_delay: 0,
            tray_icon: true,
            last_open_dir: None,
            last_save_dir: None,
        }
    }
}

impl Settings {
    /// Reads every field it understands from `fields`, keeping the default
    /// for each one that is missing or invalid and clamping numbers.
    pub fn from_fields(fields: &Map<String, Value>) -> Self {
        let defaults = Self::default();
        Self {
            language: parse(fields.get("language")).unwrap_or(defaults.language),
            theme: parse(fields.get("theme")).unwrap_or(defaults.theme),
            accent: parse(fields.get("accent")).unwrap_or(defaults.accent),
            canvas: parse(fields.get("canvas")).unwrap_or(defaults.canvas),
            ui_scale: fields
                .get("uiScale")
                .and_then(Value::as_f64)
                .map_or(defaults.ui_scale, clamp_ui_scale),
            update_checks: parse(fields.get("updateChecks")).unwrap_or(defaults.update_checks),
            slideshow_seconds: fields
                .get("slideshowSeconds")
                .and_then(Value::as_f64)
                .map_or(defaults.slideshow_seconds, clamp_slideshow_seconds),
            filmstrip: parse(fields.get("filmstrip")).unwrap_or(defaults.filmstrip),
            inspector: parse(fields.get("inspector")).unwrap_or(defaults.inspector),
            shortcuts: fields
                .get("shortcuts")
                .and_then(Value::as_object)
                .map_or(defaults.shortcuts, shortcut_overrides),
            title_bar: fields.get("titleBar").and_then(title_bar),
            screenshot_delay: fields
                .get("screenshotDelay")
                .and_then(Value::as_f64)
                .map_or(defaults.screenshot_delay, nearest_screenshot_delay),
            tray_icon: parse(fields.get("trayIcon")).unwrap_or(defaults.tray_icon),
            last_open_dir: parse(fields.get("lastOpenDir")).unwrap_or(defaults.last_open_dir),
            last_save_dir: parse(fields.get("lastSaveDir")).unwrap_or(defaults.last_save_dir),
        }
    }
}

/// The UI's settings arrive through the same lenient reading as the file,
/// so `set_settings` clamps out-of-range values instead of failing.
impl<'de> Deserialize<'de> for Settings {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        match Value::deserialize(deserializer)? {
            Value::Object(fields) => Ok(Self::from_fields(&fields)),
            _ => Err(D::Error::custom("settings must be an object")),
        }
    }
}

fn parse<T: DeserializeOwned>(value: Option<&Value>) -> Option<T> {
    T::deserialize(value?).ok()
}

/// Nearest step of 0.1 inside 0.9–1.3.
fn clamp_ui_scale(value: f64) -> f64 {
    ((value.clamp(UI_SCALE_MIN, UI_SCALE_MAX) * 10.0).round()) / 10.0
}

/// Nearest whole second inside 2–60.
fn clamp_slideshow_seconds(value: f64) -> u32 {
    let min = f64::from(SLIDESHOW_SECONDS_MIN);
    let max = f64::from(SLIDESHOW_SECONDS_MAX);
    // The clamp keeps the value inside `u32`, so the cast is exact.
    value.round().clamp(min, max) as u32
}

/// The offered screenshot delay nearest `value`, the shorter on a tie.
fn nearest_screenshot_delay(value: f64) -> u32 {
    SCREENSHOT_DELAYS
        .into_iter()
        .min_by(|a, b| {
            (f64::from(*a) - value)
                .abs()
                .total_cmp(&(f64::from(*b) - value).abs())
        })
        .unwrap_or_default()
}

/// Keeps the overrides whose value is a chord string or `null`.
fn shortcut_overrides(fields: &Map<String, Value>) -> BTreeMap<String, Option<String>> {
    fields
        .iter()
        .filter_map(|(action, chord)| match chord {
            Value::String(chord) => Some((action.clone(), Some(chord.clone()))),
            Value::Null => Some((action.clone(), None)),
            _ => None,
        })
        .collect()
}

/// Each side's string IDs, each ID once across both; anything but an
/// object is none.
fn title_bar(value: &Value) -> Option<TitleBar> {
    let fields = value.as_object()?;
    let mut seen: Vec<&str> = Vec::new();
    let mut side = |name: &str| -> Vec<String> {
        let ids = fields
            .get(name)
            .and_then(Value::as_array)
            .into_iter()
            .flatten();
        let mut kept = Vec::new();
        for id in ids.filter_map(Value::as_str) {
            if !seen.contains(&id) {
                seen.push(id);
                kept.push(id.to_owned());
            }
        }
        kept
    };
    let leading = side("leading");
    let trailing = side("trailing");
    Some(TitleBar { leading, trailing })
}

/// The settings file and the copy kept when it could not be read.
pub struct SettingsFile {
    path: PathBuf,
    bad_path: PathBuf,
}

impl SettingsFile {
    pub fn new(config_dir: &Path) -> Self {
        Self {
            path: config_dir.join(FILE_NAME),
            bad_path: config_dir.join(BAD_FILE_NAME),
        }
    }

    /// The stored settings, or the defaults when there are none. A file
    /// that is not a JSON object is renamed to `settings.json.bad`, so the
    /// next save does not destroy what the user might want to recover.
    pub fn load(&self) -> Settings {
        let Ok(bytes) = std::fs::read(&self.path) else {
            return Settings::default();
        };
        // Every version so far stores the same fields, so a file of any
        // version, including a newer one, is read field by field.
        match serde_json::from_slice::<Value>(&bytes) {
            Ok(Value::Object(fields)) => Settings::from_fields(&fields),
            _ => {
                // If the rename fails the file stays where it is; the
                // defaults still apply.
                let _ = std::fs::rename(&self.path, &self.bad_path);
                Settings::default()
            }
        }
    }

    pub fn save(&self, settings: &Settings) -> io::Result<()> {
        #[derive(Serialize)]
        struct Stored<'a> {
            version: u32,
            #[serde(flatten)]
            settings: &'a Settings,
        }
        let bytes = serde_json::to_vec_pretty(&Stored {
            version: VERSION,
            settings,
        })?;
        profile::write_atomically(&self.path, &bytes)
    }
}

/// The stored settings, with defaults for anything missing or invalid.
#[tauri::command]
pub async fn get_settings(file: State<'_, SettingsFile>) -> Result<Settings, CommandError> {
    Ok(file.load())
}

/// Replaces the stored settings; out-of-range values were already clamped
/// while reading the argument.
#[tauri::command]
pub async fn set_settings(
    settings: Settings,
    file: State<'_, SettingsFile>,
) -> Result<(), CommandError> {
    Ok(file.save(&settings)?)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn from_json(value: Value) -> Settings {
        Settings::from_fields(value.as_object().unwrap())
    }

    fn file() -> (tempfile::TempDir, SettingsFile) {
        let dir = tempfile::tempdir().unwrap();
        let file = SettingsFile::new(dir.path());
        (dir, file)
    }

    #[test]
    fn missing_file_gives_defaults() {
        let (_dir, file) = file();
        assert_eq!(file.load(), Settings::default());
        let defaults = serde_json::to_value(Settings::default()).unwrap();
        assert_eq!(
            defaults,
            json!({
                "language": "system",
                "theme": "system",
                "accent": "blue",
                "canvas": "auto",
                "uiScale": 1.0,
                "updateChecks": null,
                "slideshowSeconds": 4,
                "filmstrip": true,
                "inspector": false,
                "shortcuts": {},
                "titleBar": null,
                "screenshotDelay": 0,
                "trayIcon": true,
                "lastOpenDir": null,
                "lastSaveDir": null,
            })
        );
    }

    #[test]
    fn partial_file_keeps_its_fields_and_defaults_the_rest() {
        let settings = from_json(json!({ "version": 1, "theme": "dark", "inspector": true }));
        assert_eq!(
            settings,
            Settings {
                theme: Theme::Dark,
                inspector: true,
                ..Settings::default()
            }
        );
    }

    #[test]
    fn invalid_fields_fall_back_or_clamp_without_losing_the_others() {
        let settings = from_json(json!({
            "language": "fr",
            "theme": "sepia",
            "accent": 3,
            "canvas": "checkerboard",
            "uiScale": 1.26,
            "updateChecks": "yes",
            "slideshowSeconds": 600,
            "filmstrip": "false",
            "inspector": true,
            "shortcuts": { "next": "ArrowRight", "rotate": null, "zoom": 5 },
            "titleBar": { "leading": ["open", 3, "copyImage"], "trailing": ["copyImage", "info"] },
            "globalScreenshotShortcut": "off",
            "screenshotDelay": 4,
            "trayIcon": "hidden",
        }));
        assert_eq!(settings.language, Language::System);
        assert_eq!(settings.theme, Theme::System);
        assert_eq!(settings.accent, Accent::Blue);
        assert_eq!(settings.canvas, CanvasColor::Checkerboard);
        assert_eq!(settings.ui_scale, 1.3);
        assert_eq!(settings.update_checks, None);
        assert_eq!(settings.slideshow_seconds, 60);
        assert!(settings.filmstrip);
        assert!(settings.inspector);
        assert_eq!(
            settings.shortcuts,
            BTreeMap::from([
                ("next".to_owned(), Some("ArrowRight".to_owned())),
                ("rotate".to_owned(), None),
            ])
        );
        assert_eq!(
            settings.title_bar,
            Some(TitleBar {
                leading: vec!["open".to_owned(), "copyImage".to_owned()],
                trailing: vec!["info".to_owned()],
            })
        );
        assert!(settings.tray_icon);
        assert_eq!(settings.last_open_dir, None);
        assert_eq!(settings.last_save_dir, None);
        // Halfway between two delays: the shorter.
        assert_eq!(settings.screenshot_delay, 3);

        let low = from_json(
            json!({ "uiScale": 0.2, "slideshowSeconds": -5, "shortcuts": [], "titleBar": ["trash"], "screenshotDelay": -5 }),
        );
        assert_eq!(low.ui_scale, 0.9);
        assert_eq!(low.slideshow_seconds, 2);
        assert!(low.shortcuts.is_empty());
        assert_eq!(low.title_bar, None);
        assert_eq!(low.screenshot_delay, 0);
        assert_eq!(
            from_json(json!({ "screenshotDelay": 600 })).screenshot_delay,
            10
        );
        assert_eq!(
            from_json(json!({ "screenshotDelay": 7.6 })).screenshot_delay,
            10
        );
        assert_eq!(from_json(json!({ "uiScale": 1.04 })).ui_scale, 1.0);
        assert_eq!(
            from_json(json!({ "slideshowSeconds": 7.6 })).slideshow_seconds,
            8
        );
    }

    #[test]
    fn newer_version_is_read_for_the_fields_it_shares() {
        let (_dir, file) = file();
        std::fs::write(
            &file.path,
            json!({ "version": 7, "accent": "graphite", "futureField": [1, 2] }).to_string(),
        )
        .unwrap();
        assert_eq!(file.load().accent, Accent::Graphite);
        assert!(file.path.exists());
    }

    #[test]
    fn non_json_file_gives_defaults_and_is_set_aside() {
        let (_dir, file) = file();
        std::fs::write(&file.path, "theme = dark").unwrap();
        assert_eq!(file.load(), Settings::default());
        assert!(!file.path.exists());
        assert_eq!(std::fs::read(&file.bad_path).unwrap(), b"theme = dark");

        // JSON that is not an object cannot hold settings either.
        std::fs::write(&file.path, "[1, 2]").unwrap();
        assert_eq!(file.load(), Settings::default());
        assert_eq!(std::fs::read(&file.bad_path).unwrap(), b"[1, 2]");
    }

    #[test]
    fn saved_settings_round_trip_with_a_version() {
        let (_dir, file) = file();
        let settings = Settings {
            language: Language::ZhCn,
            theme: Theme::Light,
            accent: Accent::Pink,
            canvas: CanvasColor::Black,
            ui_scale: 1.2,
            update_checks: Some(false),
            slideshow_seconds: 10,
            filmstrip: false,
            inspector: true,
            shortcuts: BTreeMap::from([("next".to_owned(), None)]),
            title_bar: Some(TitleBar {
                leading: vec!["pin".to_owned()],
                trailing: Vec::new(),
            }),
            screenshot_delay: 5,
            tray_icon: false,
            last_open_dir: Some("/Users/ada/Photos".to_owned()),
            last_save_dir: Some("/Users/ada/Exports".to_owned()),
        };
        file.save(&settings).unwrap();
        assert_eq!(file.load(), settings);

        let stored: Value = serde_json::from_slice(&std::fs::read(&file.path).unwrap()).unwrap();
        assert_eq!(stored["version"], 1);
        assert_eq!(stored["uiScale"], 1.2);
        assert_eq!(stored["language"], "zh-CN");
    }

    #[test]
    fn command_argument_is_clamped_and_must_be_an_object() {
        let settings: Settings =
            serde_json::from_value(json!({ "uiScale": 2, "theme": "dark" })).unwrap();
        assert_eq!(settings.ui_scale, 1.3);
        assert_eq!(settings.theme, Theme::Dark);
        assert!(serde_json::from_value::<Settings>(json!("dark")).is_err());
    }
}
