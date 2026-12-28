use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};

/// Identifier the observers report when AutoMux itself is the active app,
/// recognized by process id so it also holds for unbundled dev builds.
pub const SELF_APP_ID: &str = "com.alvaro.automux";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MouseButton {
    Left,
    Right,
    Center,
}

pub trait InputProvider {
    fn inject_key(&self, keycode: u16, is_down: bool);
    fn inject_mouse_click(&self, button: MouseButton, x: f64, y: f64);
    fn inject_mouse_move(&self, x: f64, y: f64);
    /// Send an individual mouse button down or up event at the current cursor position.
    /// Required for sustained holds (where down and up are separated in time).
    fn inject_mouse_button_raw(&self, button: MouseButton, is_down: bool);

    /// Flushes all inputs that were sent as "down" but haven't been released yet.
    /// Used by Emergency Stop to prevent stuck keys.
    fn flush_held_inputs(&self);
}

pub trait PlatformObserver {
    fn get_active_app(&self) -> Option<String>;
    fn start_observing(&mut self);
    fn stop_observing(&mut self);
}

// ── Held-input tracking ─────────────────────────────────────────

/// An input AutoMux has pressed and not yet released.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum HeldInput {
    Key(u16),
    Mouse(MouseButton),
}

/// Records injected presses at the injection site, so they can be released
/// when the app stops abruptly.
///
/// @safety-officer: this must not be derived from observing the event stream.
/// macOS events posted at the session level never reach our HID-level tap, so
/// a tap-fed registry stays empty and an emergency stop releases nothing.
/// Never post an event while the lock is held.
#[derive(Default)]
pub struct HeldInputs {
    held: Mutex<Option<HashSet<HeldInput>>>,
    halted: AtomicBool,
}

impl HeldInputs {
    pub const fn new() -> Self {
        Self {
            held: Mutex::new(None),
            halted: AtomicBool::new(false),
        }
    }

    fn lock(&self) -> MutexGuard<'_, Option<HashSet<HeldInput>>> {
        // A poisoned lock must not stop held keys from being released.
        self.held.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Record a press or release about to be posted. Returns false when it
    /// must not be posted: injection has been halted and this is a press.
    pub fn track(&self, input: HeldInput, is_down: bool) -> bool {
        let mut guard = self.lock();
        let held = guard.get_or_insert_default();
        if !is_down {
            held.remove(&input);
            return true;
        }
        if self.halted.load(Ordering::SeqCst) {
            return false;
        }
        held.insert(input);
        true
    }

    /// Refuse every further press. Used right before the process exits.
    pub fn halt(&self) {
        self.halted.store(true, Ordering::SeqCst);
    }

    /// Take everything currently held, leaving nothing tracked.
    pub fn drain(&self) -> Vec<HeldInput> {
        self.lock().take().into_iter().flatten().collect()
    }
}

/// Every press AutoMux has injected and not yet released.
pub static HELD_INPUTS: HeldInputs = HeldInputs::new();

/// Stop injecting for good and release everything held. Call before exiting.
///
/// Releases are posted twice: another thread may have passed the `track` check
/// and post its press just after the first round.
pub fn release_all_before_exit(release: impl Fn(HeldInput)) {
    HELD_INPUTS.halt();
    let held = HELD_INPUTS.drain();
    if held.is_empty() {
        return;
    }
    held.iter().copied().for_each(&release);
    std::thread::sleep(std::time::Duration::from_millis(20));
    held.iter().copied().for_each(&release);
}

#[cfg(target_os = "macos")]
pub mod macos;

#[cfg(target_os = "windows")]
pub mod windows;

/// @safety-officer: LLKHF_INJECTED marks a `WH_KEYBOARD_LL` event as
/// `SendInput`/`keybd_event`-synthesized. Windows' `hook_callback`
/// (`platform/windows/mod.rs`) MUST treat these identically to the macOS
/// CGEventTap's `LLMHF_INJECTED` guard (`platform/macos/observer.rs:279-281`)
/// by skipping the emergency-stop check AND hotkey matching, or a macro's
/// own injected keystroke can self-trigger a toggle or emergency stop
/// (CR-02, `.planning/todos/pending/2026-07-23-windows-hook-injected-event-filtering.md`).
///
/// Defined here in `platform/mod.rs` rather than inside `platform::windows`
/// because `pub mod windows;` above is itself gated
/// `#[cfg(target_os = "windows")]` — anything defined inside that module,
/// ungated or not, is compiled out entirely on non-Windows hosts. Living in
/// this unconditionally-compiled parent module is what makes the predicate
/// (and its `injected_filter_tests` below) actually unit-testable via plain
/// `cargo test` on this macOS host, independent of Windows cross-compile
/// target availability.
#[allow(dead_code)]
pub(crate) fn flags_indicate_injected(flags: u32) -> bool {
    // Win32 `winuser.h` constant, stable since Windows 2000 — same
    // "hardcode the stable Win32 constant with a citation comment" pattern
    // already used for MOD_ALT/MOD_CONTROL/MOD_SHIFT/MOD_WIN in
    // `platform::windows::tests::windows_mod_constants`.
    const LLKHF_INJECTED: u32 = 0x0000_0010;
    flags & LLKHF_INJECTED != 0
}

/// CR-02: `hook_callback` only compiles under `#[cfg(target_os = "windows")]`,
/// and this host has no `x86_64-pc-windows-msvc` target installed, so it
/// cannot be exercised end-to-end here. `flags_indicate_injected` was
/// extracted as a plain, host-portable `u32 -> bool` predicate specifically
/// so the fix's core logic — distinguishing SendInput-injected keystrokes
/// from real hardware input — gets real, automated regression coverage
/// regardless of Windows cross-compile availability.
/// Ask the OS for accurate timers, or stop asking. Calls must alternate.
pub fn set_precise_timers(on: bool) {
    #[cfg(target_os = "macos")]
    macos::set_precise_timers(on);
    #[cfg(target_os = "windows")]
    windows::set_precise_timers(on);
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let _ = on;
}

#[cfg(test)]
mod injected_filter_tests {
    use super::flags_indicate_injected;

    #[test]
    fn real_hardware_keydown_is_not_injected() {
        assert!(!flags_indicate_injected(0x0));
    }

    #[test]
    fn extended_key_flag_alone_is_not_injected() {
        // LLKHF_EXTENDED (0x1) is set for many real keys (arrows, numpad)
        // and must not be mistaken for LLKHF_INJECTED (0x10).
        assert!(!flags_indicate_injected(0x1));
    }

    #[test]
    fn sendinput_event_is_injected() {
        assert!(flags_indicate_injected(0x10));
    }

    #[test]
    fn injected_plus_extended_flags_still_detected() {
        assert!(flags_indicate_injected(0x11));
    }
}

#[cfg(test)]
mod held_input_tests {
    use super::{HeldInput, HeldInputs, MouseButton};

    #[test]
    fn drain_returns_only_unreleased_inputs_once() {
        let inputs = HeldInputs::new();
        assert!(inputs.track(HeldInput::Key(3), true));
        assert!(inputs.track(HeldInput::Mouse(MouseButton::Right), true));
        assert!(inputs.track(HeldInput::Key(3), false));
        assert_eq!(inputs.drain(), vec![HeldInput::Mouse(MouseButton::Right)]);
        assert!(inputs.drain().is_empty());
    }

    #[test]
    fn halt_blocks_presses_but_never_releases() {
        let inputs = HeldInputs::new();
        inputs.halt();
        assert!(!inputs.track(HeldInput::Key(3), true));
        assert!(inputs.track(HeldInput::Key(3), false));
        assert!(inputs.drain().is_empty());
    }
}
