use crate::platform::{HeldInput, InputProvider, MouseButton, HELD_INPUTS};
use core_graphics::event::{CGEvent, CGEventTapLocation, CGEventType, CGMouseButton, EventField};
use core_graphics::event_source::{CGEventSource, CGEventSourceStateID};
use core_graphics::geometry::CGPoint;

pub const LLMHF_INJECTED: i64 = 0x414D5558;

pub fn cursor_position() -> Option<(f64, f64)> {
    let event = CGEvent::new(MacInputProvider::source()?).ok()?;
    let point = event.location();
    Some((point.x, point.y))
}

/// macOS input injection via CoreGraphics.
///
/// @safety-officer: CGEventSource wraps a NonNull pointer that is NOT Send.
/// We create a fresh CGEventSource per injection call instead of storing one,
/// because the StateActor runs on a tokio Send task. Creation cost is negligible
/// (~200ns — it's a CF object lookup, not a system call).
pub struct MacInputProvider;

impl MacInputProvider {
    pub fn new() -> Self {
        Self
    }

    /// Create a CGEventSource for the current call.
    ///
    /// Returns `None` if the OS cannot allocate the source under resource pressure.
    /// All callers guard with `let Some(source) = Self::source() else { return; }` — D-08.
    fn source() -> Option<CGEventSource> {
        CGEventSource::new(CGEventSourceStateID::HIDSystemState).ok()
    }

    /// Post the matching "up" event, bypassing the held-input tracker.
    pub(crate) fn release(input: HeldInput) {
        match input {
            HeldInput::Key(keycode) => Self::post_key(keycode, false),
            HeldInput::Mouse(button) => Self::post_mouse_button(button, false, 1, None),
        }
    }

    fn post_key(keycode: u16, is_down: bool) {
        let Some(source) = Self::source() else { return; };
        if let Ok(event) = CGEvent::new_keyboard_event(source, keycode, is_down) {
            event.set_integer_value_field(EventField::EVENT_SOURCE_USER_DATA, LLMHF_INJECTED);
            // kCGSessionEventTap: requires code signing on macOS 26 — use ad-hoc signing in build.
            event.post(CGEventTapLocation::Session);
        }
    }

    fn post_mouse_button(button: MouseButton, is_down: bool, click: u8, at: Option<(f64, f64)>) {
        let Some(source) = Self::source() else { return; };
        // A mouse event always carries a position, and takes the cursor there.
        // @safety-officer: a release is posted even if the cursor cannot be read,
        // because a wrong position is better than a button that stays down.
        let position = at.or_else(cursor_position).or((!is_down).then_some((0.0, 0.0)));
        let Some((x, y)) = position else { return; };
        let pos = CGPoint::new(x, y);

        let cg_button = match button {
            MouseButton::Left => CGMouseButton::Left,
            MouseButton::Right => CGMouseButton::Right,
            MouseButton::Center => CGMouseButton::Center,
        };

        let event_type = match (button, is_down) {
            (MouseButton::Left, true) => CGEventType::LeftMouseDown,
            (MouseButton::Left, false) => CGEventType::LeftMouseUp,
            (MouseButton::Right, true) => CGEventType::RightMouseDown,
            (MouseButton::Right, false) => CGEventType::RightMouseUp,
            (MouseButton::Center, true) => CGEventType::OtherMouseDown,
            (MouseButton::Center, false) => CGEventType::OtherMouseUp,
        };

        if let Ok(event) = CGEvent::new_mouse_event(source, event_type, pos, cg_button) {
            event.set_integer_value_field(EventField::EVENT_SOURCE_USER_DATA, LLMHF_INJECTED);
            // Apps go by this count, not by timing, to recognise a double-click.
            event.set_integer_value_field(EventField::MOUSE_EVENT_CLICK_STATE, i64::from(click));
            event.post(CGEventTapLocation::Session);
        }
    }
}

impl InputProvider for MacInputProvider {
    fn inject_key(&self, keycode: u16, is_down: bool) {
        if HELD_INPUTS.track(HeldInput::Key(keycode), is_down) {
            Self::post_key(keycode, is_down);
        }
    }

    fn inject_mouse_button(
        &self,
        button: MouseButton,
        is_down: bool,
        click: u8,
        at: Option<(f64, f64)>,
    ) {
        if HELD_INPUTS.track(HeldInput::Mouse(button), is_down) {
            Self::post_mouse_button(button, is_down, click, at);
        }
    }

    fn flush_held_inputs(&self) {
        HELD_INPUTS.drain().into_iter().for_each(Self::release);
    }
}

impl Default for MacInputProvider {
    fn default() -> Self {
        Self::new()
    }
}
