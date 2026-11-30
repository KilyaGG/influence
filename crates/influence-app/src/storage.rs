use std::fs;
use std::path::PathBuf;

use influence_core::{GameSettings, SaveData};

const SETTINGS_FILE: &str = "influence_settings.json";
const SAVE_FILE: &str = "influence_save.json";

fn storage_dir() -> PathBuf {
    if let Ok(home) = std::env::var("HOME") {
        let dir = PathBuf::from(home).join(".influence");
        if fs::create_dir_all(&dir).is_ok() {
            return dir;
        }
    }
    if let Ok(appdata) = std::env::var("APPDATA") {
        let dir = PathBuf::from(appdata).join("influence");
        if fs::create_dir_all(&dir).is_ok() {
            return dir;
        }
    }
    std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
}

pub fn load_settings() -> GameSettings {
    let path = storage_dir().join(SETTINGS_FILE);
    let Ok(raw) = fs::read_to_string(path) else {
        return GameSettings::default();
    };
    serde_json::from_str::<GameSettings>(&raw)
        .map(|s| s.clamped())
        .unwrap_or_default()
}

pub fn save_settings(settings: &GameSettings) -> Result<(), String> {
    let path = storage_dir().join(SETTINGS_FILE);
    let json = serde_json::to_string_pretty(settings).map_err(|e| e.to_string())?;
    fs::write(path, json).map_err(|e| e.to_string())
}

pub fn has_save() -> bool {
    storage_dir().join(SAVE_FILE).exists()
}

pub fn save_game(save: &SaveData) -> Result<(), String> {
    let path = storage_dir().join(SAVE_FILE);
    let json = serde_json::to_string(save).map_err(|e| e.to_string())?;
    fs::write(path, json).map_err(|e| e.to_string())
}

pub fn load_game() -> Result<SaveData, String> {
    let path = storage_dir().join(SAVE_FILE);
    let raw = fs::read_to_string(path).map_err(|e| e.to_string())?;
    serde_json::from_str(&raw).map_err(|e| e.to_string())
}
