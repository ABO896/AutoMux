pub mod input;
pub mod observer;

pub use input::MacInputProvider;
pub use observer::MacPlatformObserver;

use core_foundation::base::TCFType;
use core_graphics::event::{
    CGEventTap, CGEventTapLocation, CGEventTapOptions, CGEventTapPlacement, CGEventType,
};
use std::ffi::c_void;

#[link(name = "ApplicationServices", kind = "framework")]
extern "C" {
    fn AXIsProcessTrustedWithOptions(options: *const c_void) -> u8;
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
    let Ok(tap) = CGEventTap::new(
        CGEventTapLocation::HID,
        CGEventTapPlacement::TailAppendEventTap,
        options,
        vec![CGEventType::TabletProximity],
        |_, _, _| None,
    ) else {
        return false;
    };
    // @safety-officer: idle-input-lag-freeze fix. Creating a tap registers it
    // with the WindowServer, and dropping it does not unregister it. The UI
    // polls this every 3 s, so without invalidating it system-wide taps pile up
    // and slow all input within minutes.
    unsafe {
        core_foundation_sys::mach_port::CFMachPortInvalidate(tap.mach_port.as_concrete_TypeRef());
    }
    true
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
        return can_create_tap(CGEventTapOptions::Default);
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

/// Check whether this process may observe keys, which hotkeys and the emergency
/// stop need. Granted by Input Monitoring; Accessibility includes it.
pub fn check_input_monitoring() -> bool {
    can_create_tap(CGEventTapOptions::ListenOnly)
}

#[cfg(test)]
mod tests {
    use core_foundation_sys::mach_port::CFMachPortIsValid;
    use core_graphics::event::{
        CGEventTap, CGEventTapLocation, CGEventTapOptions, CGEventTapPlacement, CGEventType,
    };
    use core_foundation::base::TCFType;

    /// Regression test for idle-input-lag-freeze: `check_accessibility_permissions(false)`
    /// and `check_input_monitoring()` above each create a `CGEventTap` purely as a
    /// permission probe, on every 3s frontend poll cycle, for as long as AutoMux is
    /// open. Without an explicit `CFMachPortInvalidate()` call, core-graphics
    /// 0.24.0's `CGEventTap`/`CFMachPort` (no `Drop` impl beyond the default
    /// `CFRelease`) leaves the tap's Mach port registered with the WindowServer
    /// until process exit — leaking ~2 live, system-wide HID event taps every 3
    /// seconds, which degraded input dispatch for the ENTIRE system within 1-3
    /// minutes of the app being open (see .planning/debug/resolved/idle-input-lag-freeze.md).
    ///
    /// This proves the mechanism `can_create_tap` relies on: `CFMachPortInvalidate`
    /// transitions the tap's Mach port from valid to invalid.
    ///
    /// Skips (does not fail) when this test process is not Accessibility-trusted,
    /// since `CGEventTapCreate` then legitimately returns null (an environment
    /// precondition, not a regression in the code under test) — the skip is logged
    /// so it is never silent.
    #[test]
    fn probe_event_tap_invalidate_prevents_leak() {
        let probe = CGEventTap::new(
            CGEventTapLocation::HID,
            CGEventTapPlacement::TailAppendEventTap,
            CGEventTapOptions::ListenOnly,
            vec![CGEventType::MouseMoved],
            |_, _, _| None,
        );

        let Ok(tap) = probe else {
            eprintln!(
                "[test] SKIPPED probe_event_tap_invalidate_prevents_leak: this \
                 process is not Accessibility-trusted in this environment \
                 (CGEventTapCreate returned null) — cannot exercise the Ok(tap) \
                 branch this regression test targets."
            );
            return;
        };

        let raw_ref = tap.mach_port.as_concrete_TypeRef();

        assert_eq!(
            unsafe { CFMachPortIsValid(raw_ref) },
            1,
            "sanity: a freshly created CGEventTap's Mach port must start out valid"
        );

        // Exercise the exact fix applied in can_create_tap above.
        unsafe {
            core_foundation_sys::mach_port::CFMachPortInvalidate(raw_ref);
        }

        assert_eq!(
            unsafe { CFMachPortIsValid(raw_ref) },
            0,
            "BUG REGRESSION (idle-input-lag-freeze): CFMachPortInvalidate did not \
             invalidate the probe tap's Mach port. Without this, the tap stays \
             registered with the WindowServer until process exit — every 3s \
             frontend poll leaks another live, system-wide HID event tap, \
             degrading input dispatch for the whole system within 1-3 minutes."
        );
    }
}
