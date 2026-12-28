pub mod input;
pub mod observer;

pub use input::MacInputProvider;
pub use observer::MacPlatformObserver;

use core_graphics::event::{
    CGEventTap, CGEventTapLocation, CGEventTapOptions, CGEventTapPlacement, CGEventType,
    CallbackResult,
};
use core_foundation::base::TCFType;
use core_foundation::boolean::CFBoolean;
use core_foundation::dictionary::CFDictionary;
use core_foundation::string::{CFString, CFStringRef};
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

/// What macOS lets this process control.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Control {
    Nothing,
    /// Only apps the user picked (macOS 27.3 and later). Whether injected input
    /// arrives anywhere is then undocumented, so this never counts as granted.
    SomeApps,
    Everything,
}

/// The names of the per-app access check, or `None` before macOS 27.3. Looked up
/// at run time, because linking to them would stop older systems from launching us.
fn per_app_check() -> Option<(CFStringRef, CFStringRef)> {
    extern "C" {
        fn dlsym(handle: *mut c_void, symbol: *const std::ffi::c_char) -> *mut c_void;
    }
    const RTLD_DEFAULT: *mut c_void = -2isize as *mut c_void;
    let constant = |name: &std::ffi::CStr| unsafe {
        let address = dlsym(RTLD_DEFAULT, name.as_ptr()) as *const CFStringRef;
        (!address.is_null()).then(|| *address)
    };
    Some((
        constant(c"kAXTrustedCheckOptionTargetBundleIdentifier")?,
        constant(c"kAXTrustedCheckTargetAllApplications")?,
    ))
}

/// macOS 27.3 moved this permission from "Accessibility", which is now for
/// assistive apps only, to a page called "System & App Protection Override".
pub fn has_override_page() -> bool {
    per_app_check().is_some()
}

/// Whether this process may control every app, optionally asking for that.
fn is_trusted_for_everything(prompt: bool) -> bool {
    let mut options = vec![(
        CFString::from_static_string("AXTrustedCheckOptionPrompt"),
        CFBoolean::from(prompt).as_CFType(),
    )];
    if let Some((target, all_apps)) = per_app_check() {
        // SAFETY: constants of a framework that is never unloaded.
        let (target, all_apps) = unsafe {
            (CFString::wrap_under_get_rule(target), CFString::wrap_under_get_rule(all_apps))
        };
        options.push((target, all_apps.as_CFType()));
    }
    let options = CFDictionary::from_CFType_pairs(&options);
    unsafe { AXIsProcessTrustedWithOptions(options.as_concrete_TypeRef().cast()) != 0 }
}

/// Check what this process may inject input into, without asking for anything.
///
/// Only an active tap needs this permission. A listen-only one also succeeds with
/// just Input Monitoring, while macOS silently discards everything we inject.
pub fn check_control() -> Control {
    if is_trusted_for_everything(false) {
        return Control::Everything;
    }
    let trusted = unsafe { AXIsProcessTrusted() != 0 };
    if trusted && has_override_page() {
        // True as soon as one app is allowed.
        return Control::SomeApps;
    }
    // Each of these can keep saying "no" for a while after a grant; none says
    // "yes" with only Input Monitoring.
    if trusted || can_filter_events() || unsafe { CGPreflightPostEventAccess() } {
        Control::Everything
    } else {
        Control::Nothing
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
    // Access to some apps is a working entry with choices worth keeping.
    let keep = matches!(permission, Permission::Accessibility)
        && check_control() == Control::SomeApps;
    if !keep && !RESET_DONE[permission as usize].swap(true, Ordering::SeqCst) {
        match Command::new("/usr/bin/tccutil").args(["reset", service, bundle_id]).output() {
            Ok(out) if out.status.success() => {}
            Ok(out) => eprintln!("[Permissions] {}", String::from_utf8_lossy(&out.stderr)),
            Err(e) => eprintln!("[Permissions] tccutil failed: {e}"),
        }
    }
    // Adds AutoMux to the list, or on macOS 27.3 to "Recently Requested" under "+".
    match permission {
        Permission::Accessibility => {
            is_trusted_for_everything(true);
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
