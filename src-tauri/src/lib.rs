pub mod hotkey;
pub mod ipc;
pub mod persistence;
pub mod platform;
pub mod scheduler;
pub mod settings;
pub mod state;
pub mod tray;
pub mod update;

use persistence::ProfileManager;
use scheduler::{Scheduler, SchedulerIntent};
use state::{Intent, StateActor, StateManager};
use std::sync::Arc;
use tauri::Manager;
use tokio::sync::mpsc;

#[cfg(target_os = "macos")]
use platform::macos::MacPlatformObserver;
use platform::PlatformObserver;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let builder = tauri::Builder::default();

    // Two copies would both react to every hotkey and overwrite each other's
    // profile. macOS already refuses to open a second one. Must be registered
    // first, so a second copy exits before it sets anything up.
    #[cfg(target_os = "windows")]
    let builder = builder.plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
        tray::show_window(app);
    }));

    builder
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                // Without the icon there would be no way back to a hidden window.
                if settings::close_to_tray() && window.app_handle().tray_by_id("main").is_some() {
                    api.prevent_close();
                    let _ = window.hide();
                }
            }
        })
        .setup(|app| {
            let (state_tx, state_rx) = mpsc::channel::<Intent>(100);
            let (sched_tx, sched_rx) = mpsc::channel::<SchedulerIntent>(100);
            // Two-Phase Dispatch channel: Scheduler → StateActor
            let (action_tx, action_rx) = mpsc::channel::<scheduler::ActionReady>(1024);

            // ── Task 5.1: Initialize ProfileManager ──
            let profile_mgr = Arc::new(ProfileManager::from_app_handle(app.handle())?);
            app.manage(profile_mgr.clone());
            let settings_store = settings::SettingsStore::new(app.path().app_data_dir()?);
            app.manage(ipc::FullSize::default());
            app.manage(update::PendingUpdate::default());

            // ── Startup Restoration (RELY-04) ──
            // The first intent queued, so the UI's initial get_state sees the result.
            let after_emergency_stop = persistence::init_emergency_stop_flag(app.handle());
            state_tx
                .try_send(Intent::RestoreSession { after_emergency_stop })
                .map_err(|e| e.to_string())?;

            // Spawn Scheduler (single async task — no per-macro spawns)
            let scheduler = Scheduler::new(sched_rx, action_tx);
            tauri::async_runtime::spawn(async move {
                scheduler.run().await;
            });

            // Spawn the State Actor
            let app_handle = app.handle().clone();
            let actor = StateActor::new(state_rx, sched_tx, action_rx, app_handle, profile_mgr, settings_store);
            tauri::async_runtime::spawn(async move {
                actor.run().await;
            });

            // Make the sender available to Tauri commands
            let state_manager = StateManager::new(state_tx.clone());
            app.manage(state_manager);
            // Not worth failing to start over.
            if let Err(e) = tray::create(app.handle()) {
                eprintln!("[Tray] could not create the icon: {e}");
            }

            // Wire the state sender into the platform observer so
            // the callback can dispatch Intents.
            #[cfg(target_os = "macos")]
            {
                platform::macos::observer::set_state_tx(state_tx);
                let mut observer = MacPlatformObserver::new();
                observer.start_observing();
                platform::macos::observer::spawn_tap_watchdog();
                // Observer is owned by Tauri managed state for full app lifetime (SAFE-02).
                app.manage(observer);
            }
            #[cfg(target_os = "windows")]
            {
                platform::windows::set_state_tx(state_tx);
                let mut observer = platform::windows::WindowsPlatformObserver::new();
                observer.start_observing();
                // Observer is long-lived; it does not implement Drop.
            }

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            ipc::add_macro,
            ipc::remove_macro,
            ipc::set_macro_enabled,
            ipc::set_macro_target_app,
            ipc::get_state,
            ipc::get_active_app,
            ipc::bind_hotkey,
            ipc::unbind_hotkey,
            ipc::toggle_engine,
            ipc::set_capture_active,
            ipc::update_settings,
            ipc::get_cursor_position,
            ipc::set_mini_mode,
            update::check_for_update,
            update::install_update,
            ipc::request_accessibility,
            ipc::request_input_monitoring,
            ipc::check_accessibility,
            ipc::get_accessibility_details,
            ipc::set_macro_sequence,
            ipc::update_step_interval,
            ipc::save_profile,
            ipc::load_profile,
            ipc::delete_profile,
            ipc::list_profiles,
            ipc::list_running_apps,
            ipc::set_macro_trigger_key,
            ipc::update_macro,
            ipc::check_input_monitoring,
            ipc::get_tcc_identity_status,
            #[cfg(debug_assertions)]
            ipc::get_debug_action_drop_count,
        ])
        .build(tauri::generate_context!())
        .expect("error while running tauri application")
        .run(|_app, event| match event {
            // Quitting while a Hold macro runs must not leave its key held down.
            tauri::RunEvent::Exit => platform::release_held_before_exit(),
            // The Dock icon was clicked while the window is hidden.
            #[cfg(target_os = "macos")]
            tauri::RunEvent::Reopen { has_visible_windows: false, .. } => tray::show_window(_app),
            _ => {}
        });
}
