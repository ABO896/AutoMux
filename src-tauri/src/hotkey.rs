//! Platform-neutral trigger-chord logic (Phase 11).
//!
//! A trigger is a *chord*: a keycode plus a normalized 4-bit modifier mask
//! (Shift, Control, Alt/Option, Cmd/Win), modifier mandatory. This module is
//! the single definition of modifier normalization, exact matching, trigger
//! validation and the suppression decision. The mask is always passed as a
//! parameter so both platforms' behavior is unit-testable on any host — it is
//! deliberately compiled with no `cfg(target_os)` gate.

use std::collections::HashSet;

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
    keys: HashSet<u16>,
}

impl SwallowedKeys {
    pub fn new() -> Self {
        Self::default()
    }

    /// Key-down step. `swallow` is the result of `should_swallow` for a fresh
    /// press. A keycode already recorded is an auto-repeat (D-11).
    pub fn key_down(&mut self, keycode: u16, swallow: bool) -> KeyDownOutcome {
        if self.keys.contains(&keycode) {
            return KeyDownOutcome::SwallowNoFire;
        }
        if swallow {
            self.keys.insert(keycode);
            KeyDownOutcome::SwallowAndFire
        } else {
            KeyDownOutcome::PassThrough
        }
    }

    /// Key-up step: decided by keycode alone, never modifiers (D-10).
    pub fn key_up(&mut self, keycode: u16) -> bool {
        self.keys.remove(&keycode)
    }

    /// Empty the set (tap/hook re-initialization) so no key is stranded.
    pub fn reset(&mut self) {
        self.keys.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
