# Phase 11: Precision Trigger Binding & Safe Migration - Pattern Map

**Mapped:** 2026-09-20
**Files analyzed:** 14 (1 new Rust module, 1 optional new label module, 12 modified)
**Analogs found:** 13 / 14 (all analog paths verified git-tracked under `src-tauri/src/` and `src/`)

## File Classification

| New/Modified File | Role | Data Flow | Closest Analog | Match Quality |
|-------------------|------|-----------|----------------|---------------|
| `src-tauri/src/hotkey.rs` (NEW) | utility (pure validator/matcher/migration) | transform | `src-tauri/src/platform/mod.rs` `flags_indicate_injected` + `injected_filter_tests` (host-portable pure predicate); `state/mod.rs` `check_trigger_key_conflict` / `action_should_inject` | role-match |
| `src-tauri/src/lib.rs` | config (module registration) | request-response | itself (lines 1-5 `pub mod ...`) | exact |
| `src-tauri/src/persistence.rs` | service (storage + schema) | file-I/O | itself: `ProfileData` (22-46), `load_profile` (119-141), tests (262-392) | exact |
| `src-tauri/src/state/mod.rs` | model + controller (StateActor) | event-driven / CRUD | itself: `MacroConfig` (92-119), `resolve_trigger_key_update` (242-255), `Intent::SetMacroTriggerKey` (610-651), `build_hotkey_bindings_vec` (383-423) | exact |
| `src-tauri/src/ipc/mod.rs` | controller | request-response | `bind_hotkey` (81-95), `add_macro` (10-20) | exact |
| `src-tauri/src/platform/macos/observer.rs` | middleware (event tap) | event-driven | itself: `HotkeyBinding` (41-53), tap callback (233-431) | exact |
| `src-tauri/src/platform/windows/mod.rs` | middleware (LL hook) | event-driven | itself: `WindowsHotkeyBinding` (38-42), `build_mod_mask` (469-491), `hook_callback` (502-554) | exact |
| `src-tauri/src/platform/keylabel.rs` or per-OS (NEW, BIND-09) | utility (FFI) | request-response | `platform/macos/mod.rs:12` `extern "C" AXIsProcessTrustedWithOptions` (FFI style only) | partial / no behavioral analog |
| `src-tauri/Cargo.toml` (core-graphics bump, optional) | config | n/a | itself | exact |
| `src/keymap.ts` | utility | transform | itself: `DOM_KEYCODE_TO_CGKEYCODE`, `DOM_KEYCODE_TO_VK` (lines 12-146), `resolveKeyName` | exact |
| `src/App.tsx` (capture rewrite, MacroConfig mirror, notice, formatChord) | component | event-driven | itself: `startCapture` (~697-733), `computeModifiers` (~155-172), `modifierChips` (~183-205), first-run notice (~236, 377, 1083), `showConflictError` (~251) | exact |
| `src/components/KeyCaptureField.tsx` | component | event-driven | itself (whole file, 135 lines) | exact |
| `src/components/MacroCard.tsx` | component | request-response | itself (props interface 12-60, `<Show>` structure) | exact |
| Tests: inline `#[cfg(test)]` in `hotkey.rs`, `persistence.rs`, `state/mod.rs` | test | n/a | `persistence.rs` `failed_load_does_not_wipe_saved_default_profile` (~340-391); `state/mod.rs` `profile_backwards_compat` (1374-1442), `make_macro` helper (1030+); `platform/mod.rs` `injected_filter_tests` | exact |

## Pattern Assignments

### `src-tauri/src/hotkey.rs` (NEW; utility, transform)

**Analog A (host-portable pure predicate, testable on macOS host):** `src-tauri/src/platform/mod.rs` `flags_indicate_injected` + `injected_filter_tests`.
Why: the file explains that logic must live in an unconditionally compiled module so Windows logic is unit-testable on the macOS host. `hotkey.rs` must follow this. Declare it `pub mod hotkey;` in `lib.rs` with NO cfg gate, and take the modifier mask as a parameter (not only cfg) so both platforms are testable.

```rust
#[allow(dead_code)]
pub(crate) fn flags_indicate_injected(flags: u32) -> bool {
    const LLKHF_INJECTED: u32 = 0x0000_0010;   // hardcoded Win32 constant with citation comment
    flags & LLKHF_INJECTED != 0
}
#[cfg(test)]
mod injected_filter_tests {
    use super::flags_indicate_injected;
    #[test]
    fn sendinput_event_is_injected() { assert!(flags_indicate_injected(0x10)); }
}
```

**Analog B (conflict check to be re-pointed at the shared normalizer):** `src-tauri/src/state/mod.rs:263-278`. This exact-raw-equality (`mac.trigger_modifiers == modifiers`) is what must be replaced by `hotkey::matches`/`normalize` (D-15, Pitfall "two normalizers").

```rust
pub(crate) fn check_trigger_key_conflict(state: &AppState, self_id: Uuid, keycode: u16, modifiers: u64) -> Option<Uuid> {
    for (other_id, mac) in &state.macros {
        if other_id == &self_id { continue; }
        if mac.trigger_key == Some(keycode) && mac.trigger_modifiers == modifiers { return Some(*other_id); }
    }
    None
}
```

**Analog C (pinned modifier constants; source of mask values):** macOS test `observer.rs:614-645` (`cg_event_flag_constants`: Shift 0x20000, Control 0x40000, Alternate 0x80000, Command 0x100000) and Windows `windows/mod.rs:653-669` (`windows_mod_constants`: ALT 0x1, CONTROL 0x2, SHIFT 0x4, WIN 0x8). Copy the "pin the constants with a doc-comment citing the source" style for `MAC_MASK`/`WIN_MASK` tests.

**Pure gate-function style to copy for `should_swallow` / `validate_trigger`:** `state/mod.rs:297-325` `action_should_inject` (small pure fn over `&AppState`, gate comments "Gate 1/2/3", early `return false`). `will_fire` in the binding snapshot should reuse the same gates (engine on, not emergency, macro eligible, target scoping) rather than re-deriving them; consider having `build_hotkey_bindings_vec` call a shared helper.

**Emergency-superset caution (RESEARCH F4):** the platform emergency checks are superset checks (`observer.rs:326-329` `flags.contains(Cmd) && flags.contains(Shift) && keycode == 12`; Windows `windows/mod.rs:515-520` `keycode == 0x51 && ctrl && shift`). `validate_trigger` must reject any chord with Q whose normalized mods CONTAIN {Cmd,Shift} (macOS) / {Ctrl,Shift} (Windows), keycodes macOS Q=12, Windows VK_Q=0x51. Not just the exact combo.

**Migration function analog:** no existing migration; use `#[serde(default)]` accretion precedent (`state/mod.rs:104-118`) plus the `profile_backwards_compat` fixture for tests (see Tests below). Must be total: no `unwrap`, no indexing.

---

### `src-tauri/src/state/mod.rs` (model + StateActor; event-driven CRUD)

**Analog:** itself.

**Schema field accretion pattern** (lines 104-118) for `legacy_trigger_key: Option<u16>` (and any needs-trigger flag):
```rust
#[serde(default)]
pub trigger_key: Option<u16>,
#[serde(default)]
pub trigger_modifiers: u64,
#[serde(default)]
pub trigger_mode: TriggerMode,
```
Every `MacroConfig { ... }` literal in the repo must gain the new field: test helper `make_macro` (state/mod.rs ~1030), `persistence.rs` tests (~239-255 and ~347-360 struct literals), and `ipc/mod.rs` tests if any. Grep `trigger_mode:` to find all constructors. Mirror on the TS side (`App.tsx:18-31`).

**Validate-then-mutate-then-reply pattern** for all four mutation intents (`SetMacroTriggerKey` 610-651, `UpdateMacro` 652-691, `BindHotkey` 692-748, `AddMacro` 544-574). Copy this shape and insert `hotkey::validate_trigger` BEFORE `resolve_trigger_key_update`; on `Err` send `Err(msg)` and mutate nothing:
```rust
match resolve_trigger_key_update(&self.state, id, trigger_key, trigger_modifiers) {
    Err(conflicting_id) => {
        let conflicting_name = self.state.macros.get(&conflicting_id)
            .map(|m| m.name.clone()).unwrap_or_else(|| format!("{:?}", conflicting_id));
        let msg = format!("Key (keycode {}) is already assigned to \"{}\". Unbind it first or pick a different key.", trigger_key.unwrap_or_default(), conflicting_name);
        let _ = reply.send(Err(msg));
    }
    Ok((new_key, new_mods)) => {
        if let Some(mac) = self.state.macros.get_mut(&id) { mac.trigger_key = new_key; mac.trigger_modifiers = new_mods; }
        self.reevaluate_all_macros().await;
        self.recompute_conflicts();
        self.auto_save_default().await;
        let _ = reply.send(Ok(()));
    }
}
```
Flag the D-16 item: the existing message says "Unbind it first or pick a different key." (names the macro; no reassign/override flow exists in the Rust side). The UI only has `ConflictErrorToast`/`showConflictError`; no override control was found in `KeyCaptureField.tsx` or `MacroCard.tsx` props. Planner should still grep `MacroForm.tsx` and report per D-16 (RESEARCH Open Question 6).

**MIGR-02 (rebind clears flag):** clear `legacy_trigger_key` in the `Ok(...)` arms above (shared write path), NOT in the frontend. D-03: do NOT touch `mac.enabled` there.

**AddMacro reply-type change (F9):** currently `AddMacro(MacroConfig, oneshot::Sender<Uuid>)` (line 155) and the handler silently coerces conflicting trigger to None (556-563). To reject bare-key, switch to `Result<Uuid, String>`; touch `ipc::add_macro` (below) and the JS call site.

**Flagged macro must not toggle/enable (Pitfall 4):** patch `Intent::SetMacroEnabled` (587-596) and `Intent::ToggleMacroHotkey` (800-810: `mac.enabled = !mac.enabled` with no gating) to refuse when `legacy_trigger_key.is_some()`. Follow the `if let Some(mac) = self.state.macros.get_mut(&id)` shape already there.

**Binding-table build to extend with `will_fire`** (`build_hotkey_bindings_vec`, 383-423; three cfg variants: macOS, Windows, other). Copy the cfg triplet exactly; add `will_fire: bool` to both `HotkeyBinding` and `WindowsHotkeyBinding` and set it here:
```rust
macros.values().filter_map(|mac| {
    mac.trigger_key.map(|key| HotkeyBinding { keycode: key, modifiers: mac.trigger_modifiers, action: HotkeyAction::ToggleMacro(mac.id) })
}).collect()
```
Note this function currently takes only `&HashMap<Uuid, MacroConfig>`; `will_fire` needs engine/emergency/active_app, so its signature changes to take `&AppState` (update the 3 cfg variants and the CR-01 regression test near `state/mod.rs:1445+`).

**Refresh gaps (RESEARCH Pattern 2):** the refresh call site is `reevaluate_all_macros` (917-934), which pushes bindings unconditionally BEFORE the engine-off early return:
```rust
let bindings = build_hotkey_bindings_vec(&self.state.macros);
#[cfg(target_os = "macos")] { crate::platform::macos::observer::update_hotkey_bindings(bindings); }
#[cfg(target_os = "windows")] { crate::platform::windows::update_hotkey_bindings(bindings); }
```
Gap: `Intent::ToggleEngineHotkey` engine-OFF branch (811-821) sends only `StopAll` and does NOT refresh; and `TriggerEmergencyStop` (772-783) does not refresh. Add a refresh (call `reevaluate_all_macros` or extract a `push_hotkey_bindings()` helper) in both.

---

### `src-tauri/src/persistence.rs` (storage; file-I/O)

**Analog:** itself.

**Schema version on `ProfileData`** (22-46), copy the `#[serde(default = ...)]` idiom already used for `engine_active`:
```rust
#[serde(default = "default_true")]
pub engine_active: bool,
fn default_true() -> bool { true }
```
Add `#[serde(default)] pub schema_version: u32` (absent = 0, legacy). Update `Default for ProfileData` (38-46) and the two `ProfileData { ... }` literals in tests (~255, ~372).

**Migration choke point** `load_profile` (119-141): call `hotkey::migrate_profile(&mut profile)` between the `serde_json::from_str` and the debug log. Keep `load_profile` read-only (no disk write) to preserve MIGR-03:
```rust
let profile: ProfileData = serde_json::from_str(&json)
    .map_err(|e| format!("Failed to parse profile '{}': {}", name, e))?;
// <-- migrate_profile(&mut profile) here (make binding `mut`)
```
Error-style: all `Result<_, String>` with `.map_err(|e| format!("...", e))`. Backup (F8): copy `default.json` to `default.json.pre-v2.1.bak` using `tokio::fs::copy` with the same `map_err(format!)` style, best-effort like `load_or_create_default`'s `let _ = self.save_profile(...)`. Do not use `load_or_create_default` (unused, overwrites on any Err).

**Test scaffolding to copy** (`failed_load_does_not_wipe_saved_default_profile`, ~340-391): temp dir + direct struct construction `ProfileManager { profiles_dir: dir.clone() }`, `#[tokio::test]`, before/after `read_to_string` compare, `remove_dir_all` cleanup:
```rust
let dir = std::env::temp_dir().join(format!("automux_test_{}", Uuid::new_v4()));
std::fs::create_dir_all(&dir).unwrap();
let mgr = ProfileManager { profiles_dir: dir.clone() };
```
For a legacy-file migration test, write a hand-crafted legacy JSON (fixture below) to `dir/default.json` with `std::fs::write`, call `mgr.load_profile("default")`, assert the on-disk bytes are unchanged and the returned profile is migrated.

---

### `src-tauri/src/platform/macos/observer.rs` (tap callback; event-driven)

**Analog:** itself.

**`HotkeyBinding` + subset `matches` to replace** (41-53):
```rust
pub struct HotkeyBinding { pub keycode: u16, pub modifiers: u64, pub action: HotkeyAction }
fn matches(&self, keycode: u16, flags: CGEventFlags) -> bool {
    keycode == self.keycode && (flags.bits() & self.modifiers) == self.modifiers   // subset: D-13 replaces
}
```
Replace body with `hotkey::matches(self.keycode, self.modifiers, keycode, flags.bits(), hotkey::MAC_MASK)`. Add `will_fire: bool`. Update all struct literals (`build_hotkey_bindings_vec`, any tests).

**Tap creation to change** (233-248): `CGEventTapOptions::ListenOnly` becomes `Default` (RESEARCH F3: 0.24's `None` return means "pass original"; cannot drop). Callback currently returns `Option<CGEvent>` (`return None;` at 276, `return Some(event.clone())` at 313, `Some(event.clone())` at 430). With core-graphics 0.25 these become `CallbackResult::Keep`/`Drop`; changing the bump touches three call sites in `platform/macos/` (observer.rs tap, `platform/macos/mod.rs` probe at ~164, input.rs). Spike the bump first. Do NOT copy the `ListenOnly` probe in `platform/macos/mod.rs:164` for the production tap.

**Emergency-first invariant (MUST stay first branch, lines 316-402):**
```rust
if matches!(event_type, CGEventType::KeyDown) {
    let keycode = event.get_integer_value_field(EventField::KEYBOARD_EVENT_KEYCODE);
    let flags = event.get_flags();
    // @safety-officer: This block MUST remain the first branch. ...
    if keycode == 12 && has_cmd && has_shift { ... process::exit(1); }
```
New logic goes after it. Key-up handling (D-10) needs a new `CGEventType::KeyUp` branch (currently KeyUp only appears in the injected registry branch 288-292): look up keycode in the swallowed set, swallow and remove.

**Configurable-hotkey block to extend** (404-426), including the `try_lock` pass-through-on-uncertainty idiom (Pitfall 5: on lock failure NEVER swallow):
```rust
if let Ok(bindings) = get_hotkey_bindings().try_lock() {
    for binding in bindings.iter() {
        if binding.matches(keycode as u16, flags) {
            if let Some(tx) = STATE_TX.get() { /* build Intent */ let _ = tx.try_send(intent); }
            break;
        }
    }
}
```
Add: if `binding.will_fire`, insert keycode in swallowed set (auto-repeat: already in set means swallow without `try_send`, D-11) and return Drop.

**Static-registry idiom for the swallowed set** (57-64, 79-81): `static X: OnceLock<Mutex<HashSet<..>>>` + `get_x()` accessor with `get_or_init`. Clear it on tap re-init using the `TAP_INITIALIZED`/`TAP_STARTING` reset points (272-273, 452-453, 458-459), the `@safety-officer` doc style at 62-77 should be reused for the new static.

**Injected-event guard stays ahead of matching** (279-314): `user_data == LLMHF_INJECTED` returns early; keep it above swallow logic.

---

### `src-tauri/src/platform/windows/mod.rs` (LL hook; event-driven)

**Analog:** itself. Cannot compile on macOS host (no Windows target installed); keep testable logic in `hotkey.rs`.

**Binding struct** (36-42, `#[derive(Debug, Clone, Copy)]`, gated `#[cfg(target_os = "windows")]`): add `will_fire: bool`.

**Modifier tracking** replace `build_mod_mask` (469-491, `GetAsyncKeyState` reads; MS says async state is unreliable inside LL hook). Keep the return type `u64` and MOD_* bit values (ALT 0x1, CONTROL 0x2, SHIFT 0x4, WIN 0x8; L/R Win both map to 0x8). New approach: local mask updated from the hook's own events for VK_LSHIFT/RSHIFT/LCONTROL/RCONTROL/LMENU/RMENU/LWIN/RWIN.

**`hook_callback` structure to extend** (502-554): current shape matches only `WM_KEYDOWN | WM_SYSKEYDOWN` with the `flags_indicate_injected` guard, then emergency check, then bindings loop, then unconditional `CallNextHookEx`. Windows suppression = return `LRESULT(1)` instead of `CallNextHookEx(None, ncode, wparam, lparam)`. Need to also handle `WM_KEYUP | WM_SYSKEYUP` (imports at 421-425 need `WM_KEYUP`, `WM_SYSKEYUP` added):
```rust
if (msg_id == WM_KEYDOWN || msg_id == WM_SYSKEYDOWN) && !super::flags_indicate_injected(kb_struct.flags.0) {
    let keycode = kb_struct.vkCode as u16;
    ...emergency (515-529, keep first)...
    if let Ok(bindings) = get_hotkey_bindings().try_lock() {
        let mod_mask = build_mod_mask();
        for binding in bindings.iter() {
            if binding.keycode == keycode && binding.modifiers == mod_mask {   // becomes hotkey::matches(.., WIN_MASK)
                if let Some(tx) = STATE_TX.get() { let _ = tx.try_send(crate::state::Intent::ToggleMacroHotkey(binding.macro_id)); }
                break;
```
Positional-VK normalization (F5): map `kb_struct.scanCode` (+ `LLKHF_EXTENDED` 0x1 in `flags`) to a US-positional VK for the alphanumeric/OEM block before matching; leave F-keys/arrows/nav on `vkCode`. No existing analog; put the static table in `hotkey.rs` (host-testable) and unit-test round trip vs the TS table.

**Hook install/reset** (574-629, `HOOK_INITIALIZED` compare_exchange): clear swallowed set and modifier mask when installing.

---

### `src-tauri/src/ipc/mod.rs` (controller; request-response)

**Analog:** itself: `bind_hotkey` (81-95) for any new `Result`-returning command; `add_macro` (10-20) if reply type becomes `Result<Uuid,String>`.

```rust
#[command(rename_all = "snake_case")]
pub async fn bind_hotkey(state: State<'_, StateManager>, macro_id: Uuid, keycode: u16, modifiers: u64) -> Result<(), String> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    state.send_intent(Intent::BindHotkey(macro_id, keycode, modifiers, tx)).await.map_err(|e| e.to_string())?;
    rx.await.map_err(|e| e.to_string())?
}
```
`add_macro` change: `rx.await.map_err(|e| e.to_string())` becomes `rx.await.map_err(|e| e.to_string())?` (double-unwrap as in `bind_hotkey`). New label command (BIND-09) follows the same `#[command]` async shape, registered in the `invoke_handler!` list in `lib.rs` (snake_case; identical string in TS `invoke`). It must hop to the main thread on macOS (F6) and reply via oneshot; there is no in-repo analog for main-thread hops (use RESEARCH F6 + Context7 for `AppHandle::run_on_main_thread`). The accessibility-on-Windows todo touches `check_accessibility`/`request_accessibility` here; see the existing `#[cfg(target_os = ...)]` idiom in `platform/mod.rs` `check_input_permissions` (windows/mod.rs:392-406) to gate by platform.

---

### `src-tauri/src/platform/keylabel.rs` (or per-OS) (NEW, BIND-09)

No behavioral analog (CONTEXT: "BIND-09 has no precedent"). Only style analog: raw FFI declaration in `platform/macos/mod.rs:12` (`extern "C" AXIsProcessTrustedWithOptions`). Use RESEARCH F6 for `UCKeyTranslate`/`ToUnicodeEx`; Windows flag value `0x4` and `#[cfg(target_os)]` split per `platform/mod.rs`.

---

### `src/keymap.ts` (utility; transform)

**Analog:** itself.

**Add punctuation rows** to both tables, matching their existing formats: macOS table keyed by `e.code` with CGKeyCode values (lines 12+, entries like `KeyA: 0,`); Windows table `Key...: 0x..` (lines 100-146). Values are in RESEARCH "Static keycode tables". Add name entries: macOS `CGKEYCODE_TO_NAME` already has punctuation (`23: "5", 24: "=", 27: "-", 30: "]", 33: "[", 39: "'", 41: ";", 42: "\\", 43: ",", 44: "/", 47: ".", 50: "\`"`), `VK_TO_NAME` (line ~118-137 block) has none, add OEM entries.

**Delete modifier rows** from `DOM_KEYCODE_TO_VK` (F1 root cause of the Windows "single letters" bug):
```ts
  // Modifiers
  ShiftLeft: 0x10, ShiftRight: 0x10,
  ControlLeft: 0x11, ControlRight: 0x11,
  AltLeft: 0x12, AltRight: 0x12,
  CapsLock: 0x14,
  MetaLeft: 0x5b, MetaRight: 0x5c,
```
Also remove the modifier-name rows from `CGKEYCODE_TO_NAME` (55-62) and `VK_TO_NAME` (0x10/0x11/0x12) only if no legacy display needs them (legacy bare keys such as F6 are unaffected).

**Platform detection (Pitfall 9):** line 3 uses `navigator.platform`, `App.tsx:155,183` use `navigator.userAgent`. Export a single `IS_MACOS` from `keymap.ts` and import it in `App.tsx`:
```ts
const IS_MACOS = navigator.platform.toLowerCase().includes("mac");
```
Add `isModifierCode(code)`, `formatChord(code, mods)` here (pure functions, `camelCase`, next to `resolveKeyName`). Keep `domKeycodeToNative` / `resolveKeyName` signatures.

---

### `src/App.tsx` (component; event-driven)

**Analog:** itself.

**Capture rewrite** (`startCapture` 697-733). Preserve the single-listener invariant via module-level `_keyCaptureListener` (line ~208) and Pitfall-2 stale-listener removal. Existing skeleton to modify (Escape branch cancels unconditionally today; D-08 requires cancel only when `mods === 0`):
```ts
function onKeyDown(e: KeyboardEvent) {
  e.preventDefault(); e.stopPropagation();
  if (e.key === "Escape") { setTriggerKeyRecording(false); setRecordingModifiers(0); document.removeEventListener("keydown", onKeyDown, true); _keyCaptureListener = null; return; }
  const mods = computeModifiers(e);
  setRecordingModifiers(mods);
  const nativeCode = domKeycodeToNative(e.code);
  if (nativeCode === null) return;
  onCommit(nativeCode, mods);
  ...
```
Insert: modifier-code early return (BIND-03), then bare-key rejection with a new `captureError` signal (D-06, capture stays open), add a `keyup` listener for the live echo refresh and window blur cancel (RESEARCH capture example lines 357-375). Signal naming: `createSignal` with positive names, `set...` setters (see `conflictError`, 236-262).

**Rejection/notice UI pattern:** conflict toast (`showConflictError` at ~251 with 8 s timer; `<Show when={conflictError()}>` at ~1097) for backend rejection messages (emergency combo, conflict naming the macro). For the bare-key inline message use a `<Show>` under the widget in `KeyCaptureField` (see below).

**One-time notice (D-02), exact pattern to copy** (state at ~309/377, render 1070-1091):
```ts
setShowGlobalNotice(localStorage.getItem("automux.hotkey_global_notice_dismissed") !== "1");
...
<Show when={showGlobalNotice()}>
  <div id="first-run-global-notice" class="bg-accent/10 border border-accent/20 rounded-lg p-3 flex items-center gap-3">
    ...
    <button onClick={() => { localStorage.setItem("automux.hotkey_global_notice_dismissed", "1"); setShowGlobalNotice(false); }} class="text-[11px] text-text-muted hover:text-text-main transition-colors duration-200 cursor-pointer">Got it</button>
```
Use a new key, e.g. `automux.migration_notice_dismissed`; derive count/names from `state().macros` where `legacy_trigger_key != null` (plain function, not `createMemo`, per CLAUDE.md).

**Type mirror** (`MacroConfig`, lines 18-31): add `legacy_trigger_key: number | null;` (and any flag). Comment style: "Mirrors Rust MacroConfig.x".

**`modifierChips` / `computeModifiers`** (155-205): `modifierChips` orders Shift, Ctrl, Option, Cmd with words; BIND-07 needs native order and glyphs (`⌃⌥⇧⌘` unseparated on macOS; `Ctrl + Shift` plus-joined on Windows). Replace with `formatChord` from keymap.ts; `computeModifiers` bit values stay as-is (they match Rust pinned constants). Engine indicator (folded todo): `engineActive()` at ~862/1030-1037 (`data-active={engineActive()}`), keep as separable task.

---

### `src/components/KeyCaptureField.tsx` (component; event-driven)

**Analog:** itself. Signals-down / accessor-props pattern; props read inline, never destructured. Add optional accessor props following the existing interface style (`recordingModifierChips: () => string[]`):
- `captureError?: () => string | null` rendered under the widget with `<Show when={props.captureError?.()}>` (D-06)
- live echo already exists via `recordingModifierChips` (chip `<For>` at lines 56-66 and compact variant); to render `⌃⇧ + …` change the chips producer, not the component
Both layout branches (`fallback` full and `compact`) duplicate the chip markup, so any change must be applied to both.

### `src/components/MacroCard.tsx` (component)

**Analog:** itself. Props interface (12-60) is accessor-based; card root `<div class="glass-card p-4">` inside `<Show when={!props.isConfirmingDelete()}>`. Add the dimmed/badge state via conditional class template literal (project rule: `` `... ${cond ? "a" : "b"}` ``) and a `<Show when={props.macro.legacy_trigger_key !== null}>` badge (D-01), reusing `resolveKeyName` (already imported from `../keymap`, line 4) for "Was: F6, needs a modifier". The inline `KeyCaptureField` already exists for the trigger slot (edit props `editTriggerKey*`).

---

## Shared Patterns

### Reject-with-message via oneshot Result
**Source:** `src-tauri/src/state/mod.rs:610-651` and `ipc/mod.rs:81-95`.
**Apply to:** all four trigger mutation paths (`AddMacro`, `BindHotkey`, `SetMacroTriggerKey`, `UpdateMacro`); validation runs before mutation; `Err(String)` surfaced to frontend try/catch → `showConflictError` / inline message.

### Emergency stop first, never suppressible
**Source:** `platform/macos/observer.rs:316-402` and `platform/windows/mod.rs:515-529` (`@safety-officer` comments).
**Apply to:** every change to either callback: keep the block first; keep `LLKHF_INJECTED` / `LLMHF_INJECTED` guards above matching and swallow logic.

### Static OnceLock<Mutex<..>> registry with accessor
**Source:** `observer.rs:57-64,79-81,158-160` and `windows/mod.rs:427-443`.
**Apply to:** the swallowed-keycode set (both platforms). `try_lock` in callbacks; pass through on failure.

### cfg-gated platform dispatch triplet
**Source:** `state/mod.rs:383-423`, `state/mod.rs:926-934`.
**Apply to:** any new StateActor to platform push (`will_fire` snapshot refresh): `#[cfg(target_os = "macos")]`, `#[cfg(target_os = "windows")]`, and a no-op fallback.

### Host-portable logic for Windows behavior
**Source:** `platform/mod.rs` `flags_indicate_injected` + `injected_filter_tests` docs.
**Apply to:** `hotkey.rs` (unconditionally compiled, mask as a parameter).

### Backward-compat serde fixture
**Source:** `state/mod.rs:1374-1442` `profile_backwards_compat` (legacy JSON with `"trigger_key": 96`, no `trigger_modifiers`, no `schema_version`), deserialized via `crate::persistence::ProfileData`.
**Apply to:** MIGR-01/03/04 tests: copy this fixture as the "legacy" input, assert after `hotkey::migrate_profile`: `trigger_key == None`, `legacy_trigger_key == Some(96)`, `enabled == false`, `schema_version == CURRENT`, and idempotence via `serde_json::to_string` comparison (RESEARCH skeleton, 396-405).

### Type mirroring and IPC naming
**Source:** CLAUDE.md conventions; `App.tsx:18-31` mirrors `state/mod.rs:92-119`.
**Apply to:** every new persisted field, new IPC command names are identical snake_case in Rust `#[command]` and TS `invoke("...")`.

### Tests
**Source:** inline `#[cfg(test)] mod tests` with `use super::*;`; helper `make_macro(...)` in `state/mod.rs` tests; run with `cargo test --manifest-path src-tauri/Cargo.toml --lib` (25 pass baseline). No frontend test framework: TS changes verified by `npx tsc --noEmit` (`noUnusedLocals`).

## No Analog Found

| File | Role | Data Flow | Reason |
|------|------|-----------|--------|
| `platform/keylabel.rs` (BIND-09 `UCKeyTranslate` / `ToUnicodeEx`) | utility | request-response | No layout-aware label code and no main-thread-hop code exists; only the FFI declaration style at `platform/macos/mod.rs:12` transfers |
| Swallowed-keycode key-up/auto-repeat tracking | middleware state | event-driven | No existing cross-callback swallow state; the closest idiom is the injected-input `REGISTRY` in `observer.rs` (insert on KeyDown, remove on KeyUp, lines 279-313) |
| Windows scancode to positional-VK table | utility | transform | No existing scancode handling in the repo |
| Schema-version migration (`migrate_profile`) | utility | transform | No prior migration; only `#[serde(default)]` field accretion |

## Notes for Planner

- D-16 flag: no override/reassign control found in `KeyCaptureField.tsx` or `MacroCard.tsx` props; the only conflict surface is `showConflictError`/`ConflictErrorToast` in `App.tsx`. Confirm `MacroForm.tsx` before locking.
- Existing struct literals of `MacroConfig`, `ProfileData`, `HotkeyBinding`, `WindowsHotkeyBinding` are numerous (tests in `persistence.rs`, `state/mod.rs`, `ipc/mod.rs`); adding fields is a compile-breaking sweep. Keep that in the first plan wave.
- `build_hotkey_bindings_vec` signature change (to `&AppState`) affects the CR-01 regression test in `state/mod.rs` (~1445+).
- All analog paths verified tracked via `git ls-files` (`src-tauri/src/**`, `src/**`); none are gitignored mirrors.

## Metadata

**Analog search scope:** `src-tauri/src/` (ipc, state, persistence, platform/{mod,macos,windows}, lib), `src/` (App.tsx, keymap.ts, components/)
**Files scanned:** ~12 (targeted line-range reads)
**Pattern extraction date:** 2026-09-20
