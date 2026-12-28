pub mod input;
pub mod observer;

pub use input::MacInputProvider;
pub use observer::MacPlatformObserver;

use core_graphics::event::{
    CGEventTap, CGEventTapLocation, CGEventTapOptions, CGEventTapPlacement, CGEventType,
    CallbackResult,
};
use std::ffi::c_void;

#[link(name = "ApplicationServices", kind = "framework")]
extern "C" {
    fn AXIsProcessTrustedWithOptions(options: *const c_void) -> u8;
    fn AXIsProcessTrusted() -> u8;
    fn CGPreflightPostEventAccess() -> bool;
    fn CGRequestListenEventAccess() -> bool;
}

/// Keep App Nap from slowing our timers while a repeating macro runs: AutoMux is
/// then in the background, usually with its window covered.
pub fn set_precise_timers(on: bool) {
    use objc2_foundation::{NSActivityOptions, NSProcessInfo, NSString};
    use std::sync::Mutex;

    // The activity token as a raw pointer, because the object is not `Send`.
    static ACTIVITY: Mutex<Option<usize>> = Mutex::new(None);
    let mut activity = ACTIVITY.lock().unwrap_or_else(|e| e.into_inner());
    let process = NSProcessInfo::processInfo();
    if on && activity.is_none() {
        let token = process.beginActivityWithOptions_reason(
            NSActivityOptions::UserInitiatedAllowingIdleSystemSleep
                | NSActivityOptions::LatencyCritical,
            &NSString::from_str("Running a macro"),
        );
        *activity = Some(objc2::rc::Retained::into_raw(token) as usize);
    } else if !on {
        if let Some(raw) = activity.take() {
            // SAFETY: `raw` came from `into_raw` above and is taken only once.
            unsafe {
                if let Some(token) = objc2::rc::Retained::from_raw(raw as *mut _) {
                    process.endActivity(&token);
                }
            }
        }
    }
}

/// Whether macOS lets this process create an event tap of the given kind.
///
/// Used instead of `AXIsProcessTrusted()`, which caches its answer per process
/// and keeps returning false after a grant on macOS 15 and later.
fn can_create_tap(options: CGEventTapOptions) -> bool {
    // @safety-officer: this probe must not touch TAP_INITIALIZED/TAP_STARTING;
    // only initialize_tap() in observer.rs does. The event type is one almost
    // nothing emits, so the instant an active probe exists delays no input.
    //
    // @safety-officer: idle-input-lag-freeze fix. The UI polls this every 3 s, and
    // a tap that is only released stays registered with the WindowServer until
    // system-wide taps slow all input. core-graphics 0.25 invalidates it on drop.
    CGEventTap::new(
        CGEventTapLocation::HID,
        CGEventTapPlacement::TailAppendEventTap,
        options,
        vec![CGEventType::TabletProximity],
        |_, _, _| CallbackResult::Keep,
    )
    .is_ok()
}

/// Whether a tap may change or drop events, which hiding hotkeys from the app in
/// front needs.
pub(crate) fn can_filter_events() -> bool {
    can_create_tap(CGEventTapOptions::Default)
}

/// Check whether this process may inject input (Accessibility).
///
/// - `prompt = false`: silent check, returns current status.
/// - `prompt = true`: shows the macOS system dialog asking the user to
///   grant Accessibility access in System Settings if not already trusted.
///
/// Only an active tap needs Accessibility. A listen-only one also succeeds with
/// just Input Monitoring, while macOS silently discards everything we inject.
pub fn check_accessibility_permissions(prompt: bool) -> bool {
    if !prompt {
        // Each of these can keep saying "no" for a while after a grant; none
        // says "yes" with only Input Monitoring.
        return can_create_tap(CGEventTapOptions::Default)
            || unsafe { CGPreflightPostEventAccess() || AXIsProcessTrusted() != 0 };
    }

    unsafe {
        // Build CFDictionary { "AXTrustedCheckOptionPrompt": kCFBooleanTrue }
        let key_cstr = std::ffi::CString::new("AXTrustedCheckOptionPrompt").unwrap();
        let key = core_foundation_sys::string::CFStringCreateWithCString(
            core_foundation_sys::base::kCFAllocatorDefault,
            key_cstr.as_ptr(),
            core_foundation_sys::string::kCFStringEncodingUTF8,
        );

        let value = core_foundation_sys::number::kCFBooleanTrue;

        let keys = [key as *const c_void];
        let values = [value as *const c_void];

        let dict = core_foundation_sys::dictionary::CFDictionaryCreate(
            core_foundation_sys::base::kCFAllocatorDefault,
            keys.as_ptr(),
            values.as_ptr(),
            1,
            &core_foundation_sys::dictionary::kCFTypeDictionaryKeyCallBacks,
            &core_foundation_sys::dictionary::kCFTypeDictionaryValueCallBacks,
        );

        let result = AXIsProcessTrustedWithOptions(dict as *const c_void);

        core_foundation_sys::base::CFRelease(dict as *const c_void);
        core_foundation_sys::base::CFRelease(key as *const c_void);

        result != 0
    }
}

/// A permission the user can grant in System Settings.
#[derive(Clone, Copy)]
pub enum Permission {
    Accessibility,
    InputMonitoring,
}

/// Ask for a permission that is not granted.
///
/// macOS ties a grant to the app's signature. Releases before 2.2.0 and local
/// builds are ad-hoc signed, which makes that one exact build: after replacing
/// one, the old entry still looks switched on in System Settings but no longer
/// applies. The first request of a session therefore removes our entry, so that
/// a fresh one is added. Later requests leave it alone: by then the user may have
/// switched it on, which macOS can apply only after a restart of the app.
///
/// Always opens the settings page, because macOS does not reliably show its own
/// dialog.
pub fn request_permission(permission: Permission, bundle_id: &str) {
    use std::process::Command;
    use std::sync::atomic::{AtomicBool, Ordering};
    static RESET_DONE: [AtomicBool; 2] = [AtomicBool::new(false), AtomicBool::new(false)];

    let (service, pane) = match permission {
        Permission::Accessibility => ("Accessibility", "Privacy_Accessibility"),
        Permission::InputMonitoring => ("ListenEvent", "Privacy_ListenEvent"),
    };
    if !RESET_DONE[permission as usize].swap(true, Ordering::SeqCst) {
        match Command::new("/usr/bin/tccutil").args(["reset", service, bundle_id]).output() {
            Ok(out) if out.status.success() => {}
            Ok(out) => eprintln!("[Permissions] {}", String::from_utf8_lossy(&out.stderr)),
            Err(e) => eprintln!("[Permissions] tccutil failed: {e}"),
        }
    }
    // Adds AutoMux to the list, switched off.
    match permission {
        Permission::Accessibility => {
            check_accessibility_permissions(true);
        }
        Permission::InputMonitoring => {
            unsafe { CGRequestListenEventAccess() };
        }
    }
    let url = format!("x-apple.systempreferences:com.apple.preference.security?{pane}");
    if let Err(e) = Command::new("/usr/bin/open").arg(url).status() {
        eprintln!("[Permissions] could not open System Settings: {e}");
    }
}

/// Check whether this process may observe keys, which hotkeys and the emergency
/// stop need. Granted by Input Monitoring; Accessibility includes it.
pub fn check_input_monitoring() -> bool {
    can_create_tap(CGEventTapOptions::ListenOnly)
}

#[cfg(test)]
mod tests {
    use core_foundation::base::TCFType;
    use core_foundation_sys::mach_port::CFMachPortIsValid;
    use core_graphics::event::{
        CGEventTap, CGEventTapLocation, CGEventTapOptions, CGEventTapPlacement, CGEventType,
        CallbackResult,
    };

    /// Regression test for idle-input-lag-freeze: `can_create_tap` runs on every
    /// 3 s permission poll. A probe tap that stays registered with the
    /// WindowServer after it is dropped piles up and slows input system-wide
    /// within minutes, so dropping one has to invalidate its Mach port.
    ///
    /// Skips when this process may not listen to input, because no tap can be
    /// created then.
    #[test]
    fn dropping_a_probe_tap_unregisters_it() {
        let Ok(tap) = CGEventTap::new(
            CGEventTapLocation::HID,
            CGEventTapPlacement::TailAppendEventTap,
            CGEventTapOptions::ListenOnly,
            vec![CGEventType::TabletProximity],
            |_, _, _| CallbackResult::Keep,
        ) else {
            eprintln!("[test] SKIPPED: this process may not create event taps");
            return;
        };
        let port = tap.mach_port().clone(); // Retained, so it outlives the tap.
        let is_valid = || unsafe { CFMachPortIsValid(port.as_concrete_TypeRef()) } != 0;
        assert!(is_valid());
        drop(tap);
        assert!(!is_valid(), "a dropped tap is still registered");
    }
}
