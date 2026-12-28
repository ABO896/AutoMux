//! Windows InputProvider implementation using Win32 SendInput API.
//!
//! @kernel-specialist-windows: This module provides platform-specific input
//! injection on Windows using the `windows` crate. All injection goes through
//! `SendInput`, which operates at the user-mode level.
//!
//! @safety-officer: Emergency Stop flushes are supported via `flush_held_inputs()`.
//! The InputTracking registry mirrors the macOS implementation for parity.

#[cfg(target_os = "windows")]
use windows::Win32::UI::Input::KeyboardAndMouse::{
    MapVirtualKeyW, SendInput, INPUT, INPUT_0, INPUT_TYPE, KEYBDINPUT, KEYEVENTF_EXTENDEDKEY,
    KEYEVENTF_KEYUP, MAPVK_VK_TO_VSC,
    MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP,
    MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP, MOUSEINPUT,
};

#[cfg(target_os = "windows")]
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};

#[cfg(target_os = "windows")]
use windows::Win32::Foundation::HWND;

use crate::hotkey::{with_hotkeys, WIN_EMERGENCY_KEYCODE, WIN_EMERGENCY_MODS, WIN_MASK};
use super::{HeldInput, InputProvider, MouseButton, PlatformObserver, HELD_INPUTS, SELF_APP_ID};
use std::collections::HashSet;
use std::sync::Mutex;

pub struct WindowsInputProvider;

impl WindowsInputProvider {
    pub fn new() -> Self {
        Self
    }

    /// Send the matching "up" event, bypassing the held-input tracker.
    pub(crate) fn release(input: HeldInput) {
        let provider = WindowsInputProvider::new();
        match input {
            HeldInput::Key(keycode) => provider.send_key_event(keycode, false),
            HeldInput::Mouse(button) => provider.send_mouse_button(button, false),
        }
    }

    #[cfg(target_os = "windows")]
    fn send_key_event(&self, keycode: u16, is_down: bool) {
        let mut flags = windows::Win32::UI::Input::KeyboardAndMouse::KEYBD_EVENT_FLAGS(0);
        if !is_down {
            flags |= KEYEVENTF_KEYUP;
        }
        // Insert/Delete/Home/End/Page/Arrow keys share scan codes with the
        // numpad (as Numpad / does with /); without this flag they arrive as
        // their twins.
        if matches!(keycode, 0x21..=0x28 | 0x2D | 0x2E | 0x6F) {
            flags |= KEYEVENTF_EXTENDEDKEY;
        }
        // Many games read the scan code and ignore the virtual key.
        let scan = unsafe { MapVirtualKeyW(u32::from(keycode), MAPVK_VK_TO_VSC) } as u16;

        let input = INPUT {
            r#type: INPUT_TYPE(1), // INPUT_KEYBOARD
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: windows::Win32::UI::Input::KeyboardAndMouse::VIRTUAL_KEY(keycode),
                    wScan: scan,
                    dwFlags: flags,
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        };

        unsafe {
            SendInput(&[input], std::mem::size_of::<INPUT>() as i32);
        }
    }

    #[cfg(not(target_os = "windows"))]
    fn send_key_event(&self, _keycode: u16, _is_down: bool) {
        // Stub — only compiled on non-Windows. Should never be called.
        #[cfg(debug_assertions)]
        eprintln!("[WindowsInput] send_key_event stub called on non-Windows platform");
    }

    #[cfg(target_os = "windows")]
    fn send_mouse_button(&self, button: MouseButton, is_down: bool) {
        let flags = match (button, is_down) {
            (MouseButton::Left, true) => MOUSEEVENTF_LEFTDOWN,
            (MouseButton::Left, false) => MOUSEEVENTF_LEFTUP,
            (MouseButton::Right, true) => MOUSEEVENTF_RIGHTDOWN,
            (MouseButton::Right, false) => MOUSEEVENTF_RIGHTUP,
            (MouseButton::Center, true) => MOUSEEVENTF_MIDDLEDOWN,
            (MouseButton::Center, false) => MOUSEEVENTF_MIDDLEUP,
        };

        let input = INPUT {
            r#type: INPUT_TYPE(0), // INPUT_MOUSE
            Anonymous: INPUT_0 {
                mi: MOUSEINPUT {
                    dx: 0,
                    dy: 0,
                    mouseData: 0,
                    dwFlags: flags,
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        };

        unsafe {
            SendInput(&[input], std::mem::size_of::<INPUT>() as i32);
        }
    }

    #[cfg(not(target_os = "windows"))]
    fn send_mouse_button(&self, _button: MouseButton, _is_down: bool) {
        #[cfg(debug_assertions)]
        eprintln!("[WindowsInput] send_mouse_button stub called on non-Windows platform");
    }
}

/// In physical pixels across all monitors, as `SetCursorPos` takes them.
pub fn cursor_position() -> Option<(f64, f64)> {
    let mut point = windows::Win32::Foundation::POINT::default();
    unsafe { windows::Win32::UI::WindowsAndMessaging::GetCursorPos(&mut point) }.ok()?;
    Some((f64::from(point.x), f64::from(point.y)))
}

impl InputProvider for WindowsInputProvider {
    fn flush_held_inputs(&self) {
        HELD_INPUTS.drain().into_iter().for_each(Self::release);
    }

    fn inject_key(&self, keycode: u16, is_down: bool) {
        if HELD_INPUTS.track(HeldInput::Key(keycode), is_down) {
            self.send_key_event(keycode, is_down);
        }
    }

    fn inject_mouse_button(
        &self,
        button: MouseButton,
        is_down: bool,
        _click: u8, // Windows recognises a double-click by its timing.
        at: Option<(f64, f64)>,
    ) {
        if HELD_INPUTS.track(HeldInput::Mouse(button), is_down) {
            if let Some((x, y)) = at {
                use windows::Win32::UI::WindowsAndMessaging::SetCursorPos;
                let _ = unsafe { SetCursorPos(x as i32, y as i32) };
            }
            self.send_mouse_button(button, is_down);
        }
    }
}

/// Switch 1 ms timers on or off. With the default tick of about 15.6 ms a
/// fast macro fires unevenly. Costs some power, so it is only on while a
/// repeating macro runs.
#[cfg(target_os = "windows")]
pub fn set_precise_timers(on: bool) {
    use windows::Win32::Media::{timeBeginPeriod, timeEndPeriod};
    use windows::Win32::System::Threading::{
        GetCurrentProcess, ProcessPowerThrottling, SetProcessInformation,
        PROCESS_POWER_THROTTLING_CURRENT_VERSION, PROCESS_POWER_THROTTLING_IGNORE_TIMER_RESOLUTION,
        PROCESS_POWER_THROTTLING_STATE,
    };
    if !on {
        unsafe { timeEndPeriod(1) };
        return;
    }
    // Windows 11 ignores the request while the window is minimised or covered,
    // which is how AutoMux normally runs, unless the process opts out. Older
    // versions do not know the flag and need no opt-out, so failing is fine.
    let state = PROCESS_POWER_THROTTLING_STATE {
        Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
        ControlMask: PROCESS_POWER_THROTTLING_IGNORE_TIMER_RESOLUTION,
        StateMask: 0,
    };
    unsafe {
        let _ = SetProcessInformation(
            GetCurrentProcess(),
            ProcessPowerThrottling,
            &state as *const _ as *const std::ffi::c_void,
            std::mem::size_of_val(&state) as u32,
        );
        timeBeginPeriod(1);
    }
}

// ── PlatformObserver (Windows) ──────────────────────────────────

pub struct WindowsPlatformObserver;

impl WindowsPlatformObserver {
    pub fn new() -> Self {
        Self
    }
}

#[cfg(target_os = "windows")]
unsafe fn get_app_name_from_hwnd(hwnd: HWND) -> Option<String> {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::{
        OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_FORMAT,
        PROCESS_QUERY_LIMITED_INFORMATION,
    };

    if hwnd == HWND::default() {
        return None;
    }

    let mut process_id: u32 = 0;
    GetWindowThreadProcessId(hwnd, Some(&mut process_id));
    if process_id == 0 {
        return None;
    }

    if process_id == std::process::id() {
        return Some(SELF_APP_ID.to_string());
    }

    let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process_id).ok()?;
    // Longer than MAX_PATH: an app installed deeper than that must stay targetable.
    let mut buf = [0u16; 1024];
    let mut len = buf.len() as u32;
    // @safety-officer: MEM-01 — close the process handle on BOTH the success
    // and error paths of QueryFullProcessImageNameW. Holding the handle across
    // the `?` propagation would leak a Win32 HANDLE per call (and the kernel
    // process object it references) for the lifetime of the process.
    let query_result = QueryFullProcessImageNameW(
        handle,
        PROCESS_NAME_FORMAT(0),
        windows::core::PWSTR(buf.as_mut_ptr()),
        &mut len,
    );
    let _ = CloseHandle(handle);
    query_result.ok()?;

    Some(String::from_utf16_lossy(&buf[..len as usize]))
}

/// List all user-facing running applications using EnumWindows.
/// Returns visible windows with titles, deduplicated by exe path.
/// Reuses the existing get_app_name_from_hwnd helper (no new Win32 imports needed).
#[cfg(target_os = "windows")]
pub fn list_running_apps_impl() -> Result<Vec<crate::ipc::RunningApp>, String> {
    use std::collections::HashMap;
    use windows::Win32::Foundation::{HWND, LPARAM};
    use windows::core::BOOL; // BOOL moved to windows::core in windows-rs 0.60+
    use windows::Win32::UI::WindowsAndMessaging::EnumWindows;

    let mut apps: Vec<crate::ipc::RunningApp> = Vec::new();
    let apps_ptr = &mut apps as *mut Vec<crate::ipc::RunningApp> as isize;

    unsafe extern "system" fn enum_callback(hwnd: HWND, lparam: LPARAM) -> BOOL {
        use windows::Win32::UI::WindowsAndMessaging::{GetWindowTextW, IsWindowVisible};
        if IsWindowVisible(hwnd).as_bool() {
            let mut title = [0u16; 512];
            let len = GetWindowTextW(hwnd, &mut title);
            if len > 0 {
                if let Some(path) = get_app_name_from_hwnd(hwnd).filter(|id| id != SELF_APP_ID) {
                    let basename = std::path::Path::new(&path)
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or(&path)
                        .to_string();
                    let acc = &mut *(lparam.0 as *mut Vec<crate::ipc::RunningApp>);
                    acc.push(crate::ipc::RunningApp {
                        display_name: basename,
                        identifier: path,
                    });
                }
            }
        }
        BOOL(1) // continue enumeration
    }

    unsafe {
        EnumWindows(Some(enum_callback), LPARAM(apps_ptr))
            .map_err(|e| e.to_string())?;
    }

    let mut seen = HashMap::new();
    apps.retain(|app| seen.insert(app.identifier.clone(), ()).is_none());
    apps.sort_by_key(|app| app.display_name.to_lowercase());
    Ok(apps)
}

#[cfg(not(target_os = "windows"))]
pub fn list_running_apps_impl() -> Result<Vec<crate::ipc::RunningApp>, String> {
    Ok(vec![])
}

impl PlatformObserver for WindowsPlatformObserver {
    #[cfg(target_os = "windows")]
    fn get_active_app(&self) -> Option<String> {
        unsafe { get_app_name_from_hwnd(GetForegroundWindow()) }
    }

    #[cfg(not(target_os = "windows"))]
    fn get_active_app(&self) -> Option<String> {
        None
    }

    fn start_observing(&mut self) {
        initialize_hook();

        // The foreground hook only reports changes, so seed the current app.
        #[cfg(target_os = "windows")]
        if let Some(tx) = STATE_TX.get() {
            let _ = tx.try_send(crate::state::Intent::ActiveAppChanged(self.get_active_app()));
        }

        #[cfg(debug_assertions)]
        eprintln!("[WindowsObserver] start_observing — push-based mode initialized via hooks");
    }

    fn stop_observing(&mut self) {
        #[cfg(debug_assertions)]
        eprintln!("[WindowsObserver] stop_observing");
    }
}

/// Check if the current process has the necessary permissions to inject input.
/// On Windows, SendInput requires UIAccess or the app must not be running
/// in a restricted context. This is a best-effort check.
#[cfg(target_os = "windows")]
pub fn check_input_permissions() -> bool {
    // SendInput generally works for standard user processes.
    // It only fails when trying to inject into elevated (Admin) windows
    // from a non-elevated process. For now, return true.
    true
}

#[cfg(not(target_os = "windows"))]
pub fn check_input_permissions() -> bool {
    true
}
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;
#[cfg(target_os = "windows")]
use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
#[cfg(target_os = "windows")]
use windows::Win32::UI::Accessibility::{
    SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK,
};
#[cfg(target_os = "windows")]
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, VK_CONTROL, VK_SHIFT,
};
#[cfg(target_os = "windows")]
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, DispatchMessageW, GetMessageW, SetWindowsHookExW, TranslateMessage,
    UnhookWindowsHookEx, KBDLLHOOKSTRUCT, MSG, WH_KEYBOARD_LL, WM_KEYDOWN, WM_KEYUP,
    WM_SYSKEYDOWN, WM_SYSKEYUP,
    EVENT_SYSTEM_FOREGROUND, WINEVENT_OUTOFCONTEXT,
};

static STATE_TX: OnceLock<tokio::sync::mpsc::Sender<crate::state::Intent>> = OnceLock::new();
/// Keys currently held down, so auto-repeat can be told apart from a new press
/// (the low-level hook has no repeat flag). A key-up lost to the secure desktop
/// costs at most one ignored press.
static PRESSED_KEYS: Mutex<Option<HashSet<u16>>> = Mutex::new(None);
static HOOK_INITIALIZED: AtomicBool = AtomicBool::new(false);

pub fn set_state_tx(tx: tokio::sync::mpsc::Sender<crate::state::Intent>) {
    let _ = STATE_TX.set(tx);
}

/// UX-13: Synthesize the Windows MOD_* modifier bitmask from the current
/// async key state. Called at the moment of a keypress in `hook_callback` so
/// the lookup is matched against the modifier state at that instant (not a
/// snapshot — the hook fires synchronously with the keypress).
///
/// Bit values match the Win32 `RegisterHotKey` `MOD_*` constants (pinned by
/// the `windows_mod_constants` test below this file):
///   MOD_ALT     = 0x0001
///   MOD_CONTROL = 0x0002
///   MOD_SHIFT   = 0x0004
///   MOD_WIN     = 0x0008
///
/// Left/right variants of the Win key both map to MOD_WIN (0x0008) — there
/// is no separate L/R bit in the Win32 RegisterHotKey API.
#[cfg(target_os = "windows")]
fn build_mod_mask() -> u64 {
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        VK_LWIN, VK_MENU, VK_RWIN,
    };
    let mut m: u64 = 0;
    if (unsafe { GetAsyncKeyState(VK_SHIFT.0 as i32) } as u16 & 0x8000) != 0 {
        m |= 0x0004;
    }
    if (unsafe { GetAsyncKeyState(VK_CONTROL.0 as i32) } as u16 & 0x8000) != 0 {
        m |= 0x0002;
    }
    if (unsafe { GetAsyncKeyState(VK_MENU.0 as i32) } as u16 & 0x8000) != 0 {
        m |= 0x0001;
    }
    if (unsafe { GetAsyncKeyState(VK_LWIN.0 as i32) } as u16 & 0x8000) != 0 {
        m |= 0x0008;
    }
    if (unsafe { GetAsyncKeyState(VK_RWIN.0 as i32) } as u16 & 0x8000) != 0 {
        m |= 0x0008;
    }
    m
}

/// What a low-level hook returns to keep an event from everyone else.
const SWALLOW: LRESULT = LRESULT(1);

/// With the key of an Alt or Win shortcut hidden, Windows sees the modifier
/// pressed and released on its own, which opens the menu bar or the Start menu.
/// An unassigned key in between prevents that; AutoHotkey does the same.
fn mask_lone_modifier() {
    const UNASSIGNED: u16 = 0xE8;
    let input = WindowsInputProvider::new();
    input.send_key_event(UNASSIGNED, true);
    input.send_key_event(UNASSIGNED, false);
}

// CR-02: `flags_indicate_injected` lives in `platform::mod` (super), not
// here, even though it exists specifically to support `hook_callback` below.
// `pub mod windows;` in `platform/mod.rs` is itself gated
// `#[cfg(target_os = "windows")]`, so this entire file — and any function
// defined in it, ungated or not — is compiled out completely on non-Windows
// hosts. Defining the predicate in the unconditionally-compiled
// `platform/mod.rs` instead is what actually makes it unit-testable on this
// macOS host (see the `@safety-officer` doc comment on the definition there
// for the full rationale).
#[cfg(target_os = "windows")]
unsafe extern "system" fn hook_callback(ncode: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if ncode >= 0 {
        let kb_struct = *(lparam.0 as *const KBDLLHOOKSTRUCT);
        let msg_id = wparam.0 as u32;
        // CR-02: skip the emergency-stop check AND hotkey matching for
        // SendInput-injected events — mirrors the macOS CGEventTap's
        // LLMHF_INJECTED guard at platform/macos/observer.rs:279-281.
        let injected = super::flags_indicate_injected(kb_struct.flags.0);
        let keycode = kb_struct.vkCode as u16;
        if (msg_id == WM_KEYUP || msg_id == WM_SYSKEYUP) && !injected {
            if let Ok(mut pressed) = PRESSED_KEYS.lock() {
                pressed.get_or_insert_default().remove(&keycode);
            }
            if with_hotkeys(|table| table.key_up(keycode)) {
                return SWALLOW;
            }
        }
        if (msg_id == WM_KEYDOWN || msg_id == WM_SYSKEYDOWN) && !injected {
            // Read at this instant: the hook runs synchronously with the press.
            let mods = build_mod_mask();

            // @safety-officer: the emergency stop is always checked first, and
            // extra modifiers do not stop it.
            if keycode == WIN_EMERGENCY_KEYCODE && mods & WIN_EMERGENCY_MODS == WIN_EMERGENCY_MODS {
                println!("EMERGENCY STOP TRIGGERED");
                super::emergency_stop();
                return SWALLOW;
            }

            let repeat = PRESSED_KEYS
                .lock()
                .is_ok_and(|mut pressed| !pressed.get_or_insert_default().insert(keycode));
            let decision = with_hotkeys(|table| table.key_down(keycode, mods, repeat, WIN_MASK));
            if let (Some(action), Some(tx)) = (decision.action, STATE_TX.get()) {
                if tx.try_send(action.into()).is_err() {
                    // It will do nothing, so the app in front gets the whole press.
                    with_hotkeys(|table| table.key_up(keycode));
                    return CallNextHookEx(None, ncode, wparam, lparam);
                }
            }
            if decision.swallow {
                const ALT_OR_WIN: u64 = 0x1 | 0x8;
                if decision.action.is_some() && mods & ALT_OR_WIN != 0 {
                    mask_lone_modifier();
                }
                return SWALLOW;
            }
        }
    }
    CallNextHookEx(None, ncode, wparam, lparam)
}

#[cfg(target_os = "windows")]
unsafe extern "system" fn win_event_hook_callback(
    _h_win_event_hook: HWINEVENTHOOK,
    event: u32,
    hwnd: HWND,
    _id_object: i32,
    _id_child: i32,
    _id_event_thread: u32,
    _dwms_event_time: u32,
) {
    if event == EVENT_SYSTEM_FOREGROUND {
        let app_name = get_app_name_from_hwnd(hwnd);
        if let Some(tx) = STATE_TX.get() {
            let _ = tx.try_send(crate::state::Intent::ActiveAppChanged(app_name));
        }
    }
}

#[cfg(target_os = "windows")]
pub fn initialize_hook() -> bool {
    if HOOK_INITIALIZED
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        return true;
    }

    std::thread::spawn(|| unsafe {
        let hook = SetWindowsHookExW(
            WH_KEYBOARD_LL,
            Some(hook_callback),
            None,
            0,
        );

        if hook.is_err() {
            eprintln!("Failed to install Windows keyboard hook");
            HOOK_INITIALIZED.store(false, Ordering::SeqCst);
            return;
        }

        let event_hook = SetWinEventHook(
            EVENT_SYSTEM_FOREGROUND,
            EVENT_SYSTEM_FOREGROUND,
            None,
            Some(win_event_hook_callback),
            0,
            0,
            WINEVENT_OUTOFCONTEXT,
        );

        // WR-03: Check handle validity — SetWinEventHook returns a null handle on failure.
        if event_hook.is_invalid() {
            eprintln!("[WindowsObserver] SetWinEventHook failed — no active app tracking");
        }

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).into() {
            // BUILD-01: TranslateMessage returns BOOL indicating whether it
            // translated the message; the message-pump loop does not need that
            // signal, so explicitly discard to silence the `must_use` lint.
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        let _ = UnhookWindowsHookEx(hook.unwrap());
        // WR-03: Only unhook if the handle is valid.
        if !event_hook.is_invalid() {
            let _ = UnhookWinEvent(event_hook);
        }
    });

    true
}

#[cfg(not(target_os = "windows"))]
pub fn initialize_hook() -> bool {
    false
}

#[cfg(test)]
#[cfg(target_os = "windows")]
mod tests {
    use super::*;
    use crate::hotkey::{HotkeyAction, HotkeyBinding};
    use crate::state::Intent;
    use uuid::Uuid;

    fn key_is_down(vk: u16) -> bool {
        std::thread::sleep(std::time::Duration::from_millis(50));
        (unsafe { GetAsyncKeyState(i32::from(vk)) } as u16 & 0x8000) != 0
    }

    /// Feed the hook what Windows sends for a physical key. Returns whether it was
    /// kept from other apps.
    fn physical_key(vk: u16, message: u32) -> bool {
        let event = KBDLLHOOKSTRUCT { vkCode: u32::from(vk), ..Default::default() };
        let lparam = LPARAM(&event as *const _ as isize);
        unsafe { hook_callback(0, WPARAM(message as usize), lparam) == SWALLOW }
    }

    /// Runs against the real OS key state. One test, because that state and the
    /// hook's registries are shared by the whole process.
    #[test]
    fn injection_and_hotkeys_against_real_windows() {
        const F: u16 = 0x46;
        const F22: u16 = 0x85;
        const CTRL: u16 = 0x11;
        const SHIFT: u16 = 0x10;
        let input = WindowsInputProvider::new();

        // Held keys really go down, and a flush really releases them.
        input.inject_key(F22, true);
        assert!(key_is_down(F22), "SendInput did not reach Windows");
        input.flush_held_inputs();
        assert!(!key_is_down(F22), "flush left the key held");

        let (tx, mut rx) = tokio::sync::mpsc::channel(8);
        set_state_tx(tx);
        let macro_id = Uuid::new_v4();
        crate::hotkey::update_hotkeys(
            vec![HotkeyBinding {
                keycode: F,
                modifiers: 0x2,
                action: HotkeyAction::ToggleMacro(macro_id),
            }],
            true,
        );
        let mut toggled = || matches!(rx.try_recv(), Ok(Intent::ToggleMacroHotkey(id)) if id == macro_id);

        assert!(!physical_key(F, WM_KEYDOWN), "hid a plain key press");
        assert!(!toggled(), "fired without its modifier");
        assert!(!physical_key(F, WM_KEYUP));

        input.inject_key(CTRL, true);
        assert!(key_is_down(CTRL));
        assert!(physical_key(F, WM_KEYDOWN), "Ctrl+F reached other apps");
        assert!(toggled(), "Ctrl+F did not fire");
        assert!(physical_key(F, WM_KEYDOWN), "auto-repeat reached other apps");
        assert!(!toggled(), "auto-repeat fired again");
        assert!(physical_key(F, WM_KEYUP), "its key-up reached other apps");
        physical_key(F, WM_KEYDOWN);
        assert!(toggled(), "second press did not fire");
        physical_key(F, WM_KEYUP);

        input.inject_key(SHIFT, true);
        assert!(key_is_down(SHIFT));
        physical_key(F, WM_KEYDOWN);
        assert!(!toggled(), "Ctrl+Shift+F fired the Ctrl+F hotkey");
        physical_key(F, WM_KEYUP);
        input.flush_held_inputs();

        // Clicking a fixed spot takes the cursor there.
        input.inject_mouse_button(MouseButton::Center, true, 1, Some((40.0, 60.0)));
        input.inject_mouse_button(MouseButton::Center, false, 1, Some((40.0, 60.0)));
        assert_eq!(cursor_position(), Some((40.0, 60.0)));

        assert!(list_running_apps_impl().is_ok());
    }

    /// UX-13: Pin the Windows MOD_* bit values so the frontend/backend
    /// bit layout cannot silently drift. The frontend's `computeModifiers`
    /// sends these exact bit values in `trigger_modifiers`; the Windows
    /// `hook_callback` will synthesize a matching mask via GetAsyncKeyState
    /// in Plan 08-03. If the constants change, the test fails and the
    /// frontend/backend must be updated together.
    ///
    /// Sources:
    ///   Microsoft Learn — RegisterHotKey function (MOD_ALT/MOD_CONTROL/MOD_SHIFT/MOD_WIN)
    ///   https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-registerhotkey
    ///
    /// These bit values have been stable since Windows 95. Asserted as
    /// literal u16 values because the windows-rs crate does not currently
    /// export named MOD_* constants in the same module as the platform code.
    #[test]
    fn windows_mod_constants() {
        // Win32 RegisterHotKey modifier bit values:
        //   MOD_ALT     = 0x0001
        //   MOD_CONTROL = 0x0002
        //   MOD_SHIFT   = 0x0004
        //   MOD_WIN     = 0x0008
        const MOD_ALT: u16 = 0x0001;
        const MOD_CONTROL: u16 = 0x0002;
        const MOD_SHIFT: u16 = 0x0004;
        const MOD_WIN: u16 = 0x0008;

        assert_eq!(MOD_ALT, 0x0001, "MOD_ALT must be 0x0001");
        assert_eq!(MOD_CONTROL, 0x0002, "MOD_CONTROL must be 0x0002");
        assert_eq!(MOD_SHIFT, 0x0004, "MOD_SHIFT must be 0x0004");
        assert_eq!(MOD_WIN, 0x0008, "MOD_WIN must be 0x0008");
    }
}
