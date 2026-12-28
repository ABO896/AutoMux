//! App-wide settings: the ones that belong to the user, not to a profile.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hotkey {
    pub key: u16,
    pub modifiers: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Switches the whole engine on or off.
    pub engine_hotkey: Option<Hotkey>,
    /// Closing the window hides it instead of quitting.
    pub close_to_tray: bool,
    pub check_for_updates: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self { engine_hotkey: None, close_to_tray: false, check_for_updates: true }
    }
}

/// Mirrors `Settings::close_to_tray` for the window's close handler, which has to
/// decide on the spot.
static CLOSE_TO_TRAY: AtomicBool = AtomicBool::new(false);

pub fn close_to_tray() -> bool {
    CLOSE_TO_TRAY.load(Ordering::Relaxed)
}

pub struct SettingsStore {
    path: PathBuf,
}

impl SettingsStore {
    pub fn new(data_dir: PathBuf) -> Self {
        Self { path: data_dir.join("settings.json") }
    }

    /// Missing or damaged settings fall back to the defaults: none of them is
    /// worth keeping the user from their macros.
    pub async fn load(&self) -> Settings {
        let settings: Settings = match tokio::fs::read_to_string(&self.path).await {
            Ok(json) => serde_json::from_str(&json).unwrap_or_else(|e| {
                eprintln!("[Settings] ignoring unreadable settings: {e}");
                Settings::default()
            }),
            Err(_) => Settings::default(),
        };
        CLOSE_TO_TRAY.store(settings.close_to_tray, Ordering::Relaxed);
        settings
    }

    pub async fn save(&self, settings: &Settings) -> Result<(), String> {
        let json = serde_json::to_string_pretty(settings).map_err(|e| e.to_string())?;
        let tmp = self.path.with_extension("json.tmp");
        let written = match tokio::fs::write(&tmp, json).await {
            Ok(()) => tokio::fs::rename(&tmp, &self.path).await,
            Err(e) => Err(e),
        };
        written.map_err(|e| format!("Could not save the settings: {e}"))?;
        CLOSE_TO_TRAY.store(settings.close_to_tray, Ordering::Relaxed);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn settings_round_trip_and_survive_damage() {
        let dir = std::env::temp_dir().join(format!("automux_settings_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let store = SettingsStore::new(dir.clone());
        assert_eq!(store.load().await, Settings::default());

        let settings = Settings {
            engine_hotkey: Some(Hotkey { key: 3, modifiers: 0x4_0000 }),
            close_to_tray: true,
            check_for_updates: false,
        };
        store.save(&settings).await.unwrap();
        assert_eq!(store.load().await, settings);

        // A file from an older version lacks newer fields.
        std::fs::write(dir.join("settings.json"), r#"{"close_to_tray":true}"#).unwrap();
        assert!(store.load().await.check_for_updates);
        std::fs::write(dir.join("settings.json"), "{ nope").unwrap();
        assert_eq!(store.load().await, Settings::default());
        let _ = std::fs::remove_dir_all(dir);
    }
}
