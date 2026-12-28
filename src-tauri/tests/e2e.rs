//! Drives the built app and checks what the operating system actually receives.
//!
//! Ignored by default: it types real (unused) function keys, and on Windows it
//! replaces the user's profiles. CI runs it with
//! `AUTOMUX_BIN=<app binary> cargo test --test e2e -- --ignored --nocapture`.

#![cfg(any(target_os = "macos", target_os = "windows"))]

use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::time::{Duration, Instant};

fn wait_for(what: &str, mut condition: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(30);
    while !condition() {
        assert!(Instant::now() < deadline, "timed out waiting for: {what}");
        std::thread::sleep(Duration::from_millis(50));
    }
    eprintln!("ok: {what}");
}

/// One enabled macro that holds `hold` and presses `tap` every 50 ms.
fn seed_profile(data_dir: &Path, hold: u16, tap: u16, trigger: (u16, u64)) {
    let profiles = data_dir.join("profiles");
    std::fs::create_dir_all(&profiles).unwrap();
    let id = "11111111-1111-4111-8111-111111111111";
    let profile = serde_json::json!({
        "name": "Default", "engine_active": true, "schema_version": 1,
        "macros": { id: {
            "id": id, "name": "e2e", "interval_ms": 50, "enabled": true, "target_app": null,
            "trigger_key": trigger.0, "trigger_modifiers": trigger.1, "trigger_mode": "Pulse",
            "sequence": { "steps": [
                { "SustainedHold": { "input": { "Key": hold } } },
                { "InterleavedInterval": { "input": { "Key": tap }, "interval_ms": 50 } },
            ] },
        } },
    });
    std::fs::write(profiles.join("default.json"), profile.to_string()).unwrap();
}

/// Kills the app if an assertion fails, so a failed run leaves nothing typing.
struct App(Child);
impl Drop for App {
    fn drop(&mut self) {
        let _ = self.0.kill();
    }
}

fn app_command() -> Command {
    Command::new(PathBuf::from(std::env::var_os("AUTOMUX_BIN").expect("set AUTOMUX_BIN")))
}

#[cfg(target_os = "macos")]
#[test]
#[ignore]
fn macro_runs_toggles_and_emergency_stops() {
    use core_graphics::event::{CGEvent, CGEventFlags, CGEventTapLocation};
    use core_graphics::event_source::{CGEventSource, CGEventSourceStateID};

    #[link(name = "ApplicationServices", kind = "framework")]
    extern "C" {
        fn CGEventSourceKeyState(state: i32, key: u16) -> bool;
        fn CGEventSourceCounterForEventType(state: i32, event_type: u32) -> u32;
    }
    const COMBINED_SESSION: i32 = 0;
    const KEY_DOWN: u32 = 10;
    const Q: u16 = 12;
    const F18: u16 = 79;
    const F19: u16 = 80;
    const F20: u16 = 90;

    assert!(
        automux_lib::platform::macos::check_accessibility_permissions(false),
        "this process needs Accessibility to run the end-to-end test"
    );

    let held = || unsafe { CGEventSourceKeyState(COMBINED_SESSION, F19) };
    let presses = || unsafe { CGEventSourceCounterForEventType(COMBINED_SESSION, KEY_DOWN) };
    // Posted at the HID level, like a physical keyboard.
    let press = |key: u16, flags: CGEventFlags| {
        for down in [true, false] {
            let source = CGEventSource::new(CGEventSourceStateID::HIDSystemState).unwrap();
            let event = CGEvent::new_keyboard_event(source, key, down).unwrap();
            event.set_flags(flags);
            event.post(CGEventTapLocation::HID);
            std::thread::sleep(Duration::from_millis(30));
        }
    };

    let home = std::env::temp_dir().join(format!("automux-e2e-{}", std::process::id()));
    let data_dir = home.join("Library/Application Support/com.alvaro.automux");
    seed_profile(&data_dir, F19, F20, (F18, 0x4_0000));
    let mut app = App(app_command().env("HOME", &home).spawn().unwrap());
    std::thread::sleep(Duration::from_secs(5));
    // Macros wait while AutoMux itself is in front.
    let to_front = || Command::new("open").args(["-a", "Finder"]).status().unwrap();
    to_front();

    wait_for("macro holds its key", held);
    let before = presses();
    std::thread::sleep(Duration::from_secs(2));
    let count = presses() - before;
    eprintln!("repeating key pressed {count} times in 2 s (expected about 40)");
    // Lenient at the low end: CI Macs wake timers late.
    assert!((20..=45).contains(&count));

    press(F18, CGEventFlags::CGEventFlagControl | CGEventFlags::CGEventFlagShift);
    std::thread::sleep(Duration::from_millis(500));
    assert!(held(), "Ctrl+Shift+F18 must not trigger Ctrl+F18");
    press(F18, CGEventFlags::CGEventFlagControl);
    wait_for("hotkey stops the macro and releases the key", || !held());
    press(F18, CGEventFlags::CGEventFlagControl);
    wait_for("hotkey starts it again", held);

    press(Q, CGEventFlags::CGEventFlagCommand | CGEventFlags::CGEventFlagShift);
    wait_for("emergency stop quits the app", || app.0.try_wait().unwrap().is_some());
    wait_for("emergency stop releases the key", || !held());
    assert!(data_dir.join("emergency_stop.flag").exists());
    let _ = std::fs::remove_dir_all(home);
}

#[cfg(target_os = "windows")]
#[test]
#[ignore]
fn macro_runs_single_instance_and_releases_on_quit() {
    use windows::core::w;
    use windows::Win32::Foundation::{LPARAM, WPARAM};
    use windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
    use windows::Win32::UI::WindowsAndMessaging::{
        FindWindowW, IsIconic, PostMessageW, SetForegroundWindow, ShowWindow, SW_MINIMIZE, WM_CLOSE,
    };
    const F22: u16 = 0x85;
    const F23: u16 = 0x86;
    const F24: u16 = 0x87;

    assert!(std::env::var_os("CI").is_some(), "would replace your own AutoMux profiles");

    let state = |vk: u16| unsafe { GetAsyncKeyState(i32::from(vk)) } as u16;
    let held = || state(F23) & 0x8000 != 0;
    let window = || unsafe { FindWindowW(None, w!("AutoMux")) };

    let data_dir = PathBuf::from(std::env::var_os("APPDATA").unwrap()).join("com.alvaro.automux");
    seed_profile(&data_dir, F23, F24, (F22, 0x2));
    let mut app = App(app_command().spawn().unwrap());
    wait_for("window opens", || window().is_ok());
    std::thread::sleep(Duration::from_secs(5));

    // Macros wait while AutoMux itself is in front.
    let _notepad = App(Command::new("notepad.exe").spawn().unwrap());
    std::thread::sleep(Duration::from_secs(3));
    unsafe {
        let _ = ShowWindow(window().unwrap(), SW_MINIMIZE);
        if let Ok(notepad) = FindWindowW(w!("Notepad"), None) {
            let _ = SetForegroundWindow(notepad);
        }
    }

    wait_for("macro holds its key", held);
    // The low bit means "pressed since the last call".
    let mut count = 0;
    let end = Instant::now() + Duration::from_secs(2);
    while Instant::now() < end {
        count += u32::from(state(F24) & 1);
        std::thread::yield_now();
    }
    eprintln!("repeating key pressed {count} times in 2 s (expected about 40)");
    assert!((35..=45).contains(&count));

    let mut second = App(app_command().spawn().unwrap());
    wait_for("a second copy exits", || second.0.try_wait().unwrap().is_some());
    assert!(app.0.try_wait().unwrap().is_none(), "the first copy must keep running");
    // Polled: a lookup can miss a window that is just being restored.
    wait_for("the first copy's window is brought back", || {
        window().is_ok_and(|w| !unsafe { IsIconic(w) }.as_bool())
    });

    let mut main_window = None;
    wait_for("window can be closed", || {
        main_window = window().ok();
        main_window.is_some()
    });
    unsafe { PostMessageW(main_window, WM_CLOSE, WPARAM(0), LPARAM(0)).unwrap() };
    wait_for("closing the window quits the app", || app.0.try_wait().unwrap().is_some());
    wait_for("quitting releases the key", || !held());
}
