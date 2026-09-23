//! Profile persistence layer.
//!
//! @architect: Saves/loads named JSON profiles to/from the user's
//! platform-specific app data directory:
//!   - macOS:   ~/Library/Application Support/com.alvaro.automux/profiles/
//!   - Windows: %APPDATA%/com.alvaro.automux/profiles/
//!
//! Each profile is a single .json file containing a `ProfileData` struct.
//! The "default" profile is auto-loaded on startup and auto-saved on changes.
//!
//! @performance-tuner: All I/O is async via `tokio::fs`. JSON parsing uses
//! `serde_json` which handles multi-MB configs without issue. A 1000-macro
//! config serializes to ~200KB — well under the 60MB RAM limit.

use crate::state::MacroConfig;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;
use tauri::Manager;
use uuid::Uuid;

/// The data persisted within a single profile file.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProfileData {
    /// Human-readable profile name (also used as filename stem).
    pub name: String,
    /// All macro configurations in this profile.
    pub macros: HashMap<Uuid, MacroConfig>,
    /// Whether the engine should auto-start when this profile loads.
    #[serde(default = "default_true")]
    pub engine_active: bool,
    /// Profile schema version (MIGR-03). Absent in every pre-v2.1 file, which
    /// reads as 0. See `crate::hotkey::CURRENT_SCHEMA_VERSION`.
    #[serde(default)]
    pub schema_version: u32,
}

fn default_true() -> bool {
    true
}

impl Default for ProfileData {
    fn default() -> Self {
        Self {
            name: "Default".to_string(),
            macros: HashMap::new(),
            engine_active: true,
            schema_version: crate::hotkey::CURRENT_SCHEMA_VERSION,
        }
    }
}

/// Summary metadata returned to the frontend (no full macro data).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProfileSummary {
    pub name: String,
    pub macro_count: usize,
}

/// Manages profile persistence on the filesystem.
///
/// @safety-officer: All file operations are sandboxed to the app data
/// directory. Profile names are sanitized to prevent path traversal.
#[derive(Clone)]
pub struct ProfileManager {
    profiles_dir: PathBuf,
}

impl ProfileManager {
    /// Initialize from a Tauri AppHandle. Resolves the platform-specific
    /// app data directory and creates the `profiles/` subdirectory if needed.
    pub fn from_app_handle(app_handle: &tauri::AppHandle) -> Result<Self, String> {
        use tauri::Manager;
        let app_data = app_handle
            .path()
            .app_data_dir()
            .map_err(|e| format!("Failed to resolve app data dir: {}", e))?;

        let profiles_dir = app_data.join("profiles");

        // Create directory synchronously during setup (only runs once).
        std::fs::create_dir_all(&profiles_dir)
            .map_err(|e| format!("Failed to create profiles dir: {}", e))?;

        Ok(Self { profiles_dir })
    }

    /// Sanitize a profile name to a safe filename.
    /// Strips path separators and special characters.
    /// `pub` so IPC callers can sanitize before constructing `ProfileData`.
    pub fn sanitize_name(name: &str) -> String {
        name.chars()
            .filter(|c| c.is_alphanumeric() || *c == '-' || *c == '_' || *c == ' ')
            .collect::<String>()
            .trim()
            .to_string()
    }

    /// Get the file path for a profile by name.
    fn profile_path(&self, name: &str) -> PathBuf {
        let safe_name = Self::sanitize_name(name);
        self.profiles_dir.join(format!("{}.json", safe_name))
    }

    /// Whether a profile file exists on disk for `name`. Used by the
    /// `Intent::LoadProfile` handler (Task 3) to decide whether a failed
    /// load should arm the auto-save guard — only an EXISTING-but-unreadable
    /// file arms it; a genuine first run (no file at all) must not be
    /// permanently blocked.
    pub fn profile_exists(&self, name: &str) -> bool {
        self.profile_path(name).exists()
    }

    /// Sibling backup path for a profile's pre-v2.1 file, derived from the
    /// profile's own path with a suffix naming the pre-migration milestone.
    fn pre_migration_backup_path(profile_path: &std::path::Path) -> PathBuf {
        let mut backup = profile_path.as_os_str().to_owned();
        backup.push(".pre-v2.1.bak");
        PathBuf::from(backup)
    }

    /// One-time pre-migration backup (A-05, Task 3). Copies the pre-existing
    /// bytes at `path` to a sibling `.pre-v2.1.bak` path, skipping the write
    /// if that path already exists so a second load cannot clobber the
    /// original backup. Best-effort: a copy failure is discarded, never
    /// propagated — a backup that fails is worse than no backup only if it
    /// also loses the profile, and it never does (this runs on the raw bytes
    /// already read from disk, not on migrated state).
    async fn backup_pre_migration(path: &std::path::Path) {
        let backup_path = Self::pre_migration_backup_path(path);
        if backup_path.exists() {
            return;
        }
        let _ = tokio::fs::copy(path, &backup_path).await;
    }

    /// Save a profile to disk.
    pub async fn save_profile(&self, profile: &ProfileData) -> Result<(), String> {
        let path = self.profile_path(&profile.name);
        let json = serde_json::to_string_pretty(profile)
            .map_err(|e| format!("Failed to serialize profile: {}", e))?;

        tokio::fs::write(&path, json)
            .await
            .map_err(|e| format!("Failed to write profile '{}': {}", profile.name, e))?;

        #[cfg(debug_assertions)]
        eprintln!(
            "[Persistence] Saved profile '{}' → {:?}",
            profile.name, path
        );

        Ok(())
    }

    /// Load a profile from disk by name.
    pub async fn load_profile(&self, name: &str) -> Result<ProfileData, String> {
        let path = self.profile_path(name);

        let json = tokio::fs::read_to_string(&path)
            .await
            .map_err(|e| match e.kind() {
                std::io::ErrorKind::NotFound => format!("Profile '{}' not found", name),
                _ => format!("Failed to read profile '{}': {}", name, e),
            })?;

        let mut profile: ProfileData = serde_json::from_str(&json)
            .map_err(|e| format!("Failed to parse profile '{}': {}", name, e))?;

        // Refuse a profile from a newer app version rather than silently
        // downgrading it and dropping fields this version doesn't know about
        // (A-09, MIGR-03). Checked before migration; returning Err here
        // reuses the existing read-only failure path, so the file on disk
        // is left untouched.
        if profile.schema_version > crate::hotkey::CURRENT_SCHEMA_VERSION {
            return Err(format!(
                "Profile '{}' was saved by a newer version of the app (schema {}, this app \
                 supports up to {}). Update the app to load it.",
                name, profile.schema_version, crate::hotkey::CURRENT_SCHEMA_VERSION
            ));
        }

        // One-time pre-migration backup (A-05): copy the pre-existing bytes
        // aside before the first migrating save touches this file. This is a
        // copy of the bytes just read, not a write of migrated state, so
        // MIGR-03's "failed load leaves the saved profile untouched" is
        // unaffected. Best-effort — a backup failure never fails the load.
        if profile.schema_version < crate::hotkey::CURRENT_SCHEMA_VERSION {
            Self::backup_pre_migration(&path).await;
        }

        // Migrate in memory only — no disk write here, so a failed or refused
        // load leaves the saved file untouched (MIGR-03).
        crate::hotkey::migrate_profile(&mut profile);

        #[cfg(debug_assertions)]
        eprintln!(
            "[Persistence] Loaded profile '{}' ({} macros)",
            profile.name,
            profile.macros.len()
        );

        Ok(profile)
    }

    /// Delete a profile from disk.
    pub async fn delete_profile(&self, name: &str) -> Result<(), String> {
        let path = self.profile_path(name);
        if path.exists() {
            tokio::fs::remove_file(&path)
                .await
                .map_err(|e| format!("Failed to delete profile '{}': {}", name, e))?;
        }
        Ok(())
    }

    /// List all saved profiles (name + macro count).
    pub async fn list_profiles(&self) -> Result<Vec<ProfileSummary>, String> {
        let mut summaries = Vec::new();
        let mut entries = tokio::fs::read_dir(&self.profiles_dir)
            .await
            .map_err(|e| format!("Failed to read profiles dir: {}", e))?;

        while let Some(entry) = entries.next_entry().await.map_err(|e| e.to_string())? {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("json") {
                continue;
            }

            // Parse just enough to get the summary (lazy — avoids loading full macros).
            match tokio::fs::read_to_string(&path).await {
                Ok(json) => {
                    if let Ok(profile) = serde_json::from_str::<ProfileData>(&json) {
                        summaries.push(ProfileSummary {
                            name: profile.name,
                            macro_count: profile.macros.len(),
                        });
                    }
                }
                Err(_) => continue,
            }
        }

        // Sort alphabetically, but "Default" always first.
        summaries.sort_by(|a, b| {
            if a.name == "Default" {
                std::cmp::Ordering::Less
            } else if b.name == "Default" {
                std::cmp::Ordering::Greater
            } else {
                a.name.cmp(&b.name)
            }
        });

        Ok(summaries)
    }

    /// Load the default profile, or create one if it doesn't exist.
    /// Used at startup for automatic restoration (Task 5.3).
    pub async fn load_or_create_default(&self) -> ProfileData {
        match self.load_profile("Default").await {
            Ok(profile) => profile,
            Err(_) => {
                let default = ProfileData::default();
                // Best-effort save — don't fail startup if disk write fails.
                let _ = self.save_profile(&default).await;
                default
            }
        }
    }
}

// ── Task 7-02: TCC was-ever-granted sentinel file (COMPAT-05) ──
//
// macOS invalidates both Accessibility and Input Monitoring grants whenever
// the app's code-signing identity changes (e.g. a signed-build upgrade).
// The flag file lets the frontend detect the identity change and prompt
// the user to re-add Accessibility in System Settings. The flag lives
// directly in `app_data_dir` (not the `profiles/` subdir) so it survives
// profile operations and is discoverable alongside other top-level state.

/// Sentinel filename written on the first successful Accessibility grant.
const TCC_GRANTED_FLAG_FILENAME: &str = "tcc_granted.flag";

/// Path of the was-ever-granted sentinel file. Lives directly in
/// `app_data_dir` (not the `profiles/` subdir) so it survives profile
/// operations and is discoverable alongside other top-level state.
pub fn tcc_granted_flag_path(app_handle: &tauri::AppHandle) -> Option<PathBuf> {
    app_handle
        .path()
        .app_data_dir()
        .ok()
        .map(|d| d.join(TCC_GRANTED_FLAG_FILENAME))
}

/// Write the sentinel file. Best-effort; failures are silently dropped
/// because the flag is advisory (TCC flag tampering is not a security
/// boundary — see RESEARCH §Security Domain). Called on every successful
/// Accessibility grant (idempotent: file content is always `b"1"`).
pub fn write_tcc_granted_flag(app_handle: &tauri::AppHandle) {
    if let Some(path) = tcc_granted_flag_path(app_handle) {
        let _ = std::fs::write(&path, b"1");
    }
}

/// Returns true if the sentinel file exists. Read on demand by the
/// frontend to detect a TCC identity change after a signed-build upgrade.
pub fn tcc_granted_flag_exists(app_handle: &tauri::AppHandle) -> bool {
    tcc_granted_flag_path(app_handle)
        .map(|p| p.exists())
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::{ActionSequence, ActionStep, InputEvent, MouseButton};

    /// @performance-tuner: Verify that a large config stays well under 60MB.
    /// 1000 macros with 5 steps each ≈ 200KB JSON. In-memory HashMap is ~400KB.
    #[test]
    fn large_config_memory_check() {
        let mut macros = HashMap::new();
        for i in 0..1000 {
            let id = Uuid::new_v4();
            macros.insert(
                id,
                MacroConfig {
                    id,
                    name: format!("Macro_{}", i),
                    interval_ms: 100,
                    enabled: false,
                    target_app: Some("com.example.app".to_string()),
                    trigger_key: None,
                    trigger_modifiers: 0,
                    trigger_mode: crate::state::TriggerMode::Pulse,
                    legacy_trigger_key: None,
                    sequence: ActionSequence {
                        steps: vec![
                            ActionStep::SustainedHold {
                                input: InputEvent::Key(42),
                            },
                            ActionStep::InterleavedInterval {
                                input: InputEvent::MouseButton(MouseButton::Left),
                                interval_ms: 500,
                            },
                            ActionStep::InterleavedInterval {
                                input: InputEvent::MouseButton(MouseButton::Right),
                                interval_ms: 650,
                            },
                            ActionStep::SustainedHold {
                                input: InputEvent::Key(17),
                            },
                            ActionStep::InterleavedInterval {
                                input: InputEvent::Key(32),
                                interval_ms: 200,
                            },
                        ],
                    },
                },
            );
        }

        let profile = ProfileData {
            name: "StressTest".to_string(),
            macros,
            engine_active: true,
            schema_version: crate::hotkey::CURRENT_SCHEMA_VERSION,
        };

        let json = serde_json::to_string(&profile).unwrap();
        let json_size_kb = json.len() / 1024;

        // JSON should be well under 1MB for 1000 macros.
        assert!(json_size_kb < 1024, "JSON too large: {}KB", json_size_kb);

        // Verify round-trip.
        let parsed: ProfileData = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed.macros.len(), 1000);

        eprintln!(
            "[Memory Audit] 1000 macros × 5 steps = {}KB JSON, round-trip OK",
            json_size_kb
        );
    }

    /// T-k9l-01 / 09-REVIEW.md CR-01 / 09-VERIFICATION.md Out-of-Scope Finding #1:
    /// guards the durable data-safety contract that `Intent::LoadProfile`'s Task-1
    /// handler fix depends on — a failed `load_profile()` must never overwrite
    /// `default.json` and must leave a previously saved profile fully intact on
    /// disk. The in-memory `state.macros` preservation asserted by that fix is
    /// verified structurally in the handler itself (Task 1); a `StateActor`-level
    /// test is infeasible here because `StateActor.app_handle` is a concrete
    /// `tauri::AppHandle<Wry>` that cannot be produced headlessly, which is why
    /// this whole suite tests at the `AppState`/`ProfileData`/`ProfileManager`
    /// layer instead.
    #[tokio::test]
    async fn failed_load_does_not_wipe_saved_default_profile() {
        let dir = std::env::temp_dir().join(format!("automux_test_{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();

        let mgr = ProfileManager {
            profiles_dir: dir.clone(),
        };

        let mut macros = HashMap::new();
        for i in 0..2 {
            let id = Uuid::new_v4();
            macros.insert(
                id,
                MacroConfig {
                    id,
                    name: format!("Macro_{}", i),
                    interval_ms: 100,
                    enabled: true,
                    target_app: None,
                    trigger_key: None,
                    trigger_modifiers: 0,
                    trigger_mode: crate::state::TriggerMode::Pulse,
                    legacy_trigger_key: None,
                    sequence: ActionSequence {
                        steps: vec![ActionStep::InterleavedInterval {
                            input: InputEvent::MouseButton(MouseButton::Left),
                            interval_ms: 100,
                        }],
                    },
                },
            );
        }

        let profile = ProfileData {
            name: "default".to_string(),
            macros,
            engine_active: true,
            schema_version: crate::hotkey::CURRENT_SCHEMA_VERSION,
        };
        mgr.save_profile(&profile).await.unwrap();

        let before = std::fs::read_to_string(dir.join("default.json")).unwrap();

        let result = mgr.load_profile("does-not-exist-xyz").await;
        assert!(
            result.is_err(),
            "loading a nonexistent profile must return Err"
        );

        let after = std::fs::read_to_string(dir.join("default.json")).unwrap();
        assert_eq!(before, after, "a failed load must not modify default.json");

        let reloaded = mgr.load_profile("default").await.unwrap();
        assert_eq!(
            reloaded.macros.len(),
            2,
            "a failed load must not wipe saved macros"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Task 2 / MIGR-03 (A-09): a profile whose `schema_version` exceeds the
    /// current constant is refused — `load_profile` returns `Err` naming both
    /// versions — rather than silently downgraded, and the file on disk is
    /// byte-identical afterwards.
    #[tokio::test]
    async fn newer_schema_profile_is_refused_and_file_untouched() {
        let dir = std::env::temp_dir().join(format!("automux_test_{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();

        let mgr = ProfileManager {
            profiles_dir: dir.clone(),
        };

        let newer_version = crate::hotkey::CURRENT_SCHEMA_VERSION + 1;
        let json = format!(
            r#"{{"name":"default","macros":{{}},"engine_active":true,"schema_version":{}}}"#,
            newer_version
        );
        std::fs::write(dir.join("default.json"), &json).unwrap();
        let before = std::fs::read_to_string(dir.join("default.json")).unwrap();

        let result = mgr.load_profile("default").await;
        assert!(result.is_err(), "a newer-schema profile must be refused");
        let msg = result.unwrap_err();
        assert!(
            msg.contains(&newer_version.to_string())
                && msg.contains(&crate::hotkey::CURRENT_SCHEMA_VERSION.to_string()),
            "error must name both versions: {msg}"
        );

        let after = std::fs::read_to_string(dir.join("default.json")).unwrap();
        assert_eq!(
            before, after,
            "a refused newer-schema load must not modify the file on disk"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Task 2 / MIGR-03: extends the existing malformed-JSON guarantee to the
    /// migration path — a parse failure returns `Err` and the file on disk is
    /// byte-identical afterwards.
    #[tokio::test]
    async fn malformed_json_profile_leaves_file_untouched() {
        let dir = std::env::temp_dir().join(format!("automux_test_{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();

        let mgr = ProfileManager {
            profiles_dir: dir.clone(),
        };

        let malformed = "{ this is not valid json";
        std::fs::write(dir.join("default.json"), malformed).unwrap();
        let before = std::fs::read_to_string(dir.join("default.json")).unwrap();

        let result = mgr.load_profile("default").await;
        assert!(result.is_err(), "malformed JSON must return Err");

        let after = std::fs::read_to_string(dir.join("default.json")).unwrap();
        assert_eq!(
            before, after,
            "a failed parse must not modify the file on disk"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Task 2: an unknown extra field is ignored by serde and the profile
    /// still loads.
    #[tokio::test]
    async fn unknown_extra_field_still_loads() {
        let dir = std::env::temp_dir().join(format!("automux_test_{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();

        let mgr = ProfileManager {
            profiles_dir: dir.clone(),
        };

        let json = format!(
            r#"{{"name":"default","macros":{{}},"engine_active":true,"schema_version":{},"totally_unknown_field":"whatever"}}"#,
            crate::hotkey::CURRENT_SCHEMA_VERSION
        );
        std::fs::write(dir.join("default.json"), &json).unwrap();

        let result = mgr.load_profile("default").await;
        assert!(result.is_ok(), "unknown fields must not fail deserialize");

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Task 3 / A-05: a below-current schema_version profile triggers exactly
    /// one pre-migration backup, and a second load leaves it intact rather
    /// than overwriting it with (now-migrated) content.
    #[tokio::test]
    async fn below_current_schema_triggers_one_time_backup() {
        let dir = std::env::temp_dir().join(format!("automux_test_{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();

        let mgr = ProfileManager {
            profiles_dir: dir.clone(),
        };

        // schema_version absent → reads as 0, below current.
        let original = r#"{"name":"default","macros":{},"engine_active":true}"#;
        std::fs::write(dir.join("default.json"), original).unwrap();

        let result = mgr.load_profile("default").await;
        assert!(result.is_ok());

        let backup_path = dir.join("default.json.pre-v2.1.bak");
        assert!(backup_path.exists(), "expected a pre-migration backup file");
        let backup_contents = std::fs::read_to_string(&backup_path).unwrap();
        assert_eq!(
            backup_contents, original,
            "backup must be a copy of the pre-migration bytes"
        );

        // Tamper with the backup to prove a second load does not overwrite it.
        std::fs::write(&backup_path, "TAMPERED").unwrap();
        let result2 = mgr.load_profile("default").await;
        assert!(result2.is_ok());
        let backup_after_second_load = std::fs::read_to_string(&backup_path).unwrap();
        assert_eq!(
            backup_after_second_load, "TAMPERED",
            "a second load must not clobber an existing backup"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Task 3: a current-version profile triggers no backup write.
    #[tokio::test]
    async fn current_schema_triggers_no_backup() {
        let dir = std::env::temp_dir().join(format!("automux_test_{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();

        let mgr = ProfileManager {
            profiles_dir: dir.clone(),
        };

        let json = format!(
            r#"{{"name":"default","macros":{{}},"engine_active":true,"schema_version":{}}}"#,
            crate::hotkey::CURRENT_SCHEMA_VERSION
        );
        std::fs::write(dir.join("default.json"), &json).unwrap();

        let result = mgr.load_profile("default").await;
        assert!(result.is_ok());

        assert!(
            !dir.join("default.json.pre-v2.1.bak").exists(),
            "an already-current-version profile must not trigger a backup"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Task 3: a backup write failure is best-effort and must not turn a
    /// successful load into an error. Forced by pre-creating a directory at
    /// the backup path, so `tokio::fs::copy` fails to write there.
    #[tokio::test]
    async fn backup_write_failure_does_not_fail_load() {
        let dir = std::env::temp_dir().join(format!("automux_test_{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();

        let mgr = ProfileManager {
            profiles_dir: dir.clone(),
        };

        let original = r#"{"name":"default","macros":{},"engine_active":true}"#;
        std::fs::write(dir.join("default.json"), original).unwrap();
        // Occupy the backup path with a directory so the copy fails.
        std::fs::create_dir_all(dir.join("default.json.pre-v2.1.bak")).unwrap();

        let result = mgr.load_profile("default").await;
        assert!(
            result.is_ok(),
            "a backup failure must not fail an otherwise-successful load"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }
}
