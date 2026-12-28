//! In-app updates, from the signed files of the latest GitHub release.

use serde::Serialize;
use std::sync::Mutex;
use tauri::{command, AppHandle, Emitter, State};
use tauri_plugin_updater::{Update, UpdaterExt};

/// The update found by the last check, kept for `install_update`.
#[derive(Default)]
pub struct PendingUpdate(Mutex<Option<Update>>);

#[derive(Clone, Serialize)]
pub struct UpdateInfo {
    version: String,
    notes: Option<String>,
}

#[derive(Clone, Serialize)]
struct Progress {
    downloaded: u64,
    total: Option<u64>,
}

/// Look for a newer version. `None` means this is the latest one.
#[command]
pub async fn check_for_update(
    app: AppHandle,
    pending: State<'_, PendingUpdate>,
) -> Result<Option<UpdateInfo>, String> {
    let updater = app
        .updater_builder()
        .timeout(std::time::Duration::from_secs(30))
        // Also for the download, which has no overall limit: give up if it stalls.
        .configure_client(|client| client.read_timeout(std::time::Duration::from_secs(30)))
        // On Windows the installer ends this process without the usual exit event.
        .on_before_exit(crate::platform::release_held_before_exit)
        .build()
        .map_err(|e| e.to_string())?;
    let update = updater.check().await.map_err(|e| e.to_string())?;
    let info = update
        .as_ref()
        .map(|u| UpdateInfo { version: u.version.clone(), notes: u.body.clone() });
    *pending.0.lock().unwrap_or_else(|e| e.into_inner()) = update;
    Ok(info)
}

/// Download the update, check its signature, install it and restart. Reports
/// `update-progress` events. Only returns if something went wrong, in which case
/// this version keeps running.
#[command]
pub async fn install_update(
    app: AppHandle,
    pending: State<'_, PendingUpdate>,
) -> Result<(), String> {
    let update = pending.0.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let mut update = update.ok_or("There is no update to install.")?;
    // The limit for the check would cut off the download on a slow connection.
    update.timeout = None;
    let mut downloaded = 0;
    let bytes = update
        .download(
            |chunk, total| {
                downloaded += chunk as u64;
                let _ = app.emit("update-progress", Progress { downloaded, total });
            },
            || {},
        )
        .await
        .map_err(|e| format!("The download failed: {e}"))?;
    if let Err(e) = update.install(bytes) {
        // On Windows, input was already stopped for the exit.
        crate::platform::HELD_INPUTS.resume();
        return Err(format!("The update could not be installed: {e}"));
    }
    app.restart() // Goes through the exit event, which releases held inputs.
}
