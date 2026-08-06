# Pitfalls Research

**Domain:** Global hotkey / symbol-key binding, modifier matching, and process-targeting UI additions to a shipped Tauri 2 + Rust + SolidJS macro-automation app (AutoMux v2.1 "Precision Binding & Targeting")
**Researched:** 2026-08-06
**Confidence:** HIGH for codebase-grounded findings (direct read of `src/keymap.ts`, `src/App.tsx`, `src/components/*.tsx`, `src-tauri/src/platform/macos/observer.rs`, `src-tauri/src/platform/windows/mod.rs`, `src-tauri/src/state/mod.rs`, `src-tauri/src/persistence.rs`) / MEDIUM for general OS-API-behavior claims (verified against Microsoft Learn, Apple Developer documentation, and cross-corroborating community sources — see Sources)

This is a *subsequent-milestone* pitfalls doc: every item below is scoped to what breaks when ADDING symbol/combo binding, modifier-required triggers, process-picker fixes, and a settings page to the **existing** StateActor/Scheduler actor model, CGEventTap/WH_KEYBOARD_LL observer layer, single `HOTKEY_BINDINGS` registry, and SolidJS `createSignal`-only frontend. Several pitfalls below are not hypothetical — they are exact, currently-present code paths read directly from this repo.

## Critical Pitfalls

### Pitfall 1: Layout-dependent keycodes get baked into static "display name" tables

**What goes wrong:**
`keymap.ts` keys its forward map (`DOM_KEYCODE_TO_CGKEYCODE` / `DOM_KEYCODE_TO_VK`) by `KeyboardEvent.code`, which is correct — `e.code` reports *physical position*, is layout-independent, and both CGKeyCode (macOS) and VK-by-scancode (Windows) are themselves physical-position identifiers. That part of the architecture is sound and must be preserved when filling the symbol-key gap.

The bug class is on the **display** side. `CGKEYCODE_TO_NAME` already hardcodes literal US-ANSI glyphs for punctuation positions that exist in the reverse table but are *missing from the forward map* today — e.g. `24: "="`, `27: "-"`, `30: "]"`, `33: "["`, `39: "'"`, `41: ";"`, `42: "\\"`, `43: ","`, `44: "/"`, `47: "."`, `50: "` backtick`. On a non-US physical keyboard (e.g. German QWERTZ, French AZERTY), the *same CGKeyCode* produces a completely different character — CGKeyCode 24 on a German layout is `^`, not `=`. Windows has the identical problem for the OEM range: `VK_OEM_1` is `;` on a US layout but a different key/symbol on many European layouts, and `VK_OEM_3` types `ö` on a German keyboard, not the US-ANSI glyph its literal name implies. This is a documented, layout-dependent API contract on both platforms, not an edge case.

The trigger *matching* logic is unaffected (it compares raw platform-native codes, which is layout-safe by construction) — but the **label the user sees** while capturing/reviewing a binding will lie about what key they physically pressed, on any non-US keyboard. This directly matters for this milestone because filling the "macOS forward-map gap" and "Windows OEM keys absent entirely" (both explicitly in scope) is exactly the work that will multiply the number of hardcoded literal symbol strings in play.

**Why it happens:**
It's tempting to treat CGKeyCode/VK constants as if they carry a fixed semantic character, because on the (usually US) dev machine they *do* resolve to the expected symbol, and there's no compile-time signal that the mapping is layout-dependent.

**How to avoid:**
- Never hardcode a literal punctuation glyph as the CANONICAL display string for a CGKeyCode/VK-OEM entry. Resolve it live instead:
  - **macOS:** `TISCopyCurrentKeyboardInputSource()` → `TISGetInputSourceProperty(source, kTISPropertyUnicodeKeyLayoutData)` → cast to `UCKeyboardLayout` → `UCKeyTranslate(layout, keycode, kUCKeyActionDisplay, 0, LMGetKbdType(), kUCKeyTranslateNoDeadKeysBit, &deadKeyState, ...)` to get the glyph the *current* layout actually produces for that physical key. This must be a Rust-side Tauri command (there is no equivalent WebView JS API to query the OS input source) — e.g. `resolve_key_display_name(native_code: u16) -> String` — called by the frontend in place of a static lookup for punctuation-range codes.
  - **Windows:** `GetKeyboardLayout(0)` to get the active layout HKL, then `MapVirtualKeyExW(vk, MAPVK_VK_TO_VSC, hkl)` to get the scan code, then `ToUnicodeEx(vk, scanCode, keyboardState, buf, buflen, 0, hkl)` (with a keyboard-state array reflecting the Shift bit if you want the shifted glyph) to resolve the live character. `MapVirtualKeyEx(..., MAPVK_VK_TO_CHAR, ...)` alone only gives the *unshifted* character and is a weaker fallback.
  - Pass `kUCKeyTranslateNoDeadKeysBit` (macOS) so a dead-key-producing physical key (e.g. the `^`/`~` key on many European layouts) returns its display glyph immediately instead of requiring a second keystroke or returning an empty string.
- Letters and digits can stay in a static table for this milestone (digits are explicitly descoped; letters are the least layout-volatile) — but any *new* punctuation/OEM entries added for this milestone must go through the live-resolve path, not a copy-pasted literal.
- If live resolution is judged out of scope for time, that must be an explicit, written decision ("non-US layout users may see a US-ANSI label mismatched to their physical key") — not a silent gap.

**Warning signs:**
- A diff that adds new entries to `CGKEYCODE_TO_NAME` / `VK_TO_NAME` as literal string constants for punctuation/OEM codes.
- No new Tauri IPC command for live keycode→glyph resolution appears in the diff that closes UX-13's symbol gap.

**Phase to address:** Symbol/punctuation key mapping phase (the phase that fills the macOS forward-map gap and adds Windows OEM keys) — this must be designed in from the start, not patched afterward, because retrofitting a static table into a live-resolve call touches every call site that currently calls `resolveKeyName`.

---

### Pitfall 2: Modifier matching is subset-match on macOS but exact-match on Windows — and the conflict detector agrees with neither

**What goes wrong (verified by direct code read, not a hypothetical):**

`src-tauri/src/platform/macos/observer.rs`:
```rust
fn matches(&self, keycode: u16, flags: CGEventFlags) -> bool {
    keycode == self.keycode && (flags.bits() & self.modifiers) == self.modifiers
}
```
This is a **subset match**: it only checks that the binding's required bits are *present* in the live flags; any *extra* held modifier is ignored. A binding stored as `Ctrl+F` (modifiers = `0x40000` only) will also fire when the user presses `Ctrl+Shift+F`, `Ctrl+Option+F`, or any other superset.

`src-tauri/src/platform/windows/mod.rs`:
```rust
if binding.keycode == keycode && binding.modifiers == mod_mask {
```
This is an **exact match**. The same `Ctrl+F` binding will *not* fire if Shift is also held on Windows.

This asymmetry means a user who sets up "Ctrl+F" will get different real-world behavior on macOS vs. Windows the moment any other modifier is incidentally held — a direct violation of "a macro that was set up must fire reliably" in the sense that "reliably" implicitly means "the same way on both platforms."

**It compounds with conflict detection.** `check_trigger_key_conflict` (`src-tauri/src/state/mod.rs`) uses exact equality on both platforms:
```rust
if mac.trigger_key == Some(keycode) && mac.trigger_modifiers == modifiers {
```
So a user can register **both** `Ctrl+F` and `Ctrl+Shift+F` as two separate macros with **no conflict warning** (exact-equality conflict check says they're distinct bindings — correctly, by its own logic). But at runtime, on macOS, pressing `Ctrl+Shift+F` fires **both** macros simultaneously (subset-match), because `Ctrl+F`'s binding also matches. On Windows the same two bindings behave as the user expects (only the exact-match macro fires). This is a *new* double-dispatch mechanism, distinct from — but structurally the same failure class as — the dual-registry double-dispatch this project already hit and fixed in Phase 9 Plan 10 (`Single consolidated HOTKEY_BINDINGS registry` decision in PROJECT.md). Nothing in the current test suite exercises the *runtime* `.matches()` / `hook_callback` dispatch path with overlapping modifier sets — the existing tests only exercise `check_trigger_key_conflict`'s exact-equality logic.

**Also relevant (masking):** CGEventFlags carries bits beyond the four user-facing modifiers — Caps Lock is `kCGEventFlagMaskAlphaShift` (0x10000), plus numeric-pad, help, and secondary-Fn masks exist as separate bits in the same `CGEventFlags` bitfield (Apple's own `CGEventFlags` documentation notes a device-independent modifier-flags mask exists precisely because raw flags carry more than the four modifiers). Because macOS's `matches()` ANDs the live flags with `self.modifiers` (only ever populated with the four known bits by `computeModifiers`), Caps Lock happening to be on does **not** currently break matching — but if the matching logic is ever rewritten to compare with `==` (as the exact-match fix in the next paragraph proposes), the comparison **must** mask the live flags down to a known 4-bit set (`Shift|Control|Option|Command = 0x1E0000`) before the equality check, or a Caps-Lock user could never fire any modifier-bound hotkey.

**Left/right modifier distinction:** CGKeyCode has distinct codes for left/right Shift/Option/Control (56/60, 58/61, 59/62 per `CGKEYCODE_TO_NAME`), and Windows has `VK_LSHIFT`/`VK_RSHIFT`/`VK_LCONTROL`/`VK_RCONTROL`/`VK_LMENU`/`VK_RMENU`. Neither platform's *modifier-flag* representation used here (CGEventFlags' `CGEventFlagShift`, or Win32 `MOD_SHIFT`/`GetAsyncKeyState(VK_SHIFT)`) distinguishes which physical side was pressed — L/R distinction for CGEventFlags requires private `NX_DEVICEL*KEYMASK`/`NX_DEVICER*KEYMASK` bits not exposed by the `core-graphics` crate's `CGEventFlags` type used here, and Win32's `GetAsyncKeyState(VK_SHIFT)` merges both sides identically. This is not a bug to fix — it's a hard platform/API ceiling — but it must be a **documented decision**, not a silent gap, so nobody scopes "left-Ctrl-only bindings" into this milestone by mistake.

**Why it happens:** The two platform observer files were implemented independently (macOS first, Windows mirrored later per PROJECT.md's Phase 8/9 history) and each author chose the semantic that looked "obviously correct" in isolation — subset-match reads naturally as "these modifiers must be held" without thinking about extras; exact-match reads naturally as "this is the chord." Nobody wrote a cross-platform test pinning one semantic.

**How to avoid:**
1. Pick one semantic — **exact match, masked to the known 4-bit modifier set**, is recommended: it matches user intent ("this exact chord fires this macro") and avoids the double-dispatch class of bug entirely.
2. Change macOS's `matches()` to: `keycode == self.keycode && (flags.bits() & KNOWN_MODIFIER_MASK) == self.modifiers`, with `KNOWN_MODIFIER_MASK = CGEventFlagShift|CGEventFlagControl|CGEventFlagAlternate|CGEventFlagCommand` (`0x1E0000`) — this makes Caps Lock/Fn/NumPad state irrelevant, matching Windows' `build_mod_mask()` which already only enumerates the four known VKs.
3. `check_trigger_key_conflict` already uses exact equality — once runtime matching is also exact, the conflict detector and the runtime dispatcher are provably in agreement; add a test asserting this (see below).
4. Add a shared-semantics unit test on **both** platforms (mirroring the existing `cg_event_flag_constants` / `windows_mod_constants` convention) with a concrete vector: "binding Ctrl+F fires on Ctrl+F, does NOT fire on Ctrl+Shift+F" — run on both `observer.rs` and `windows/mod.rs`.

**Warning signs:**
- Any PR that touches `HotkeyBinding::matches` or the Windows `binding.modifiers == mod_mask` comparison without updating both platforms together.
- No test exists today that calls `.matches()` directly with a superset of modifiers — its absence is itself the warning sign this bug is live and undetected.

**Phase to address:** A dedicated "modifier matching consistency" phase, sequenced **before** the combo-capture UI phase — the capture UI's correctness is meaningless if the two backends disagree about what a captured chord means at runtime.

---

### Pitfall 3: The Windows premature-commit bug is caused by a table asymmetry that will silently come back if "fixed" the wrong way

**What goes wrong:**
This is the shipped, known live bug (UX-13 partial). Root cause, confirmed by direct comparison of the two lookup tables in `keymap.ts`:

- `DOM_KEYCODE_TO_VK` (Windows) **includes** modifier-key entries: `ShiftLeft/Right → 0x10`, `ControlLeft/Right → 0x11`, `AltLeft/Right → 0x12`, `MetaLeft/Right → 0x5b/0x5c`.
- `DOM_KEYCODE_TO_CGKEYCODE` (macOS) **omits** all modifier-key `e.code` entries entirely.

`startCapture`'s `onKeyDown` in `App.tsx` calls `domKeycodeToNative(e.code)` on every keydown and commits immediately if the result is non-null:
```ts
const nativeCode = domKeycodeToNative(e.code);
if (nativeCode === null) return;
onCommit(nativeCode, mods);
```
On Windows, pressing Ctrl as the first key of a combo resolves to `0x11` (non-null) and **commits instantly** — the binding becomes bare "Ctrl" before the second key is ever pressed. On macOS, the same code path returns `null` for a bare modifier press (table has no entry), the guard clause returns early, and capture correctly keeps waiting for a real key. The two platforms only "agree" today by accident of an incomplete table, not by design.

**Why it happens:** The capture state machine has no explicit concept of "this keydown was a modifier-only press, keep waiting" — it relies entirely on the lookup table returning `null` to prevent a premature commit. That's an implicit contract nobody documented, so it silently diverges the moment one platform's table is more complete than the other's.

**Consequence for this milestone specifically:** Filling in the macOS forward-map gap (Pitfall 1) is exactly the kind of change that tempts a "complete the table for consistency" pass — and if modifier `e.code` entries get added to `DOM_KEYCODE_TO_CGKEYCODE` "for completeness" without also fixing the state machine, this reintroduces the identical premature-commit bug on macOS that is currently being fixed on Windows.

**How to avoid:**
- Add an explicit modifier-code guard in `onKeyDown`, checked *before* the table lookup, on both platforms:
  ```ts
  const MODIFIER_CODES = new Set([
    "ShiftLeft", "ShiftRight", "ControlLeft", "ControlRight",
    "AltLeft", "AltRight", "MetaLeft", "MetaRight",
  ]);
  if (MODIFIER_CODES.has(e.code)) {
    // update recordingModifiers() for the live chip preview, do NOT commit
    return;
  }
  ```
- This makes the "don't commit on a bare modifier" behavior an explicit invariant instead of an accidental side effect of table sparseness — it survives table completion on either platform.
- Only commit on a genuinely non-modifier keydown, using whatever `computeModifiers(e)` reports as the modifier bits held *at that instant*.

**Warning signs:**
- Any diff that adds `ShiftLeft`/`ControlLeft`/`AltLeft`/`MetaLeft` (or their Right variants) to `DOM_KEYCODE_TO_CGKEYCODE` without a corresponding `MODIFIER_CODES` guard change in `App.tsx`'s `startCapture`.
- Manual test: on macOS, start capture, press-and-release Cmd alone — if this ever silently commits a binding, the guard is missing or broken.

**Phase to address:** Capture state machine rework phase — this is foundational and should land before or together with the symbol-key mapping phase, since both touch the same `onKeyDown` commit path.

---

### Pitfall 4: OS/WebView-swallowed key combos make capture silently do nothing, which reads as "the app is broken"

**What goes wrong:**
Several combos never reach the WebView's `keydown` handler at all, regardless of `document.addEventListener(..., true)` capture-phase registration and `preventDefault()`/`stopPropagation()`:
- **macOS:** Cmd+Tab (app switcher), Cmd+Q (quit — though AutoMux should never bind its own quit shortcut), Cmd+Space (Spotlight), many F-key system functions (Mission Control, Dashboard, brightness/volume media keys) are consumed by the window server / system before delivery to any application's view hierarchy.
- **Windows:** the Win key and many Win+key combos, Alt+Tab, are consumed by the shell/Explorer before the foreground app's message queue sees them.

If the capture UI's only feedback is "nothing happens" (no commit, no error), a user who tries to bind one of these combos experiences pure silence — no different from the widget being unresponsive, or their keypress not registering — with no way to tell "this combo can't be captured this way" from "the app crashed."

**A subtler asymmetry worth documenting:** the app's *runtime* trigger dispatch does **not** go through the WebView — it goes through the OS-level `CGEventTap` (HID-location tap, sees raw events before most window-server consumption) and `WH_KEYBOARD_LL` (lowest-level hook, sees Alt+Tab and the Windows key before the shell consumes them, per Microsoft's documented hook ordering). This means some of these combos genuinely *could* fire correctly at runtime if a binding for them existed — but the in-app capture UI can never produce that binding, because capture happens in the WebView layer where the OS already intercepted the keys. This gap between "what capture can produce" and "what the runtime tap could theoretically dispatch" should be a documented product decision, not a silent inconsistency users discover by trial and error.

**How to avoid:**
- Maintain an explicit, documented denylist of known-unavailable combos and proactively communicate it in the capture UI (e.g., a static hint: "System shortcuts like Cmd+Tab, Cmd+Q, the Windows key, and most F-key media functions can't be captured here — pick a different combo") rather than relying on users to infer the reason from silence.
- Never treat "the keydown listener never fired" as equivalent to "user is still deciding, keep waiting indefinitely" — add a reasonable idle affordance (the existing Escape-to-cancel handles explicit cancel, but there's no timeout or hint for the "stuck because unsupported combo" case).
- Do not attempt to route around this by widening the CGEventTap subscription mask to try to "catch" system combos closer to the source for capture purposes — that is a runtime-dispatch concern, not a capture-UI concern, and touching the tap mask risks Pitfall 12(d) below.

**Warning signs:** User reports "the key capture box does nothing when I press X" for any of the combos listed above; no static list of unsupported combos exists in the codebase or UI copy.

**Phase to address:** Capture UX phase (same phase as Pitfall 3) — needs a denylist and explicit "can't capture this" messaging as part of the same state-machine rework, not a follow-up patch.

---

### Pitfall 5: Bare-key validation is not enforced end-to-end — frontend-only enforcement is bypassable

**What goes wrong:**
The new v2.1 rule ("Triggers require a modifier — bare single-key binds no longer hijack ordinary typing") has no backend enforcement today. Direct read of `resolve_trigger_key_update` and `check_trigger_key_conflict` in `state/mod.rs` shows they check for **conflicts**, never for "does this binding have a modifier." `MacroConfig.trigger_modifiers` defaults to `0` via `#[serde(default)]` and nothing rejects `trigger_modifiers == 0` when `trigger_key.is_some()`.

If only the frontend capture widget is changed to require a modifier before allowing commit, the rule is trivially bypassable through any other path that constructs a `MacroConfig` and calls the IPC layer directly — a hand-edited profile JSON re-imported, a future scripting/import feature, or simply a stale/cached frontend build talking to a newer backend. Any of these can silently recreate the exact "bare key hijacks ordinary typing" problem this milestone exists to close.

**Why it happens:** It's natural to treat the capture widget as "the" enforcement point since it's the only UI surface today — but Tauri IPC commands are the actual trust boundary, and the existing codebase pattern (e.g. `sanitize_name` in `persistence.rs`, `check_trigger_key_conflict` in `state/mod.rs`) is to enforce invariants at the Rust layer regardless of what the frontend does.

**How to avoid:**
- Add the modifier-required check inside `resolve_trigger_key_update` (the single choke point already shared by `Intent::SetMacroTriggerKey`, `Intent::UpdateMacro`, and `AddMacro`'s trigger-key path) — reject `Some(key)` paired with `modifiers == 0` with a clear error string, mirroring the existing conflict-error string format (`'Key F5 is already assigned to "..."'`) so the frontend's existing error-parsing regex pattern in `handleCreateMacro`/`handleSaveMacro` can be extended rather than replaced.
- Keep the frontend-side guard too (better UX — fail fast before a round trip), but treat it as a UX nicety, not the security/correctness boundary.

**Warning signs:** `grep -n "trigger_modifiers == 0\|modifier.*required" src-tauri/src/state/mod.rs` returns nothing once this phase should have added the check.

**Phase to address:** Migration & validation phase (paired with Pitfall 6 below — the same phase that decides what happens to existing bare-key bindings must also add the forward-going rejection, or newly-created bindings could re-populate the exact state the migration just cleaned up).

---

### Pitfall 6: Migrating existing bare-key bindings can silently wipe working macros — this project has already shipped and fixed the same failure *shape* once

**What goes wrong:**
Every macro saved before this milestone has `trigger_modifiers: 0` (the field's `#[serde(default)]` value) for any `trigger_key` it has — there is no way, today, to distinguish "user intentionally has a bare-key binding" from "field didn't exist yet." Once bare keys become illegal, **every existing trigger-key binding in every saved profile is retroactively invalid** the moment this ships.

Concretely, this migration can go wrong in the exact ways the question anticipates, each grounded in this codebase's own history:
- **Silent data loss:** a migration that does `if trigger_modifiers == 0 { trigger_key = None }` unconditionally on load clears the trigger with zero user-visible signal — the macro card still renders (name, target app, steps all intact), so nothing *looks* different, but the macro that fired yesterday silently never fires again. This is the single worst outcome given the Core Value ("a macro that was set up must fire reliably").
- **Macros that appear present but never fire:** same mechanism as above — the UI has no distinct visual state for "trigger was stripped by migration" vs. "user never set a trigger," so there's no way for the user to even discover what happened without inspecting the JSON.
- **Migration running twice:** if the transform lives in the load path itself (re-run on every `load_profile` call) rather than being gated by a version marker, repeated loads of the same file could compound side effects if the migration does anything beyond a pure strip (e.g., auto-assigning a default modifier and re-running conflict checks against itself on every load).
- **Downgrade corruption:** if migration mutates and re-persists the profile on disk, a later rollback to a v2.0 binary would read a file whose shape v2.0 never wrote, and v2.0's `resolveKeyName` would render unknown codes as `"Key {n}"` fallback strings — not corruption exactly, but an undocumented downgrade break.
- **This project has already hit and fixed the load-clobbers-state failure shape once:** the `failed_load_does_not_wipe_saved_default_profile` test in `persistence.rs` exists precisely because an earlier bug let a *failed* `load_profile` call wipe `default.json`'s in-memory macros before the new (failed) load was confirmed. The established fix pattern — never mutate persisted state as a side effect of a read/load operation; only commit destructive changes after an explicit, successful, user-visible step — is the exact pattern this migration must reuse.

**How to avoid:**
1. **Add a schema/profile version field.** `ProfileData` has no `version` field today. Add one (`#[serde(default)] pub version: u32`, defaulting to `0` for pre-migration files) so migrations are gated and provably idempotent — "if version >= N, skip."
2. **Fail closed, not silent-clear.** On load, detect `trigger_key.is_some() && trigger_modifiers == 0` as a "legacy bare binding." Do not clear it. Instead:
   - Mark the macro as needing attention (e.g., a new `needs_modifier: bool` transient field, or simply treat it as functionally disabled at the scheduling/hotkey-registration layer until the user re-binds it), AND
   - Surface it persistently in the UI — reuse the existing `auto-save-error-banner` pattern (a dismiss-resistant, always-visible-until-fixed banner), not a 3-second toast, since the user must take action for the macro to work again.
3. **Never write the migrated (lossy) state back to disk automatically.** Keep the migration a pure, non-persisting, idempotent *read-time* transform — mirroring the `failed_load_does_not_wipe_saved_default_profile` pattern of "a load never silently mutates what's on disk." Only persist the fix once the user explicitly re-binds (which goes through the normal auto-save path already).
4. **Add a test mirroring the existing one:** e.g. `legacy_bare_trigger_binding_survives_load_without_silent_clear` — assert the loaded in-memory macro still carries its original `trigger_key`/`trigger_modifiers == 0` (or an explicit "needs modifier" flag) rather than asserting the key silently vanished, and assert the on-disk file is byte-identical before/after the load (same `before == after` assertion style already used in `persistence.rs`).

**Warning signs:** any code path with `if trigger_modifiers == 0 { trigger_key = None }` (or equivalent) inside `load_profile` / `load_or_create_default`; absence of a `version` field on `ProfileData`; absence of a persistence test asserting on-disk bytes are unchanged by a load that encounters a legacy bare binding.

**Phase to address:** Migration & validation phase — must ship **atomically with or before** the "bare keys are illegal" validation change (Pitfall 5), never after; shipping validation first without the migration means the very next app launch turns every existing user's trigger keys into rejected state with no guided recovery path.

---

### Pitfall 7: The process-picker's remaining defect is a native-`<select>` timing problem, not a data/diffing problem — don't re-apply the diffing fix that already failed once

**What goes wrong:**
The stale-DOM-node-reuse bug (`<For>` reference-diffing rebuilding every `<option>`) is already fixed — `handlePickerFocus` now merges by `identifier` to preserve object references for unchanged apps, specifically to avoid a second, previously-attempted fix (`reconcile(result, { key: "identifier" })`) that silently broke reactivity entirely, because `reconcile` is designed for `createStore`'s Proxy-based fine-grained writes, and this project's `apps` signal is a plain `createSignal` (project convention: no `createStore` anywhere) — `reconcile` mutates the previous array in place and returns the same reference, so `createSignal`'s reference-equality check swallowed every update, freezing the picker on its initial empty state. **Do not re-attempt any `reconcile`-based fix on a plain `createSignal` — it is a proven dead end in this codebase, not a hypothesis.**

The remaining defect ("no stuck 'Loading' on first open") is a different mechanism: `handlePickerFocus` fires the async `list_running_apps` fetch on the `<select>`'s `onFocus` event, which coincides with (or fractionally precedes) the OS opening its **native** popup menu. On macOS, `<select>` renders as a native NSPopUpButton-style menu; opening it is a form of the same window-server GUI interaction as any other modal system menu. On the very first open, there is no prior warm data — `apps()` is empty — so whatever the native popup captures at open time is all the user can see; if the async IPC round-trip (list enumeration) resolves at all after the popup has already rendered its snapshot, updating `<option>` nodes of an *already-open* native select is unreliable and inconsistent across engines/OS builds, so the fix already shipped for DOM-node-identity does not by itself guarantee the update is visible while the menu is open. This produces the "stuck on Loading" experience specifically on the *first* open of a session, when there's no cached data to show immediately.

**What NOT to attempt:**
- Do not try to fix this by further tuning `<For>` diffing or reference-preservation — that class of fix is already applied and addresses a *different* bug (node identity), not this one (visibility timing of an open native popup).
- Do not attempt synchronous open-then-populate tricks via focus/blur sequencing (force-blur to "reset" the select, then refocus) — this is fragile, differs by OS/WebView build, and a `blur()` call will simply close the native menu rather than letting you repopulate it invisibly.
- Do not assume Windows and macOS behave identically here — native `<select>` rendering is OS-owned on both platforms but the specific modal/blocking characteristics of the popup differ across WebView2 (Windows) and WKWebView (macOS); a fix validated only on one platform should not be assumed to close the bug on the other without separate verification.

**Robust pattern:**
1. **Keep the picker's data warm proactively**, not reactively-on-open. Reuse the existing 3-second polling `createEffect` pattern already in `App.tsx` (used for accessibility/input-monitoring checks) — add a low-frequency (e.g. 5–10s) background refresh of `apps()` so the list is already populated by the time *any* picker opens, on the very first open included. `onFocus` becomes a "refresh for next time" trigger, not the sole population path, eliminating the empty-first-open case structurally rather than by timing luck.
2. **Consider replacing the native `<select>` for this field with a custom (non-native) combobox/listbox** — a button that toggles an absolutely-positioned, plain-DOM dropdown list, built with the project's existing Tailwind/SolidJS conventions (consistent with the custom `toggle-track` control already used elsewhere, so it isn't a foreign pattern). This sidesteps native-popup OS differences entirely and is the standard, portable fix for "a dropdown needs to show async/loading state" in web UIs generally — it gives full control over when the list updates, whether "Loading…" is visible, and whether the currently-open dropdown reflows under the pointer.
3. If a background refresh happens while a *custom* listbox is visibly open, buffer the update and apply it only when the list closes (not the instant the fetch resolves) — this avoids rows shifting under an open menu and causing mis-selection, which is a real risk once re-focus-triggered refetches are no longer the only refresh path.

**Warning signs:** Any fix attempt centered on `<For>`/`reconcile`/array-identity for this specific complaint; no background-refresh interval exists; the picker only ever populates from an `onFocus` handler.

**Phase to address:** Process picker fix phase — should be scoped as its own small phase since the fix (background warm-cache, possibly a custom listbox) is orthogonal to the hotkey/modifier work and independently testable.

---

## Regression Risks to Shipped v2.0 Behavior (Section f)

Each row is a specific, plausible way this milestone's changes could break behavior v2.0 already shipped and verified.

| Regression risk | Why this milestone threatens it | Warning sign | Prevention |
|---|---|---|---|
| **Hardcoded Cmd/Ctrl+Shift+Q emergency stop stops firing** | The emergency-stop block reads `CGEventFlags::CGEventFlagCommand`/`CGEventFlagShift` and the literal `Ctrl`/`Shift` `GetAsyncKeyState` calls inline, independently of `HotkeyBinding::matches`/`build_mod_mask`. If Pitfall 2's fix is implemented by extracting a single shared "does this event match this binding" helper and someone reuses it for the emergency-stop check too (natural-looking DRY refactor), a bug in the new shared matching logic takes the emergency stop down with it — the single worst possible regression given this project's safety semantics (held-input flush on emergency stop). | Any diff touching the `keycode == 12 && has_cmd && has_shift` block (macOS) or the `keycode == 0x51 && ctrl_down && shift_down` block (Windows), or any diff that makes the emergency-stop check call into the same function used for configurable-hotkey matching. | Keep the emergency-stop check fully independent and hardcoded, exactly as it is today — explicitly do NOT route it through the new generalized modifier-matching helper. If it is ever shared, add a dedicated cross-platform regression test that pins Cmd/Ctrl+Shift+Q firing under the new matching code, run before merge. |
| **Hotkey conflict detection and runtime dispatch disagree again** | Pitfall 2 already shows `check_trigger_key_conflict` (exact-equality) and the pre-fix runtime `matches()` (subset on macOS) disagree today. Whichever semantic is chosen for the fix must be applied to BOTH the conflict check and the runtime dispatcher identically, or UX-11/UX-12 (conflict warnings, same-input overlap warnings) silently stop being trustworthy for the new symbol/modifier combos this milestone adds. | Any PR that changes matching semantics in `observer.rs`/`windows/mod.rs` without a corresponding change to `check_trigger_key_conflict` in `state/mod.rs`, or vice versa. | Treat "conflict detection" and "runtime dispatch" as one semantic with two call sites; add the cross-platform test from Pitfall 2 as the single source of truth both are checked against. |
| **Injected-event filtering breaks for symbol-key injection on Windows, causing a macro to re-trigger its own hotkey** | Symbol/OEM keys are the first key range in this project that may require a Windows injection path beyond the simple `wVk` + `dwFlags` `SendInput` used today (some OEM symbols may need `KEYEVENTF_UNICODE` + `wScan` rather than a stable VK, depending on layout). Any new/alternate injection path must still stamp the same injected-event marker the existing `flags_indicate_injected` check relies on, or a macro typing a symbol via a hotkey could register in `HELD_INPUTS`/the macOS `REGISTRY`, or spuriously satisfy another hotkey binding, exactly the class of bug the existing `LLMHF_INJECTED` / `flags_indicate_injected` guards exist to prevent. | Any new key-injection function alongside `send_key_event` that constructs an `INPUT`/`KEYBDINPUT` without setting the same `dwExtraInfo`/flags-injected marker, or any new macOS `CGEvent` creation path that skips `set_integer_value_field(EVENT_SOURCE_USER_DATA, LLMHF_INJECTED)`. | Route any new symbol-injection path through the same single choke point (`send_key_event`-equivalent) and injected-marker convention used today. Add a manual/automated check: bind a macro that injects a symbol via a hotkey, verify its own synthetic keystrokes never populate `HELD_INPUTS`/`REGISTRY` and never spuriously satisfy a different hotkey binding. |
| **CGEventTap subscription mask gets widened again, reintroducing the system-wide responsiveness tax** | Building a "live modifier chip while capturing" UI (already implemented correctly via WebView `KeyboardEvent.shiftKey/ctrlKey/altKey/metaKey`, which DOES receive modifier-only keydowns) might tempt a developer to add `CGEventType::FlagsChanged` to the OS-level `CGEventTap`'s subscription `vec![...]` (currently narrowed to exactly 8 types) — conflating "I need the capture UI to see modifier taps" (already solved, WebView-side, zero tap involvement) with "so the system tap needs to see them too" (false — the tap is for RUNTIME dispatch, a completely separate concern). Re-widening the mask reintroduces exactly the system-wide input-lag regression the G-09-1a mask-narrowing fix (recorded in PROJECT.md Key Decisions) eliminated. | Any diff adding a 9th `CGEventType` (especially `FlagsChanged`) to the `vec![...]` passed to `CGEventTap::new` in `observer.rs`. | The capture widget's `recordingModifiers`/`modifierChips` already work without touching the tap — any report of "modifier chips don't update while held" should be diagnosed as a WebView/JS-side bug (or a `startCapture` guard issue per Pitfall 3), never treated as justification for widening the system-wide tap mask. |
| **Parallel macro execution silently breaks for symbol/combo-triggered macros** | EXEC-01/EXEC-02 (parallel execution, no block/queue/cancel) required 3 rounds of gap-closure last milestone (stuck-input HoldRelease bypass, hotkey-rebind rollback, dual-registry double-dispatch) — all in the same `HOTKEY_BINDINGS`/dispatch code this milestone is now modifying again for modifier semantics. Any change to `matches()`/`build_mod_mask()`/`build_hotkey_bindings_vec` risks reopening one of those three previously-closed gaps if the refactor isn't scoped carefully. | Any macro that used to fire in parallel with another now appears to block, queue, or cancel when both are bound with overlapping modifier chords. | Re-run (or write, if not already automated) the scheduler concurrency tests that closed EXEC-01/EXEC-02 as part of verifying the modifier-matching phase, not just as a general regression pass — specifically exercise two macros bound to chords that are supersets/subsets of each other under the new matching semantics. |

## Technical Debt Patterns

| Shortcut | Immediate Benefit | Long-term Cost | When Acceptable |
|----------|-------------------|-----------------|------------------|
| Static US-ANSI literal glyphs in `CGKEYCODE_TO_NAME`/`VK_TO_NAME` instead of live `UCKeyTranslate`/`ToUnicodeEx` resolution | No new Tauri IPC command needed; ships faster | Silently mislabels captured keys for every non-US-layout user; grows worse with every symbol key added this milestone | Only acceptable if explicitly documented as a known limitation in the UI/release notes — never as a silent gap |
| Frontend-only enforcement of "modifier required" (skip the backend `resolve_trigger_key_update` check) | Faster to ship the capture-UI half of the rule | Bypassable via direct IPC calls (hand-edited profile JSON, future import feature, stale frontend build) — silently reopens the exact bug this milestone exists to close | Never acceptable — this project's own convention (`sanitize_name`, `check_trigger_key_conflict`) is backend-enforced invariants |
| Migrating bare-key bindings by silent in-place clear on load | Simplest possible migration code | Directly recreates the "macro appears present but never fires" failure class this project has already paid down once (`failed_load_does_not_wipe_saved_default_profile`) | Never acceptable given Core Value |
| Leaving `<select>`-based process picker as-is and only tuning the fetch timing | No new component needed | Native-popup timing issues are OS/WebView-build-dependent and may resurface on a WKWebView/WebView2 update outside this project's control | Acceptable short-term if a background-warm-cache fix (item 1 in Pitfall 7) ships now, with the custom-listbox rewrite deferred as a documented follow-up |

## Integration Gotchas

| Integration | Common Mistake | Correct Approach |
|-------------|----------------|-------------------|
| macOS `UCKeyTranslate` | Calling it without `kUCKeyTranslateNoDeadKeysBit` and getting an empty string / requiring a phantom second keystroke for dead-key positions | Always pass `kUCKeyTranslateNoDeadKeysBit` with `kUCKeyActionDisplay` when resolving a display label (not when actually emulating typed text) |
| Windows `MapVirtualKeyEx`/`ToUnicodeEx` | Using `MapVirtualKeyEx(..., MAPVK_VK_TO_CHAR, ...)` alone and assuming it gives the Shift-modified glyph | `MAPVK_VK_TO_CHAR` only returns the *unshifted* character; pass a keyboard-state array with the Shift bit set to `ToUnicodeEx` to get the shifted glyph |
| Windows `WH_KEYBOARD_LL` + `GetAsyncKeyState` | Querying `GetAsyncKeyState` for the *same key* whose down-event is currently being delivered to the hook and expecting fresh state (documented ordering: `WH_KEYBOARD_LL` fires *before* the OS updates the state `GetAsyncKeyState` reads) | Only query `GetAsyncKeyState` for *other* keys (the modifiers) relative to the key that triggered this specific hook invocation — which is exactly what `build_mod_mask()` already does (queries Shift/Control/Alt/Win while the *main* key's event is being handled). If a future change makes a modifier itself the "trigger" key being evaluated in the same callback invocation, that specific key's `GetAsyncKeyState` read is unreliable — track modifier down/up state via the hook's own `WM_KEYDOWN`/`WM_KEYUP` stream instead of `GetAsyncKeyState` if this scenario ever arises |
| `NSWorkspace`/`EnumWindows` process enumeration feeding the picker | Assuming the enumerated list is stable for the duration a native `<select>` stays open | Treat any enumeration result as a point-in-time snapshot; never assume it's still accurate by the time a slow user finishes interacting with an already-open native popup |

## Performance Traps

| Trap | Symptoms | Prevention | When It Breaks |
|------|----------|------------|-----------------|
| Adding `CGEventType::FlagsChanged` (or any additional type) to the CGEventTap subscription mask for capture-UI convenience | System-wide input lag returns, matching the exact symptom the G-09-1a fix eliminated (100ms+ hotkey/macro system lag reported by the user) | Never touch the tap mask for capture-UI needs — the WebView already receives everything the capture widget needs | Immediately, system-wide, for every application on the machine — not just AutoMux |
| Re-fetching the running-apps list on every picker `onFocus` with no cache/interval ceiling | Excess `NSWorkspace`/`EnumWindows` enumeration calls if a user repeatedly opens/closes the picker while browsing macros | Add the background-warm-cache interval from Pitfall 7 so `onFocus` becomes a supplementary refresh, not the sole trigger, and consider a minimum re-fetch interval | Noticeable on machines with many running processes/windows, or on rapid repeated picker opens |

## Security Mistakes

| Mistake | Risk | Prevention |
|---------|------|------------|
| Trusting the frontend's "modifier required" check as the sole enforcement of the new validation rule | Any other IPC caller (hand-edited profile import, future scripting feature, stale build) can recreate bare-key hotkey hijacking of ordinary typing | Enforce in `resolve_trigger_key_update` (Rust), matching this project's existing backend-enforced-invariant convention |
| Persisting a "fixed" (lossy) migrated profile back to disk automatically during a read/load operation | Repeats the exact data-loss shape this project already found and fixed (`failed_load_does_not_wipe_saved_default_profile`) — a load-time side effect silently destroys user data before an explicit save | Keep migration a pure, non-persisting, idempotent in-memory transform on load; only persist through the normal explicit auto-save path once the user has acted |

## UX Pitfalls

| Pitfall | User Impact | Better Approach |
|---------|-------------|-------------------|
| Capture UI leaves `triggerKeyRecording` open indefinitely if the user starts holding a modifier, then clicks away or blurs the window instead of pressing Escape or a second key (no blur/click-outside cancel exists today) | The widget appears stuck in "Press a key…" state; the user isn't sure if the app registered anything | Add a window-blur or click-outside-the-widget handler that cancels capture the same way Escape does, especially relevant now that "hold a modifier, then decide" is a much more common interaction pattern once combos are supported |
| Capture UI gives no feedback when the user presses a system-swallowed combo (Pitfall 4) | Feels indistinguishable from the app being unresponsive | Add explicit denylist messaging, as detailed in Pitfall 4 |
| Migrated legacy bare-key bindings shown identically to any other "no trigger set" macro | User can't tell "this macro used to work and now doesn't" from "I never finished setting this one up" | Give the "needs modifier, previously worked" state its own distinct visual treatment (e.g. a warning-colored badge, not the neutral "Set key…" placeholder), as detailed in Pitfall 6 |

## "Looks Done But Isn't" Checklist

- [ ] **Symbol key capture:** Often missing the live `UCKeyTranslate`/`ToUnicodeEx` display-resolution path — verify the display label is correct on a non-US test layout (System Settings → Keyboard → add a second, non-US input source and switch to it), not just that the binding fires
- [ ] **Modifier combo matching:** Often missing a shared matching semantic across platforms — verify with the exact test vector from Pitfall 2 (bind Ctrl+F, confirm Ctrl+Shift+F does NOT also fire it, on BOTH macOS and Windows)
- [ ] **Bare-key migration:** Often missing backend enforcement (Pitfall 5) even when the migration itself (Pitfall 6) is done — verify a hand-crafted IPC call (or a manually edited profile JSON re-imported) with `trigger_modifiers: 0` is rejected, not silently accepted
- [ ] **Process picker fix:** Often "fixed" only for the already-solved DOM-node-identity bug — verify specifically the *first-ever-open-of-a-session* case (fresh app install / cleared app data) shows a populated (or at least visibly loading, then populated) list, not a permanently stuck "Loading…"
- [ ] **Settings page self-exclusion:** Often missing the *process-picker* level check (AutoMux excluded from the picker's own enumerated list) as well as the *runtime targeting* level check (AutoMux's own bundle identifier/process rejected even if somehow set as a target) — verify both, not just one

## Recovery Strategies

| Pitfall | Recovery Cost | Recovery Steps |
|---------|----------------|------------------|
| Subset/exact modifier-match asymmetry shipped and users have overlapping bindings that now misbehave differently post-fix | MEDIUM | Once the unified semantic ships, re-run `check_trigger_key_conflict` retroactively against all saved profiles at load time and surface a one-time "these bindings now conflict under the corrected matching rules" notice, rather than silently changing behavior with no explanation |
| Migration silently clears bare-key bindings despite the guidance above (if it ships anyway) | HIGH | Because the fail-closed pattern (Pitfall 6) keeps disk state untouched, recovery is possible: ship a follow-up patch that re-reads the *original* on-disk `trigger_key`/`trigger_modifiers` values (never overwritten) and re-surfaces them as "needs modifier" rather than requiring users to manually recall and re-enter every binding |
| Process-picker fix regresses on one platform only (e.g. background-cache fix works on Windows/WebView2 but WKWebView still shows the stale-popup issue) | LOW | The background-warm-cache approach (Pitfall 7, item 1) is independently effective even if the native-popup timing issue isn't fully solved on one platform — verify per-platform before committing to "fixed," and fall back to the custom-listbox approach (item 2) only for the platform that still needs it |

## Pitfall-to-Phase Mapping

| Pitfall | Prevention Phase | Verification |
|---------|-------------------|----------------|
| 1. Layout-dependent display-name hardcoding | Symbol/punctuation key mapping phase | Manual test on a non-US input source (macOS: add German/French keyboard layout in System Settings and switch to it; Windows: add a non-US layout in Language settings) — captured key's display label matches what that layout actually produces for the physical key |
| 2. Subset-vs-exact modifier matching asymmetry | Modifier matching consistency phase (before combo-capture UI phase) | New cross-platform unit test: Ctrl+F binding fires on Ctrl+F, does not fire on Ctrl+Shift+F, on both `observer.rs` and `windows/mod.rs` |
| 3. Windows premature-commit / modifier-only commit bug | Capture state machine rework phase | Manual test: start capture, press-and-release Ctrl (or Cmd) alone with no second key — must NOT commit, on both platforms |
| 4. OS-swallowed combos silently do nothing | Capture UX phase (same phase as #3) | UI copy/denylist review; manual test attempting to capture Cmd+Tab / Alt+Tab / the Windows key confirms explicit messaging appears instead of silence |
| 5. Bare-key rejection missing at the backend | Migration & validation phase | Direct IPC test (bypassing the frontend) confirms `bind_hotkey`/`add_macro`/`update_macro`/`set_macro_trigger_key` all reject `trigger_modifiers == 0` with a non-null `trigger_key` |
| 6. Bare-key migration data-loss risk | Migration & validation phase (ships atomically with #5) | New persistence test (`legacy_bare_trigger_binding_survives_load_without_silent_clear`-style) asserting on-disk bytes are unchanged by a load, and the loaded macro is marked "needs modifier" rather than stripped |
| 7. Process picker stuck-Loading / native-popup timing | Process picker fix phase | Manual test: fresh app install (no cached `apps()` data), open the picker for the very first time in the session — list is populated (or visibly transitions from Loading to populated) rather than permanently stuck |
| Regression: emergency stop | Modifier matching consistency phase (as a guard against its own refactor) | Cross-platform manual/automated test that Cmd/Ctrl+Shift+Q still fires and flushes held inputs after the modifier-matching change ships |
| Regression: conflict detection vs. runtime dispatch drift | Modifier matching consistency phase | Same test as Pitfall 2 doubles as this verification — conflict detector and runtime dispatcher must agree on every test vector |
| Regression: injected-event filtering for symbol injection | Symbol/punctuation key mapping phase (if a new Windows injection path is needed) | Manual test: bind a macro to type a symbol via hotkey, confirm its own synthetic keystrokes never appear in `HELD_INPUTS`/`REGISTRY` nor spuriously satisfy a different binding |
| Regression: CGEventTap mask widened | Any phase touching `observer.rs`'s capture UI wiring | Code-review gate: reject any diff adding a 9th `CGEventType` to the tap's subscription `vec![...]` without an explicit, separately-justified decision |
| Regression: parallel execution guarantees (EXEC-01/EXEC-02) | Modifier matching consistency phase | Re-run existing scheduler concurrency tests plus a new case: two macros bound to modifier-chord supersets/subsets of each other still execute independently under the corrected matching semantics |

## Sources

**Codebase (HIGH confidence — direct source read):**
- `/Users/alvaro/AutoClicker/.planning/PROJECT.md` — milestone scope, known issues, prior fix history (G-09-1a tap-mask fix, dual-registry double-dispatch fix, process-picker `<For>`-diffing fix, `reconcile`-on-`createSignal` dead end)
- `/Users/alvaro/AutoClicker/src/keymap.ts` — `DOM_KEYCODE_TO_CGKEYCODE`/`DOM_KEYCODE_TO_VK` table asymmetry (modifier-key entries present on Windows, absent on macOS); hardcoded literal display glyphs in `CGKEYCODE_TO_NAME`/`VK_TO_NAME`
- `/Users/alvaro/AutoClicker/src/App.tsx` — `startCapture` commit logic, `computeModifiers`, `handlePickerFocus` merge-by-identifier fix and its documented `reconcile` dead end
- `/Users/alvaro/AutoClicker/src/components/{MacroForm,KeyCaptureField,MacroCard}.tsx` — capture widget composition, native `<select>` process-picker markup
- `/Users/alvaro/AutoClicker/src-tauri/src/platform/macos/observer.rs` — `HotkeyBinding::matches` (subset-match), emergency-stop block, CGEventTap 8-type subscription mask, `cg_event_flag_constants` test
- `/Users/alvaro/AutoClicker/src-tauri/src/platform/windows/mod.rs` — `hook_callback` (exact-match), `build_mod_mask` (`GetAsyncKeyState` usage), emergency-stop block, `windows_mod_constants` test
- `/Users/alvaro/AutoClicker/src-tauri/src/state/mod.rs` — `check_trigger_key_conflict` (exact-equality), `resolve_trigger_key_update`, `MacroConfig.trigger_modifiers` `#[serde(default)]`
- `/Users/alvaro/AutoClicker/src-tauri/src/persistence.rs` — `ProfileData` (no version field), `failed_load_does_not_wipe_saved_default_profile` test (the established fail-closed pattern to reuse for migration)

**External (MEDIUM confidence — verified against official/authoritative documentation, cross-corroborated across independent sources):**
- [Getting all you can out of a keyboard layout, Part #1 (Michael Kaplan/MSDN archive)](http://archives.miloush.net/michkap/archive/2006/03/23/558674.html) — VK_OEM layout dependency
- [kbdlayout.info — VK_OEM_1 / VK_OEM_PLUS / VK_OEM_COMMA across layouts](http://kbdlayout.info/features/virtualkeys/VK_OEM_1) — concrete cross-layout VK meaning differences
- [MapVirtualKeyEx + ToUnicodeEx for shifted character resolution](https://en.ittrip.xyz/windows/tounicodeex-shifted-vk) — `MAPVK_VK_TO_CHAR` unshifted-only limitation, `ToUnicodeEx` as the correct shifted-glyph API
- [UCKeyTranslate — Apple Developer Documentation](https://developer.apple.com/documentation/coreservices/1390584-uckeytranslate) — dead-key state parameter, `kUCKeyTranslateNoDeadKeysBit`
- [TISGetInputSourceProperty — Apple Developer Forums](https://developer.apple.com/forums/thread/124268) — `kTISPropertyUnicodeKeyLayoutData` retrieval pattern
- [CGEventFlags — Apple Developer Documentation](https://developer.apple.com/documentation/coregraphics/cgeventflags) — device-independent vs. device-dependent flag bits, basis for the Caps Lock/Fn masking concern in Pitfall 2
- [WH_KEYBOARD_LL hook incorrectly uses GetAsyncKeyState — input-leap discussion #1458](https://github.com/input-leap/input-leap/discussions/1458) — documented ordering (`WH_KEYBOARD_LL` fires before OS updates the state `GetAsyncKeyState` reads) and the same-key-in-same-callback race
- [LowLevelKeyboardProc callback function — Microsoft Learn](https://learn.microsoft.com/en-us/windows/win32/winmsg/lowlevelkeyboardproc) — `KBDLLHOOKSTRUCT` shape, hook ordering semantics
- [RegisterHotKey function (MOD_ALT/MOD_CONTROL/MOD_SHIFT/MOD_WIN) — Microsoft Learn](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-registerhotkey) — already cited in-repo (`windows_mod_constants` test), corroborates the bit values used in this analysis

---
*Pitfalls research for: AutoMux v2.1 "Precision Binding & Targeting"*
*Researched: 2026-08-06*
