//! Platform-neutral trigger-chord logic (Phase 11).
//!
//! A trigger is a *chord*: a keycode plus a normalized 4-bit modifier mask
//! (Shift, Control, Alt/Option, Cmd/Win), modifier mandatory. This module is
//! the single definition of modifier normalization, exact matching, trigger
//! validation and the suppression decision. The mask is always passed as a
//! parameter so both platforms' behavior is unit-testable on any host — it is
//! deliberately compiled with no `cfg(target_os)` gate.

use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, PoisonError};
use uuid::Uuid;

/// macOS modifier mask: CGEventFlagShift (0x20000) | Control (0x40000) |
/// Alternate (0x80000) | Command (0x100000). Values pinned by
/// `platform::macos::observer::tests::cg_event_flag_constants`.
pub const MAC_MASK: u64 = 0x2_0000 | 0x4_0000 | 0x8_0000 | 0x10_0000;

/// Windows modifier mask: MOD_ALT (0x1) | MOD_CONTROL (0x2) | MOD_SHIFT (0x4)
/// | MOD_WIN (0x8). Values pinned by
/// `platform::windows::tests::windows_mod_constants`.
pub const WIN_MASK: u64 = 0x1 | 0x2 | 0x4 | 0x8;

/// The host platform's own mask, for call sites that need it.
#[cfg(target_os = "macos")]
pub const NATIVE_MASK: u64 = MAC_MASK;
#[cfg(not(target_os = "macos"))]
pub const NATIVE_MASK: u64 = WIN_MASK;

/// Reduce a raw modifier value to the mask. Strips CapsLock, NumLock, Fn and
/// device-dependent (left/right) bits so left and right modifiers are
/// indistinguishable (D-13, D-14).
pub fn normalize(raw: u64, mask: u64) -> u64 {
    raw & mask
}

/// Exact chord match: keycode equality AND equality (not containment) of the
/// two normalized masks. The single normalizer used by the conflict check and
/// runtime dispatch (D-15, BIND-06).
pub fn matches(
    binding_key: u16,
    binding_mods: u64,
    event_key: u16,
    event_mods: u64,
    mask: u64,
) -> bool {
    binding_key == event_key && normalize(binding_mods, mask) == normalize(event_mods, mask)
}

/// True while a key-capture field in the UI is recording.
static CAPTURE_ACTIVE: AtomicBool = AtomicBool::new(false);

pub fn set_capture_active(active: bool) {
    CAPTURE_ACTIVE.store(active, Ordering::Relaxed);
}

/// Trigger hotkeys are ignored while this is true. The emergency stop is not.
pub fn capture_active() -> bool {
    CAPTURE_ACTIVE.load(Ordering::Relaxed)
}

// ── Trigger validation ────────────────────────────────────────────────────

/// macOS modifier CGKeyCodes (Cmd R/L, Shift L/R, CapsLock, Option L/R,
/// Control L/R, Fn) — mirrors the modifier rows of `CGKEYCODE_TO_NAME` in
/// `src/keymap.ts`.
const MAC_MODIFIER_KEYCODES: [u16; 11] = [54, 55, 56, 57, 58, 59, 60, 61, 62, 63, 179];

/// Windows modifier virtual keys: VK_SHIFT, VK_CONTROL, VK_MENU, VK_CAPITAL,
/// VK_LWIN, VK_RWIN, VK_LSHIFT..VK_RMENU — mirrors the modifier rows in the
/// Windows VK table of `src/keymap.ts`.
const WIN_MODIFIER_KEYCODES: [u16; 11] = [
    0x10, 0x11, 0x12, 0x14, 0x5B, 0x5C, 0xA0, 0xA1, 0xA2, 0xA3, 0xA4,
];
const WIN_MODIFIER_KEYCODE_RMENU: u16 = 0xA5;

/// Emergency stop chord per platform. macOS: Cmd+Shift+Q (keycode 12,
/// observer.rs emergency branch). Windows: Ctrl+Shift+Q (VK 0x51, windows
/// hook emergency branch).
pub const MAC_EMERGENCY_KEYCODE: u16 = 12;
pub const MAC_EMERGENCY_MODS: u64 = 0x10_0000 | 0x2_0000;
pub const WIN_EMERGENCY_KEYCODE: u16 = 0x51;
pub const WIN_EMERGENCY_MODS: u64 = 0x2 | 0x4;

/// Emergency chord (keycode, modifier set) for the given mask.
pub fn emergency_chord(mask: u64) -> (u16, u64) {
    if mask == MAC_MASK {
        (MAC_EMERGENCY_KEYCODE, MAC_EMERGENCY_MODS)
    } else {
        (WIN_EMERGENCY_KEYCODE, WIN_EMERGENCY_MODS)
    }
}

fn is_modifier_keycode(keycode: u16, mask: u64) -> bool {
    if mask == MAC_MASK {
        MAC_MODIFIER_KEYCODES.contains(&keycode)
    } else {
        WIN_MODIFIER_KEYCODES.contains(&keycode) || keycode == WIN_MODIFIER_KEYCODE_RMENU
    }
}

/// Validate a trigger chord. On success returns the normalized modifier mask
/// so callers always persist normalized values.
pub fn validate_trigger(keycode: u16, raw_mods: u64, mask: u64) -> Result<u64, String> {
    // Gate 1: a modifier is mandatory.
    let mods = normalize(raw_mods, mask);
    if mods == 0 {
        return Err(
            "A trigger needs at least one modifier key (Ctrl, Shift, Alt/Option or Cmd/Win) \
             so that normal typing is not hijacked."
                .to_string(),
        );
    }
    // Gate 2: the trigger key itself cannot be a modifier key.
    if is_modifier_keycode(keycode, mask) {
        return Err("A modifier key cannot be the trigger key on its own.".to_string());
    }
    // Gate 3: never shadow the emergency stop (containment, so supersets too).
    let (e_key, e_mods) = emergency_chord(mask);
    if keycode == e_key && mods & e_mods == e_mods {
        return Err(
            "This combination would shadow the emergency stop shortcut and cannot be used."
                .to_string(),
        );
    }
    Ok(mods)
}

// ── Suppression decision ──────────────────────────────────────────────────

/// Inputs to the swallow decision.
#[derive(Debug, Clone)]
pub struct SwallowContext {
    pub is_emergency: bool,
    pub lock_acquired: bool,
    pub matched: bool,
    pub will_fire: bool,
}

/// Decide whether a key event must be swallowed.
///
/// @safety-officer: every uncertain input resolves to "pass the event
/// through" — swallowing on uncertainty eats the user's typing. The emergency
/// check is first and unconditional.
pub fn should_swallow(ctx: &SwallowContext) -> bool {
    if ctx.is_emergency {
        return false;
    }
    if !ctx.lock_acquired {
        return false;
    }
    if !ctx.matched {
        return false;
    }
    ctx.will_fire
}

/// Outcome of a key-down against the swallowed-key set.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyDownOutcome {
    /// First press: swallow the event and fire the macro toggle.
    SwallowAndFire,
    /// Auto-repeat of an already-swallowed key: swallow, fire nothing.
    SwallowNoFire,
    /// Not ours: pass through.
    PassThrough,
}

/// Swallowed-key state machine. Owned per platform module — not a global.
#[derive(Debug, Clone, Default)]
pub struct SwallowedKeys {
    // `None` is empty; it lets the live table be a plain static.
    keys: Option<HashSet<u16>>,
}

impl SwallowedKeys {
    pub fn new() -> Self {
        Self::default()
    }

    /// Key-down step. `swallow` is the result of `should_swallow` for a fresh
    /// press. A keycode already recorded is an auto-repeat (D-11).
    pub fn key_down(&mut self, keycode: u16, swallow: bool) -> KeyDownOutcome {
        let keys = self.keys.get_or_insert_default();
        if keys.contains(&keycode) {
            return KeyDownOutcome::SwallowNoFire;
        }
        if swallow {
            keys.insert(keycode);
            KeyDownOutcome::SwallowAndFire
        } else {
            KeyDownOutcome::PassThrough
        }
    }

    /// Key-up step: decided by keycode alone, never modifiers (D-10).
    pub fn key_up(&mut self, keycode: u16) -> bool {
        self.keys.get_or_insert_default().remove(&keycode)
    }

    /// Empty the set (tap/hook re-initialization) so no key is stranded.
    pub fn reset(&mut self) {
        self.keys = None;
    }
}

// ── Live hotkey table ─────────────────────────────────────────────────────

/// What a hotkey does when pressed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HotkeyAction {
    ToggleMacro(Uuid),
    ToggleEngine,
}

/// A registered global hotkey: keycode + native modifier bits → action.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HotkeyBinding {
    pub keycode: u16,
    pub modifiers: u64,
    pub action: HotkeyAction,
}

/// What the keyboard hook does with one key event.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyDecision {
    /// Keep the event from reaching the app in front.
    pub swallow: bool,
    pub action: Option<HotkeyAction>,
}

/// Everything a keyboard hook needs to judge a key press. Rebuilt by the
/// StateActor on every change; both platforms' hooks read it.
#[derive(Debug, Default)]
pub struct HotkeyTable {
    bindings: Vec<HotkeyBinding>,
    engine_active: bool,
    swallowed: SwallowedKeys,
}

impl HotkeyTable {
    /// `repeat`: the OS says this is auto-repeat of a key already held.
    pub fn key_down(&mut self, keycode: u16, mods: u64, repeat: bool, mask: u64) -> KeyDecision {
        if !repeat {
            // A fresh press: a key-up lost earlier must not eat this one.
            self.swallowed.key_up(keycode);
        }
        let action = self
            .bindings
            .iter()
            .find(|b| matches(b.keycode, b.modifiers, keycode, mods, mask))
            .map(|b| b.action);
        // A macro hotkey does nothing while the engine is off, so the app in
        // front should get the keys instead.
        let will_fire = !repeat
            && !capture_active()
            && (self.engine_active || action == Some(HotkeyAction::ToggleEngine));
        let swallow = should_swallow(&SwallowContext {
            is_emergency: false,
            lock_acquired: true,
            matched: action.is_some(),
            will_fire,
        });
        match self.swallowed.key_down(keycode, swallow) {
            KeyDownOutcome::SwallowAndFire => KeyDecision { swallow: true, action },
            KeyDownOutcome::SwallowNoFire => KeyDecision { swallow: true, action: None },
            KeyDownOutcome::PassThrough => KeyDecision { swallow: false, action: None },
        }
    }

    /// Whether to swallow a key-up: only when its key-down was swallowed too.
    pub fn key_up(&mut self, keycode: u16) -> bool {
        self.swallowed.key_up(keycode)
    }
}

static HOTKEYS: Mutex<HotkeyTable> = Mutex::new(HotkeyTable {
    bindings: Vec::new(),
    engine_active: false,
    swallowed: SwallowedKeys { keys: None },
});

/// Run `f` on the live table. Held only for a lookup or a swap, so the keyboard
/// hook never waits on it for longer than that.
pub fn with_hotkeys<R>(f: impl FnOnce(&mut HotkeyTable) -> R) -> R {
    f(&mut HOTKEYS.lock().unwrap_or_else(PoisonError::into_inner))
}

pub fn update_hotkeys(bindings: Vec<HotkeyBinding>, engine_active: bool) {
    with_hotkeys(|table| {
        table.bindings = bindings;
        table.engine_active = engine_active;
    });
}

// ── Profile migration (MIGR-01, MIGR-03, MIGR-04) ─────────────────────────

/// Current profile schema version. 0 = pre-v2.1 (bare-key triggers allowed);
/// 1 = mandatory-modifier triggers.
pub const CURRENT_SCHEMA_VERSION: u32 = 1;

/// Migrate a profile to the current schema, in place.
///
/// A macro with a trigger key whose modifiers normalize to zero (bare key) is
/// never deleted and never auto-assigned a modifier: the keycode moves to
/// `legacy_trigger_key`, `trigger_key` is cleared (so no hotkey binding can be
/// built — clearing, not merely disabling, is what makes it structurally
/// unable to fire), and the macro is disabled.
///
/// @safety-officer: total and idempotent — no unwrap, no indexing, no
/// panicking arithmetic. Running it twice yields an identical profile.
pub fn migrate_profile(profile: &mut crate::persistence::ProfileData) {
    for m in profile.macros.values_mut() {
        if let Some(key) = m.trigger_key {
            if normalize(m.trigger_modifiers, NATIVE_MASK) == 0 {
                m.legacy_trigger_key = Some(key);
                m.trigger_key = None;
                m.trigger_modifiers = 0;
                m.enabled = false;
            }
        }
    }
    if profile.schema_version < CURRENT_SCHEMA_VERSION {
        profile.schema_version = CURRENT_SCHEMA_VERSION;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::persistence::ProfileData;
    use crate::state::{MacroConfig, TriggerMode};
    use uuid::Uuid;

    fn mk_macro(key: Option<u16>, mods: u64, enabled: bool) -> MacroConfig {
        let id = Uuid::new_v4();
        MacroConfig {
            id,
            name: "m".to_string(),
            interval_ms: 100,
            enabled,
            target_app: None,
            sequence: Default::default(),
            trigger_key: key,
            trigger_modifiers: mods,
            trigger_mode: TriggerMode::Pulse,
            legacy_trigger_key: None,
            options: Default::default(),
        }
    }

    fn profile_with(m: MacroConfig, version: u32) -> (Uuid, ProfileData) {
        let id = m.id;
        let mut p = ProfileData::default();
        p.schema_version = version;
        p.macros.insert(id, m);
        (id, p)
    }

    #[test]
    fn migrate_bare_key_is_preserved_flagged_and_unbindable() {
        let (id, mut p) = profile_with(mk_macro(Some(3), 0, true), 0);
        migrate_profile(&mut p);
        let m = &p.macros[&id];
        assert_eq!(m.trigger_key, None);
        assert_eq!(m.legacy_trigger_key, Some(3));
        assert_eq!(m.trigger_modifiers, 0);
        assert!(!m.enabled);
        assert_eq!(p.schema_version, CURRENT_SCHEMA_VERSION);
    }

    #[test]
    fn migrate_leaves_modified_trigger_untouched() {
        let mods = NATIVE_MASK & NATIVE_MASK.wrapping_neg(); // lowest mask bit
        let (id, mut p) = profile_with(mk_macro(Some(3), mods, true), 0);
        migrate_profile(&mut p);
        let m = &p.macros[&id];
        assert_eq!(m.trigger_key, Some(3));
        assert_eq!(m.trigger_modifiers, mods);
        assert_eq!(m.legacy_trigger_key, None);
        assert!(m.enabled);
    }

    #[test]
    fn migrate_leaves_no_trigger_untouched() {
        let (id, mut p) = profile_with(mk_macro(None, 0, true), 0);
        migrate_profile(&mut p);
        let m = &p.macros[&id];
        assert_eq!(m.legacy_trigger_key, None);
        assert!(m.enabled);
    }

    #[test]
    fn migrate_junk_only_modifiers_treated_as_bare() {
        // CapsLock-like junk bit outside the native mask.
        let junk = if NATIVE_MASK == MAC_MASK { 0x1_0000 } else { 0x10 };
        let (id, mut p) = profile_with(mk_macro(Some(7), junk, true), 0);
        migrate_profile(&mut p);
        let m = &p.macros[&id];
        assert_eq!(m.trigger_key, None);
        assert_eq!(m.legacy_trigger_key, Some(7));
        assert!(!m.enabled);
    }

    #[test]
    fn migrate_is_idempotent() {
        let (_, mut p) = profile_with(mk_macro(Some(3), 0, true), 0);
        migrate_profile(&mut p);
        let once = serde_json::to_string(&p).unwrap();
        migrate_profile(&mut p);
        let twice = serde_json::to_string(&p).unwrap();
        assert_eq!(once, twice);
    }

    #[test]
    fn migrate_legacy_fixture_deserializes_and_migrates() {
        let json = r#"{
            "name": "Default",
            "macros": {
                "11111111-1111-1111-1111-111111111111": {
                    "id": "11111111-1111-1111-1111-111111111111",
                    "name": "Old",
                    "interval_ms": 100,
                    "enabled": true,
                    "target_app": null,
                    "trigger_key": 40
                }
            }
        }"#;
        let mut p: ProfileData = serde_json::from_str(json).unwrap();
        assert_eq!(p.schema_version, 0);
        migrate_profile(&mut p);
        let m = p.macros.values().next().unwrap();
        assert_eq!(m.legacy_trigger_key, Some(40));
        assert_eq!(m.trigger_key, None);
        assert!(!m.enabled);
        assert_eq!(p.schema_version, CURRENT_SCHEMA_VERSION);
    }

    /// MIGR-03: `migrate_profile` must be total — panic-free on every shape a
    /// deserializable `ProfileData` can express. Table-driven over the edge
    /// shapes named in Task 2's behavior list.
    #[test]
    fn migrate_totality_table() {
        // Empty macro map.
        let mut empty = ProfileData::default();
        empty.schema_version = 0;
        migrate_profile(&mut empty);
        assert_eq!(empty.schema_version, CURRENT_SCHEMA_VERSION);
        assert!(empty.macros.is_empty());

        // Maximum representable keycode.
        let (id, mut maxed) = profile_with(mk_macro(Some(u16::MAX), 0, true), 0);
        migrate_profile(&mut maxed);
        let m = &maxed.macros[&id];
        assert_eq!(m.legacy_trigger_key, Some(u16::MAX));
        assert_eq!(m.trigger_key, None);

        // Already at the current schema version — migrates to an identical
        // value (nothing left to do; no bare-key macro present).
        let (id2, mut current) = profile_with(
            mk_macro(Some(3), NATIVE_MASK & NATIVE_MASK.wrapping_neg(), true),
            CURRENT_SCHEMA_VERSION,
        );
        let before = serde_json::to_string(&current).unwrap();
        migrate_profile(&mut current);
        let after = serde_json::to_string(&current).unwrap();
        assert_eq!(before, after);
        assert_eq!(current.macros[&id2].trigger_key, Some(3));
    }

    const MASKS: [u64; 2] = [MAC_MASK, WIN_MASK];

    /// Individual modifier bits for a mask: (shift, ctrl, alt, cmd/win).
    fn bits(mask: u64) -> (u64, u64, u64, u64) {
        if mask == MAC_MASK {
            (0x2_0000, 0x4_0000, 0x8_0000, 0x10_0000)
        } else {
            (0x4, 0x2, 0x1, 0x8)
        }
    }

    #[test]
    fn exact_match_ctrl_f_vs_ctrl_f() {
        for m in MASKS {
            let (_, ctrl, _, _) = bits(m);
            assert!(matches(3, ctrl, 3, ctrl, m));
        }
    }

    #[test]
    fn exact_match_ctrl_f_not_ctrl_shift_f() {
        for m in MASKS {
            let (shift, ctrl, _, _) = bits(m);
            assert!(!matches(3, ctrl, 3, ctrl | shift, m));
            assert!(!matches(3, ctrl | shift, 3, ctrl, m));
        }
    }

    #[test]
    fn exact_match_ignores_junk_bits_on_both_sides() {
        for m in MASKS {
            let (_, ctrl, _, _) = bits(m);
            let junk = 0x1_0000 | 0x80_0000 | 0x2_0000_0000; // caps/numpad/fn-like
            let junk = if m == WIN_MASK { 0x10 | 0x100 | 0x8000 } else { junk };
            assert!(matches(3, ctrl, 3, ctrl | junk, m));
            assert!(matches(3, ctrl | junk, 3, ctrl, m));
        }
    }

    #[test]
    fn exact_match_left_right_shift_normalize_equal() {
        // macOS device-dependent bits: NX_DEVICELSHIFTKEYMASK 0x2, RSHIFT 0x4.
        let shift = 0x2_0000;
        assert_eq!(
            normalize(shift | 0x2, MAC_MASK),
            normalize(shift | 0x4, MAC_MASK)
        );
        assert_eq!(normalize(0x4 | 0x100, WIN_MASK), normalize(0x4, WIN_MASK));
    }

    #[test]
    fn exact_match_different_keycode_no_match() {
        for m in MASKS {
            let (_, ctrl, _, _) = bits(m);
            assert!(!matches(3, ctrl, 4, ctrl, m));
        }
    }

    #[test]
    fn rejects_zero_modifier() {
        for m in MASKS {
            let err = validate_trigger(3, 0, m).unwrap_err();
            assert!(err.contains("modifier"));
        }
    }

    #[test]
    fn rejects_junk_only_modifier() {
        // CapsLock alone (macOS 0x10000).
        assert!(validate_trigger(3, 0x1_0000, MAC_MASK).is_err());
        assert!(validate_trigger(3, 0x10, WIN_MASK).is_err());
    }

    #[test]
    fn rejects_modifier_key_as_trigger() {
        for k in MAC_MODIFIER_KEYCODES {
            assert!(validate_trigger(k, 0x4_0000, MAC_MASK).is_err(), "mac {k}");
        }
        for k in WIN_MODIFIER_KEYCODES.iter().copied().chain([0xA5]) {
            assert!(validate_trigger(k, 0x2, WIN_MASK).is_err(), "win {k}");
        }
    }

    #[test]
    fn accepts_shift_only_digit() {
        for m in MASKS {
            let (shift, _, _, _) = bits(m);
            assert_eq!(validate_trigger(25, shift, m), Ok(shift));
        }
    }

    #[test]
    fn accepts_and_normalizes_returns_normalized_mask() {
        let (shift, ctrl, _, _) = bits(MAC_MASK);
        assert_eq!(validate_trigger(3, ctrl | shift | 0x1_0000, MAC_MASK), Ok(ctrl | shift));
    }

    #[test]
    fn emergency_supersets_exact_rejected() {
        for m in MASKS {
            let (k, mods) = emergency_chord(m);
            assert!(validate_trigger(k, mods, m).is_err());
        }
    }

    #[test]
    fn emergency_supersets_extra_modifier_rejected() {
        for m in MASKS {
            let (k, mods) = emergency_chord(m);
            let (shift, ctrl, alt, cmd) = bits(m);
            let extra = [shift, ctrl, alt, cmd]
                .into_iter()
                .find(|b| mods & b == 0)
                .unwrap();
            assert!(validate_trigger(k, mods | extra, m).is_err());
        }
    }

    #[test]
    fn emergency_supersets_partial_modifiers_accepted() {
        for m in MASKS {
            let (k, mods) = emergency_chord(m);
            let one = mods & mods.wrapping_neg(); // lowest single bit
            assert!(validate_trigger(k, one, m).is_ok());
            let (_, _, alt, _) = bits(m);
            assert!(validate_trigger(k, alt, m).is_ok());
        }
    }

    #[test]
    fn swallow_truth_table_exactly_one() {
        let mut swallowing = 0;
        for i in 0..16u8 {
            let ctx = SwallowContext {
                is_emergency: i & 1 != 0,
                lock_acquired: i & 2 != 0,
                matched: i & 4 != 0,
                will_fire: i & 8 != 0,
            };
            if should_swallow(&ctx) {
                swallowing += 1;
                assert!(!ctx.is_emergency && ctx.lock_acquired && ctx.matched && ctx.will_fire);
            }
        }
        assert_eq!(swallowing, 1);
    }

    #[test]
    fn swallow_emergency_never() {
        let ctx = SwallowContext {
            is_emergency: true,
            lock_acquired: true,
            matched: true,
            will_fire: true,
        };
        assert!(!should_swallow(&ctx));
    }

    #[test]
    fn swallow_lock_failed_passes_through() {
        let ctx = SwallowContext {
            is_emergency: false,
            lock_acquired: false,
            matched: true,
            will_fire: true,
        };
        assert!(!should_swallow(&ctx));
    }

    #[test]
    fn keyup_repeat_first_press_then_repeat() {
        let mut s = SwallowedKeys::new();
        assert_eq!(s.key_down(3, true), KeyDownOutcome::SwallowAndFire);
        assert_eq!(s.key_down(3, true), KeyDownOutcome::SwallowNoFire);
        // Repeat is swallowed even if the modifiers were released (swallow=false).
        assert_eq!(s.key_down(3, false), KeyDownOutcome::SwallowNoFire);
    }

    #[test]
    fn keyup_repeat_pass_through_when_not_swallowed() {
        let mut s = SwallowedKeys::new();
        assert_eq!(s.key_down(3, false), KeyDownOutcome::PassThrough);
    }

    #[test]
    fn keyup_repeat_keyup_by_keycode_alone() {
        let mut s = SwallowedKeys::new();
        s.key_down(3, true);
        assert!(s.key_up(3));
        assert!(!s.key_up(3));
    }

    #[test]
    fn keyup_repeat_unrecorded_not_swallowed() {
        let mut s = SwallowedKeys::new();
        assert!(!s.key_up(9));
    }

    #[test]
    fn keyup_repeat_reset_clears() {
        let mut s = SwallowedKeys::new();
        s.key_down(3, true);
        s.reset();
        assert!(!s.key_up(3));
        assert_eq!(s.key_down(3, false), KeyDownOutcome::PassThrough);
    }

    // ── Live table ──

    const F: u16 = 3;
    const CTRL: u64 = 0x4_0000;
    const ENGINE_KEY: u16 = 97;

    fn table(engine_active: bool) -> (HotkeyTable, HotkeyAction) {
        let action = HotkeyAction::ToggleMacro(Uuid::new_v4());
        let bind = |keycode, action| HotkeyBinding { keycode, modifiers: CTRL, action };
        let bindings = vec![bind(F, action), bind(ENGINE_KEY, HotkeyAction::ToggleEngine)];
        (HotkeyTable { bindings, engine_active, swallowed: SwallowedKeys::new() }, action)
    }

    #[test]
    fn hotkey_press_fires_once_and_is_hidden_until_released() {
        let (mut table, action) = table(true);
        let fired = KeyDecision { swallow: true, action: Some(action) };
        let hidden = KeyDecision { swallow: true, action: None };
        assert_eq!(table.key_down(F, CTRL, false, MAC_MASK), fired);
        assert_eq!(table.key_down(F, CTRL, true, MAC_MASK), hidden);
        // The modifier may be let go first.
        assert!(table.key_up(F));
        assert!(!table.key_up(F));
        assert_eq!(table.key_down(F, CTRL, false, MAC_MASK), fired);
        // Its key-up got lost: the next press still counts.
        assert_eq!(table.key_down(F, CTRL, false, MAC_MASK), fired);
    }

    #[test]
    fn other_keys_always_reach_the_app_in_front() {
        let (mut table, _) = table(true);
        let pass = KeyDecision { swallow: false, action: None };
        assert_eq!(table.key_down(F, 0, false, MAC_MASK), pass);
        assert_eq!(table.key_down(F, CTRL | 0x2_0000, false, MAC_MASK), pass);
        assert_eq!(table.key_down(4, CTRL, false, MAC_MASK), pass);
        // Held since before the hotkey was set.
        assert_eq!(table.key_down(F, CTRL, true, MAC_MASK), pass);
        assert!(!table.key_up(F));
    }

    #[test]
    fn engine_off_leaves_only_its_own_hotkey() {
        let (mut table, _) = table(false);
        assert!(!table.key_down(F, CTRL, false, MAC_MASK).swallow);
        assert_eq!(
            table.key_down(ENGINE_KEY, CTRL, false, MAC_MASK),
            KeyDecision { swallow: true, action: Some(HotkeyAction::ToggleEngine) }
        );
    }
}
