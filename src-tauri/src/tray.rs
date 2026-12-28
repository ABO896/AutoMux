//! The menu bar (macOS) or notification area (Windows) icon.

use crate::state::{Intent, StateManager};
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager, Wry};

struct EngineItem(CheckMenuItem<Wry>);

pub fn show_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
}

pub fn create(app: &AppHandle) -> tauri::Result<()> {
    let show = MenuItem::with_id(app, "show", "Show AutoMux", true, None::<&str>)?;
    let engine = CheckMenuItem::with_id(app, "engine", "AutoMux is on", true, true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Quit AutoMux", true, None::<&str>)?;
    let separator = PredefinedMenuItem::separator(app)?;
    let menu = Menu::with_items(app, &[&show, &engine, &separator, &quit])?;
    app.manage(EngineItem(engine));

    let tray = TrayIconBuilder::with_id("main")
        .tooltip("AutoMux")
        .menu(&menu)
        // macOS menu bar icons open their menu on any click. On Windows a left
        // click is expected to bring the app back.
        .show_menu_on_left_click(cfg!(target_os = "macos"))
        .on_menu_event(|app, event| match event.id.as_ref() {
            "show" => show_window(app),
            "engine" => {
                let manager = app.state::<StateManager>().inner().clone();
                tauri::async_runtime::spawn(async move {
                    let _ = manager.send_intent(Intent::ToggleEngineHotkey).await;
                });
            }
            "quit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                if cfg!(target_os = "windows") {
                    show_window(tray.app_handle());
                }
            }
        });

    // A template image: macOS recolours it to suit the menu bar.
    #[cfg(target_os = "macos")]
    let tray = tray.icon(tauri::include_image!("icons/tray-template.png")).icon_as_template(true);
    #[cfg(not(target_os = "macos"))]
    let tray = match app.default_window_icon() {
        Some(icon) => tray.icon(icon.clone()),
        None => tray,
    };
    tray.build(app)?;
    Ok(())
}

/// Keep the menu's check mark right.
///
/// @safety-officer: called by the StateActor, which also injects all input, so it
/// must never wait for the main thread: an open menu can keep that busy for as
/// long as the user likes.
pub fn show_engine_state(app: &AppHandle, on: bool) {
    static SHOWN: AtomicBool = AtomicBool::new(true);
    if SHOWN.swap(on, Ordering::Relaxed) == on {
        return;
    }
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || {
        if let Some(item) = handle.try_state::<EngineItem>() {
            let _ = item.0.set_checked(on);
        }
    });
}
