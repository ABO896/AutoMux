use crate::hotkey::{with_hotkeys, MAC_EMERGENCY_KEYCODE, MAC_EMERGENCY_MODS, MAC_MASK};
use crate::platform::PlatformObserver;
use core_foundation::runloop::{CFRunLoop, CFRunLoopRunResult};
use core_foundation_sys::runloop::{kCFRunLoopCommonModes, kCFRunLoopDefaultMode};
use core_graphics::event::{
    CGEvent, CGEventTap, CGEventTapLocation, CGEventTapOptions, CGEventTapPlacement, CGEventType,
    CallbackResult, EventField,
};
use std::process;
use std::ptr::NonNull;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::thread;

use block2::RcBlock;
use objc2::msg_send;
use objc2::rc::Retained;
use objc2_app_kit::{
    NSApplicationActivationPolicy, NSRunningApplication, NSWorkspace, NSWorkspaceApplicationKey,
    NSWorkspaceDidActivateApplicationNotification,
};
use objc2_foundation::{NSNotification, NSObject};

// ── Static registries ────────────────────────────────────────────

static ACTIVE_APP: OnceLock<Mutex<Option<String>>> = OnceLock::new();
/// Channel sender so the CGEventTap callback can push Intents into the StateActor.
static STATE_TX: OnceLock<tokio::sync::mpsc::Sender<crate::state::Intent>> = OnceLock::new();
/// @safety-officer: Atomic guard — guarantees `initialize_tap()` spawns at most
/// ONE thread, even if called concurrently from multiple sites.
static TAP_INITIALIZED: AtomicBool = AtomicBool::new(false);
/// @safety-officer: In-flight spawn guard — prevents a second spawn attempt
/// during the window between `TAP_INITIALIZED` being reset to `false` (after a
/// failed CGEventTap creation) and the next poll cycle arriving.  The sequence is:
///
///   1. Caller checks TAP_INITIALIZED == false AND TAP_STARTING == false.
///   2. TAP_STARTING is swapped to `true` atomically.
///   3. TAP_INITIALIZED is set to `true`.
///   4. Thread is spawned.
///   5. On any exit branch the spawned thread clears BOTH flags (TAP_STARTING last).
///
/// A concurrent caller that finds TAP_STARTING == true returns `false` immediately,
/// preventing two live taps, which would handle every hotkey twice.
static TAP_STARTING: AtomicBool = AtomicBool::new(false);

fn get_active_app_state() -> &'static Mutex<Option<String>> {
    ACTIVE_APP.get_or_init(|| Mutex::new(None))
}

/// Register the StateActor's sender so the tap callback can dispatch intents.
/// Must be called once during app setup, before `start_observing`.
pub fn set_state_tx(tx: tokio::sync::mpsc::Sender<crate::state::Intent>) {
    let _ = STATE_TX.set(tx);
}

/// List all user-facing running applications using NSWorkspace.
/// Filters to Regular activation policy (excludes daemons and agents).
/// Thread-safe: NSWorkspace.runningApplications is documented as thread-safe.
pub fn list_running_apps_impl() -> Result<Vec<crate::ipc::RunningApp>, String> {
    let workspace = NSWorkspace::sharedWorkspace();
    let apps = workspace.runningApplications();
    let mut result: Vec<crate::ipc::RunningApp> = apps
        .iter()
        .filter(|app| app.activationPolicy() == NSApplicationActivationPolicy::Regular)
        .filter(|app| app.processIdentifier() != own_pid())
        .filter_map(|app| {
            let bundle_id = app.bundleIdentifier()?.to_string();
            let name = app
                .localizedName()
                .map(|n| n.to_string())
                .unwrap_or_else(|| bundle_id.clone());
            Some(crate::ipc::RunningApp {
                display_name: name,
                identifier: bundle_id,
            })
        })
        .collect();
    result.sort_by_key(|app| app.display_name.to_lowercase());
    Ok(result)
}

fn own_pid() -> i32 {
    process::id() as i32
}

/// Targeting identifier for an app: its bundle ID, or our own fixed ID when it
/// is AutoMux. `None` for an app without a bundle ID.
fn app_identifier(app: &NSRunningApplication) -> Option<String> {
    if app.processIdentifier() == own_pid() {
        return Some(crate::platform::SELF_APP_ID.to_string());
    }
    app.bundleIdentifier().map(|id| id.to_string())
}

/// Record the active app and tell the StateActor.
///
/// @safety-officer: an unidentifiable app must be reported as `None`, not
/// skipped — otherwise a macro scoped to the previous app keeps firing into it.
fn publish_active_app(app: &NSRunningApplication) {
    let id = app_identifier(app);
    #[cfg(debug_assertions)]
    eprintln!("[Observer] active-app changed -> {:?}", id);
    *get_active_app_state().lock().unwrap() = id.clone();
    if let Some(tx) = STATE_TX.get() {
        let _ = tx.try_send(crate::state::Intent::ActiveAppChanged(id));
    }
}

/// Returns whether the CGEventTap has been initialized.
pub fn is_tap_initialized() -> bool {
    TAP_INITIALIZED.load(Ordering::SeqCst)
}

/// Initialize the CGEventTap for input tracking, emergency stop, and global hotkeys.
///
/// **Idempotent**: the first call spawns a tap thread; subsequent calls are no-ops.
///
/// @safety-officer: Two AtomicBool guards prevent double-spawn under the TOCTOU race
/// that arises when the spawned thread resets `TAP_INITIALIZED` to `false` (on failure)
/// before the next poll cycle fires:
///
///   - `TAP_INITIALIZED` = true while the tap run loop is alive.
///   - `TAP_STARTING`    = true from "about to spawn" until the thread exits (success or fail).
///
/// A concurrent caller that finds either flag set returns immediately without spawning.
/// Exactly ONE thread is ever in-flight at any time.
pub fn initialize_tap() -> bool {
    // Fast path: tap already running.
    if TAP_INITIALIZED.load(Ordering::SeqCst) {
        return true;
    }
    // In-flight guard: another call is already mid-spawn.
    // swap returns the *old* value; if it was already true, someone else claimed the slot.
    if TAP_STARTING.swap(true, Ordering::SeqCst) {
        return false;
    }

    // We now hold the TAP_STARTING slot. Mark initialized before spawning so any
    // concurrent caller that passes TAP_STARTING's window also sees the flag set.
    TAP_INITIALIZED.store(true, Ordering::SeqCst);

    thread::spawn(|| {
        run_tap();
        // The tap is torn down by now. TAP_STARTING goes last: it is what keeps a
        // concurrent caller from starting a second tap.
        TAP_INITIALIZED.store(false, Ordering::SeqCst);
        TAP_STARTING.store(false, Ordering::SeqCst);
    });

    true
}

/// Create the tap and serve it until the OS disables it or it can be upgraded.
fn run_tap() {
    let create = |options| {
        CGEventTap::new(
            CGEventTapLocation::HID,
            CGEventTapPlacement::HeadInsertEventTap,
            options,
            vec![CGEventType::KeyDown, CGEventType::KeyUp],
            |_, event_type, event| on_tap_event(event_type, event),
        )
    };
    // Only a filtering tap can hide a hotkey from the app in front, and that needs
    // Accessibility. With just Input Monitoring, hotkeys and the emergency stop
    // still work, but the app in front sees the keys too.
    let (tap, filtering) = match create(CGEventTapOptions::Default) {
        Ok(tap) => (tap, true),
        Err(()) => match create(CGEventTapOptions::ListenOnly) {
            Ok(tap) => (tap, false),
            Err(()) => {
                eprintln!("[Observer] CGEventTap::new() failed — check Input Monitoring permission");
                return;
            }
        },
    };
    let Ok(source) = tap.mach_port().create_runloop_source(0) else {
        eprintln!("[Observer] Failed to create the event tap's runloop source");
        return;
    };
    CFRunLoop::get_current().add_source(&source, unsafe { kCFRunLoopCommonModes });
    tap.enable();

    loop {
        let result = CFRunLoop::run_in_mode(
            unsafe { kCFRunLoopDefaultMode },
            std::time::Duration::from_secs(2),
            false,
        );
        match result {
            CFRunLoopRunResult::TimedOut | CFRunLoopRunResult::HandledSource => {}
            CFRunLoopRunResult::Stopped | CFRunLoopRunResult::Finished => return,
        }
        // Accessibility was granted meanwhile: let the watchdog start a better tap.
        //
        // @safety-officer: the other way round, all input can hang while a tap that
        // may no longer filter stays in place, so it has to go quickly.
        if filtering != super::can_filter_events() {
            return;
        }
    }
}

/// Handle one event from the tap. Runs on the tap's thread, and all keyboard input
/// waits for it, so nothing here may block.
fn on_tap_event(event_type: CGEventType, event: &CGEvent) -> CallbackResult {
    if matches!(
        event_type,
        CGEventType::TapDisabledByTimeout | CGEventType::TapDisabledByUserInput
    ) {
        #[cfg(debug_assertions)]
        eprintln!("[Observer] CGEventTap disabled by the system — restarting it");
        // End `run_tap`, so the tap is dropped on its own thread; then
        // `spawn_tap_watchdog` starts a new one.
        CFRunLoop::get_current().stop();
        return CallbackResult::Keep;
    }

    let field = |field| event.get_integer_value_field(field);
    if field(EventField::EVENT_SOURCE_USER_DATA) == crate::platform::macos::input::LLMHF_INJECTED {
        // Our own injected input never triggers hotkeys.
        return CallbackResult::Keep;
    }
    let keycode = field(EventField::KEYBOARD_EVENT_KEYCODE) as u16;

    if matches!(event_type, CGEventType::KeyUp) {
        return if with_hotkeys(|table| table.key_up(keycode)) {
            CallbackResult::Drop
        } else {
            CallbackResult::Keep
        };
    }

    // ══════════════════════════════════════════════════════════
    // HARDCODED EMERGENCY STOP — Cmd+Shift+Q  (ALWAYS FIRST)
    // @safety-officer: This block MUST remain the first branch. It fires before
    //   any configurable hotkey, so nothing can suppress it. Extra modifiers do
    //   not stop it either.
    // ══════════════════════════════════════════════════════════
    let mods = event.get_flags().bits();
    let (stop_key, stop_mods) = (MAC_EMERGENCY_KEYCODE, MAC_EMERGENCY_MODS);
    if keycode == stop_key && mods & stop_mods == stop_mods {
        println!("EMERGENCY STOP TRIGGERED");
        crate::platform::emergency_stop();
        return CallbackResult::Drop;
    }

    let repeat = field(EventField::KEYBOARD_EVENT_AUTOREPEAT) != 0;
    let decision = with_hotkeys(|table| table.key_down(keycode, mods, repeat, MAC_MASK));
    if let (Some(action), Some(tx)) = (decision.action, STATE_TX.get()) {
        if tx.try_send(action.into()).is_err() {
            // It will do nothing, so the app in front gets the whole press.
            with_hotkeys(|table| table.key_up(keycode));
            return CallbackResult::Keep;
        }
    }
    if decision.swallow {
        CallbackResult::Drop
    } else {
        CallbackResult::Keep
    }
}

/// Restart the tap whenever it is down but permission is granted.
///
/// @safety-officer: without the tap there are no hotkeys and no emergency stop.
/// The frontend also polls, but its timers are throttled or suspended while the
/// window is hidden — exactly when macros usually run.
pub fn spawn_tap_watchdog() {
    thread::spawn(|| loop {
        thread::sleep(std::time::Duration::from_secs(2));
        if !is_tap_initialized() && super::check_input_monitoring() {
            initialize_tap();
        }
    });
}

pub struct MacPlatformObserver {
    // We store the pointer as a usize to ensure Send/Sync bounds are met,
    // as Retained<NSObject> is not Send.
    _observer_token: Option<usize>,
}

impl MacPlatformObserver {
    pub fn new() -> Self {
        Self {
            _observer_token: None,
        }
    }
}

impl Default for MacPlatformObserver {
    fn default() -> Self {
        Self::new()
    }
}

impl PlatformObserver for MacPlatformObserver {
    fn get_active_app(&self) -> Option<String> {
        get_active_app_state().lock().unwrap().clone()
    }

    fn start_observing(&mut self) {
        // 1. Initialize NSWorkspace observer for Active App changes
        let workspace = NSWorkspace::sharedWorkspace();
        let center = workspace.notificationCenter();
        let notif_name = unsafe { NSWorkspaceDidActivateApplicationNotification };

        let handler = RcBlock::new(|notification_ptr: NonNull<NSNotification>| {
            // G-09-1c: read the activated app directly from the notification's own
            // userInfo payload — this is the app that just activated and is not
            // subject to the re-query race that frontmostApplication() has. Fall
            // back to frontmostApplication() only if the userInfo lookup yields
            // nothing (e.g. an unexpected notification shape).
            let notification = unsafe { notification_ptr.as_ref() };
            let app_from_payload = notification.userInfo().and_then(|info| {
                let key = unsafe { NSWorkspaceApplicationKey };
                info.objectForKey(key)
                    .and_then(|obj| obj.downcast::<NSRunningApplication>().ok())
            });
            let app =
                app_from_payload.or_else(|| NSWorkspace::sharedWorkspace().frontmostApplication());

            if let Some(app) = app {
                publish_active_app(&app);
            }
        });

        // G-09-1c: registered via a raw msg_send! (rather than the typed
        // addObserverForName_object_queue_usingBlock) specifically so a nil
        // return is observable here as None — a failed registration is logged
        // below instead of being silently swallowed.
        let observer: Option<Retained<NSObject>> = unsafe {
            let ret: *mut NSObject = msg_send![
                &center,
                addObserverForName: notif_name,
                object: std::ptr::null::<NSObject>(),
                queue: std::ptr::null::<NSObject>(),
                usingBlock: &*handler,
            ];
            Retained::retain(ret)
        };

        if let Some(obs) = observer {
            self._observer_token = Some(Retained::into_raw(obs) as usize);
        } else {
            eprintln!(
                "[Observer] NSWorkspace active-app observer registration FAILED — app-scoped macros will not re-evaluate on app switch"
            );
        }

        // Initialize current active app
        if let Some(app) = workspace.frontmostApplication() {
            publish_active_app(&app);
        }

        // 2. CGEventTap — only if listening is already allowed
        // WR-04: Log when initialize_tap returns false so tap failures surface.
        if super::check_input_monitoring() {
            let ok = initialize_tap();
            if !ok {
                eprintln!("[Observer] CGEventTap initialization returned false — tap may be inactive");
            }
        }
    }

    fn stop_observing(&mut self) {
        if let Some(ptr_val) = self._observer_token.take() {
            let ptr = ptr_val as *mut NSObject;
            unsafe {
                // We reclaim the retained observer so it drops correctly
                let observer = Retained::from_raw(ptr);
                if let Some(obs) = observer {
                    let workspace = NSWorkspace::sharedWorkspace();
                    let center = workspace.notificationCenter();
                    let _: () = msg_send![
                        &center,
                        removeObserver: &*obs,
                    ];
                }
            }
        }
    }
}

impl Drop for MacPlatformObserver {
    fn drop(&mut self) {
        // Called by Tauri's managed state drop at app shutdown (SAFE-02).
        // Ensures the NSWorkspace notification observer is unregistered cleanly.
        self.stop_observing();
    }
}

#[cfg(test)]
mod tests {
    use core_graphics::event::CGEventFlags;

    /// UX-13: Pin the macOS CGEventFlag* bit values so the frontend/backend
    /// bit layout cannot silently drift. The frontend's `computeModifiers`
    /// sends these exact bit values in `trigger_modifiers`; the macOS
    /// `hook_callback` compares against `flags.bits()`. If the constants
    /// change, the test fails and the frontend/backend must be updated
    /// together.
    ///
    /// Sources:
    ///   Apple developer documentation — CGEventFlags
    ///   https://developer.apple.com/documentation/coregraphics/cgeventflags
    #[test]
    fn cg_event_flag_constants() {
        // macOS CGEventFlag bit values (verified against core-graphics 0.24):
        //   Shift   = 0x20000
        //   Control = 0x40000
        //   Alternate (Option) = 0x80000
        //   Command = 0x100000
        let shift = CGEventFlags::CGEventFlagShift.bits();
        let control = CGEventFlags::CGEventFlagControl.bits();
        let alternate = CGEventFlags::CGEventFlagAlternate.bits();
        let command = CGEventFlags::CGEventFlagCommand.bits();

        assert_eq!(shift, 0x20000, "CGEventFlagShift must be 0x20000");
        assert_eq!(control, 0x40000, "CGEventFlagControl must be 0x40000");
        assert_eq!(alternate, 0x80000, "CGEventFlagAlternate (Option) must be 0x80000");
        assert_eq!(command, 0x100000, "CGEventFlagCommand must be 0x100000");
    }
}
