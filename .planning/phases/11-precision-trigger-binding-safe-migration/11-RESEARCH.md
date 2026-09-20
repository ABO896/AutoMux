# Phase 11: Precision Trigger Binding & Safe Migration - Research

**Researched:** 2026-09-20
**Domain:** Global-hotkey binding, input suppression (macOS CGEventTap / Windows WH_KEYBOARD_LL), layout-aware key labels, versioned profile migration (Tauri 2 / Rust / SolidJS)
**Confidence:** MEDIUM-HIGH (in-repo facts and macOS/Win32 API contracts verified; Windows behavior cannot be compiled or run on this macOS host, so all Windows runtime claims need on-device verification)

<user_constraints>
## User Constraints (from CONTEXT.md)

### Locked Decisions

**Bare-key migration UX (MIGR-01/02)**
- **D-01:** A migrated legacy macro (bare-key trigger) is shown as a **dimmed card with an inline "Needs new trigger" badge**, with the existing key-capture widget offered inline. No new UI surface beyond the badge.
- **D-02:** On first load after upgrade, show a **one-time dismissible notice** listing how many / which macros were disabled. Dismissal is remembered in `localStorage`, following the existing `automux.hotkey_global_notice_dismissed` pattern in `src/App.tsx`.
- **D-03:** Rebinding a flagged macro **clears the flag only**; the macro **stays disabled** until the user explicitly enables it. Nothing starts firing unexpectedly on capture commit.
- **D-04:** Migration **retains the original bare keycode** so the badge can read e.g. "Was: F6, needs a modifier". This adds a persisted legacy-key field to the macro schema. **Reversibility:** costly. It becomes part of the versioned profile schema (MIGR-03) that migration must carry forever.

**Capture flow & rejection feedback (BIND-02/03/04)**
- **D-05:** While modifiers are held during capture, the widget **live-echoes them** (e.g. `⌃⇧ + …` on macOS, `Ctrl + Shift + …` on Windows). Capture commits only when a non-modifier key arrives (BIND-03).
- **D-06:** A bare-key attempt is rejected with an **inline message under the widget; capture stays open** so the user can retry immediately. Wording explains why: a modifier is needed so normal typing isn't hijacked.
- **D-07:** **Any modifier counts**, including Shift-only (Shift+9 is BIND-02's own example). BIND-10 suppression prevents the typed character leaking when the trigger fires.
- **D-08:** **Escape cancels capture** and is not bindable on its own; Modifier+Escape remains bindable (current behavior, `src/App.tsx` ~711).

**Suppression policy (BIND-10/11)**
- **D-09:** The triggering keystroke is swallowed **only when the macro actually fires**: binding matched AND engine on AND macro enabled AND target-app scoping passes. Otherwise the key passes through untouched (BIND-11).
- **D-10:** The **paired key-up** of a swallowed key-down is also swallowed, so no orphan key-up reaches the app. Requires tracking which keycodes were swallowed. **Reversibility:** costly: introduces cross-callback state in both the macOS tap and the Windows hook.
- **D-11:** **Auto-repeat** events for a held trigger are swallowed and fire **once** (first key-down toggles; repeats ignored).
- **D-12:** A trigger identical to the emergency-stop combo (Cmd/Ctrl+Shift+Q) is **rejected at bind time** with a clear message. The emergency stop stays the first branch in the tap/hook and is never suppressible or overridable (BIND-11).

**Exact-match semantics & conflicts (BIND-05/06)**
- **D-13:** Matching is **exact on both platforms** over the four relevant modifier bits (Ctrl, Alt/Option, Shift, Cmd/Win), with event flags masked to those bits first. CapsLock, NumLock, Fn, and device-dependent bits are ignored so they cannot break matching. This replaces macOS's current subset match (`(flags.bits() & self.modifiers) == self.modifiers`, `observer.rs:51`) so Ctrl+F never fires on Ctrl+Shift+F.
- **D-14:** **Left and right modifiers are treated as the same.** Distinguishing them is deferred (BIND-F3, a documented platform ceiling).
- **D-15:** Two bindings **conflict iff same keycode + identical normalized modifier mask**. Because matching is exact, Ctrl+F and Ctrl+Shift+F do not conflict. **The conflict check must reuse the exact same normalizer/matcher as runtime** so the two cannot drift (BIND-06).
- **D-16:** On conflict: **reject with a message naming the existing macro; no override / reassign flow**. If a reassign flow already exists in the UI, the planner should flag it rather than silently keep or remove it. **Reversibility:** reversible.

### Claude's Discretion
- Exact wording of the flag badge, first-launch notice, and rejection message (subject to D-01, D-02, D-06).
- Where the normalizer/matcher lives (a shared function callable from both platform modules and the StateActor conflict check) is a planning decision.
- Layout-aware label resolution (BIND-09, `UCKeyTranslate` / `ToUnicodeEx`), schema versioning, and migration-failure handling (MIGR-03/04) were **not discussed**. The researcher and planner should treat them per REQUIREMENTS.md and research flags. BIND-09 has no precedent in this codebase.

### Folded Todos (in scope, per CONTEXT.md)
- **Windows hotkey binding limited to single letters** (major, `src-tauri/src/platform/windows/mod.rs`): overlaps BIND-01/02 directly; fix is part of this phase's Windows work.
- **Unclear whether macro engine is on or off** (minor, `src/App.tsx`): outside ROADMAP scope; planner sizes it as a small, separable UI task.
- **Accessibility permission prompt shows on Windows** (minor, `src/App.tsx`, `src-tauri/src/ipc/mod.rs`): unrelated to binding; keep as its own small, separable task.

### Deferred Ideas (OUT OF SCOPE)
- Left/right modifier distinction (BIND-F3).
- `Fn` + key bindings (BIND-F1).
- Live re-resolution of labels on keyboard layout switch (BIND-F2).
- Reassign-on-conflict flow (rejected in D-16; revisit only if users ask).
</user_constraints>

<phase_requirements>
## Phase Requirements

| ID | Description | Research Support |
|----|-------------|------------------|
| BIND-01 | Bind symbol/punctuation keys on both platforms | Punctuation is absent from both frontend tables today (see Finding F1). Exact macOS keycodes and Windows OEM VKs listed in Code Examples. |
| BIND-02 | Full modifier+key combination captured | Windows capture commits on a modifier keydown because modifier codes are in `DOM_KEYCODE_TO_VK` (F1). Fix = classify by `e.code`, delete modifier rows. |
| BIND-03 | Modifier alone never commits | Same root cause as BIND-02; also enforce Rust-side (reject modifier keycodes in the shared validator). |
| BIND-04 | Modifier mandatory, rejected everywhere | Validate in one shared Rust function called from BindHotkey, SetMacroTriggerKey, UpdateMacro, AddMacro and migration; frontend message is UX only. |
| BIND-05 | Exact modifier match, identical on both platforms | Shared normalizer + exact-equality matcher; replaces macOS subset match (F2). |
| BIND-06 | Conflict check agrees with runtime | Conflict check and both platform callbacks call the same `Chord` normalizer/`matches` (Architecture Pattern 1). |
| BIND-07 | Native display convention | Pure TS formatter; macOS `⌃⌥⇧⌘` unseparated, Windows plus-joined words. Existing `modifierChips` uses a different order and words and must be replaced. |
| BIND-08 | Persist physical keycode + bitmask | Already the storage shape; Windows needs hook-side normalization to a positional VK so it is truly physical (F5). |
| BIND-09 | Layout-aware labels | New Rust command; macOS `UCKeyTranslate` MUST run on the main thread (F6); Windows `ToUnicodeEx` with flag bit 2. |
| BIND-10 | Suppress triggering keystroke | macOS tap is `ListenOnly` and core-graphics 0.24 ignores `None`; cannot suppress today (F3). Windows returns nonzero. |
| BIND-11 | Never suppress emergency stop / non-firing key | Suppression decision made inside the callback from a StateActor-maintained snapshot; emergency branch stays first (F4). |
| MIGR-01 | Preserve, disable, flag bare-key macros | Migration pure function; store legacy key in a separate field, clear `trigger_key`, so no binding is ever registered for a flagged macro (F7). |
| MIGR-02 | Rebind clears flag | Rebind via existing capture widget; clear legacy field in the shared write path, not the frontend. |
| MIGR-03 | Schema version; total, panic-free; failed load leaves disk untouched | `schema_version: u32` on `ProfileData`; note startup failure hazard in F8. |
| MIGR-04 | Idempotent | Property test `migrate(migrate(p)) == migrate(p)`. |
</phase_requirements>

## Summary

The phase is mostly wiring and policy, but four in-repo facts reshape the plan and contradict the milestone-level research. **(1) The macOS event tap is `ListenOnly`, and core-graphics 0.24.0 silently converts a `None` return into "pass the original event through"**, so the milestone research claim "return nil to swallow" is false for this codebase as it stands. Suppression needs either a bump to core-graphics 0.25 (which has `CallbackResult::Drop`) with `CGEventTapOptions::Default`, or the `CGEventType::Null` workaround on 0.24. **(2) The Windows "only single letters" bug is a frontend capture bug**: the Windows lookup table contains modifier keys (`ShiftLeft: 0x10` etc.), so pressing Ctrl commits VK_CONTROL as the trigger before the real key arrives; and neither platform table has any punctuation entry. **(3) The Windows hook matches `kb_struct.vkCode`, but OEM/punctuation VKs vary by keyboard layout** (Microsoft's table says so per key), so a binding captured from the US-positional `e.code` table will not fire (or fires on the wrong physical key) on non-US layouts unless the hook normalizes scancode to a positional VK. **(4) The hotkey handler toggles `enabled`**, which makes D-09's "macro enabled" gate ambiguous and, without care, lets a flagged legacy macro be switched on by its hotkey.

The architecture that satisfies all fifteen requirements: one new platform-neutral module (`src-tauri/src/hotkey.rs`) holding the `Chord` type, the native-to-canonical modifier normalizer, `validate_trigger`, `matches`, the swallow-decision, and `migrate_profile`. Every mutation path in the StateActor calls the validator; both platform callbacks and the conflict check call the same normalizer/matcher. The StateActor pushes an already-decided "will fire" flag into the platform binding tables on every relevant state change, because the callbacks cannot round-trip to the actor (Windows silently removes a low-level hook that exceeds `LowLevelHooksTimeout`).

Because the dev host is macOS with no Windows target installed and no Windows job in CI that runs tests, put every piece of logic that can be platform-neutral in `hotkey.rs` so `cargo test --lib` covers it here, and treat Windows runtime behavior as requiring explicit device verification.

**Primary recommendation:** Build `hotkey.rs` first (normalizer, validator, matcher, migration, tests), route all StateActor mutation paths and both callbacks through it, then layer suppression (macOS: bump core-graphics to 0.25 and switch the tap to `Default`) and finally the UI/labels.

## Architectural Responsibility Map

| Capability | Primary Tier | Secondary Tier | Rationale |
|------------|-------------|----------------|-----------|
| Key capture, live modifier echo, inline rejection text | Browser / Client (SolidJS) | — | DOM `KeyboardEvent` is the only place `e.code` and live modifier state exist (Fn is unreachable, BIND-F1). |
| Trigger validity (modifier required, not modifier key, not emergency combo) | API / Backend (StateActor) | Browser (UX pre-check only) | "Rejected everywhere incl. direct backend call" (SC-2); frontend cannot be trusted. |
| Modifier normalization + exact match + conflict check | API / Backend (`hotkey.rs`, shared) | Platform callbacks call it | D-15/BIND-06: one implementation so runtime and conflict check cannot drift. |
| Keystroke interception, suppression, key-up tracking | Platform (CGEventTap / WH_KEYBOARD_LL thread) | StateActor supplies snapshot | Must decide synchronously inside the callback; StateActor round-trip is not possible in time. |
| "Will fire" eligibility (engine, enabled/eligible, target scoping) | API / Backend (StateActor) | Pushed into platform table | StateActor owns `AppState`; callbacks read a precomputed flag. |
| Layout-aware label resolution | Platform (Rust command; macOS main thread) | Browser renders result | No WebView API for the OS input source. |
| Profile schema version + migration | Database / Storage (`persistence.rs`) | StateActor loads | Single choke point: every load goes through `ProfileManager::load_profile`. |
| Legacy-flag badge, dimmed card, one-time notice | Browser / Client | — | Pure presentation of persisted fields; dismissal is `localStorage` (D-02). |

## Standard Stack

### Core
| Library | Version | Purpose | Why Standard |
|---------|---------|---------|--------------|
| core-graphics | 0.24.0 currently pinned (Cargo.lock:537-539); 0.25.0 present in local cargo registry | CGEventTap, CGEventFlags | Already in use. 0.25.0 adds `CallbackResult::{Keep,Drop,Replace}` (verified in source `event.rs:511-517,536-542`). |
| windows | 0.61 (Cargo.toml) | WH_KEYBOARD_LL, `GetKeyboardLayout`, `MapVirtualKeyExW`, `ToUnicodeEx` | Already in use; needed features already enabled (`Win32_UI_Input_KeyboardAndMouse`, `Win32_UI_WindowsAndMessaging`) [ASSUMED: that these three functions live in `Win32_UI_Input_KeyboardAndMouse`; confirm at first Windows build]. |
| serde / serde_json | 1 | Schema-versioned profile | `#[serde(default)]` field-accretion precedent already exists (`state/mod.rs`, `profile_backwards_compat`). |
| tauri | 2 | `AppHandle::run_on_main_thread` for macOS TIS calls | Already in use [ASSUMED: exact method name/signature; confirm with Context7 during planning]. |

### Supporting
| Library | Version | Purpose | When to Use |
|---------|---------|---------|-------------|
| Raw FFI to Carbon/HIToolbox (`TISCopyCurrentKeyboardInputSource`, `TISGetInputSourceProperty`, `UCKeyTranslate`) | n/a (system framework) | BIND-09 macOS label | Same style as the existing `extern "C" AXIsProcessTrustedWithOptions` in `platform/macos/mod.rs:12`. No crate needed. [ASSUMED: link with `#[link(name = "Carbon", kind = "framework")]`.] |

### Alternatives Considered
| Instead of | Could Use | Tradeoff |
|------------|-----------|----------|
| core-graphics 0.25 `CallbackResult::Drop` | Stay on 0.24 and call `event.set_type(CGEventType::Null)` then return the event | No dependency bump, but relies on a community workaround [ASSUMED]; `set_type(&self, …)` exists in 0.24 (`event.rs:639`). Use only if the 0.25 bump breaks the build. |
| Static scancode-to-positional-VK table in the hook | `LoadKeyboardLayoutW("00000409")` to obtain a US HKL | HKL loading can alter the user's loaded layouts; static table is deterministic. |
| Adopting `global-hotkey` / `tauri-plugin-global-shortcut` | n/a | Rejected in REQUIREMENTS.md Out of Scope (drops `LLKHF_INJECTED` filtering). |

**Installation:** No new crates are required. Optional: change `core-graphics = "0.24.0"` to `"0.25.0"` in `src-tauri/Cargo.toml` (spike first; `core-foundation` stays `0.10` in both).

**Version verification:** core-graphics 0.25.0 dependencies read from `~/.cargo/registry/src/*/core-graphics-0.25.0/Cargo.toml`: `core-foundation 0.10`, `core-graphics-types 0.2`, `foreign-types 0.5.0`, `bitflags 2` [VERIFIED: local registry source read this session]. `CGEventTap::new` in 0.25 requires the callback to be `Send + 'static` (`event.rs:570`); the current closure captures nothing non-Send (uses statics), so this should hold.

## Package Legitimacy Audit

No new external packages are introduced by this phase. The only dependency change considered is a version bump of an existing, already-vendored crate (core-graphics 0.24.0 to 0.25.0, same publisher lineage, already present in the local cargo registry). Package legitimacy gate not applicable.

| Package | Registry | Age | Downloads | Source Repo | Verdict | Disposition |
|---------|----------|-----|-----------|-------------|---------|-------------|
| core-graphics 0.25.0 (bump of existing dep) | crates.io | existing dep | n/a | github.com/servo/core-foundation-rs | not run (existing dependency) | Approved; planner should still `cargo build` it as a spike task |

**Packages removed due to [SLOP] verdict:** none
**Packages flagged as suspicious [SUS]:** none

## Architecture Patterns

### System Architecture Diagram

```
                       (capture)                          (runtime)
 DOM keydown/keyup                                 OS keyboard event
   |  e.code, modifier state                          |
   v                                                  v
 [classify e.code]--modifier--> live echo only    macOS: CGEventTap thread (Default tap)
   |non-modifier                                  Windows: WH_KEYBOARD_LL thread
   v                                                  |
 [frontend pre-check: mods!=0]--reject--> inline     1. injected? -> pass (existing guards)
   |ok                                                2. EMERGENCY STOP branch (first, never suppressed)
   v                                                  3. key-up of a swallowed key? -> swallow, forget
 invoke(bind_hotkey / set_macro_trigger_key /         4. masked_mods = raw & 4-bit mask
        update_macro / add_macro)                     5. find binding: keycode == && mods == (shared matcher)
   |                                                  6. binding.will_fire? (snapshot flag)
   v                                                      yes: record swallowed keycode, try_send Toggle intent, SWALLOW
 [IPC] -> Intent -> StateActor                            no : PASS THROUGH (BIND-11)
   |
   |  hotkey::validate_trigger()  (modifier required, not modifier key, not emergency, exact-conflict)
   |  reject -> Err(msg) via oneshot, no mutation
   v
 mutate AppState -> rebuild binding table with will_fire flags -> push to platform static
   |                (on: bind, unbind, enable/disable, engine toggle, active-app change, load, emergency)
   v
 auto_save_default -> ProfileManager.save (schema_version = CURRENT)

 Load path:  disk JSON -> serde (schema_version default 0) -> hotkey::migrate_profile (pure, total, idempotent)
             -> StateActor installs macros -> bindings rebuilt (flagged macros have trigger_key=None, so none registered)
```

### Recommended Project Structure
```
src-tauri/src/
├── hotkey.rs            # NEW, platform-neutral: Chord, mask consts (both platforms), normalize, validate_trigger,
│                        #   matches, is_emergency_combo, should_swallow, migrate_profile + all unit tests
├── persistence.rs       # ProfileData.schema_version; load_profile calls hotkey::migrate_profile
├── state/mod.rs         # all trigger mutation paths call hotkey::validate_trigger; build_hotkey_bindings_vec sets will_fire
├── platform/macos/observer.rs   # Default tap, exact match via hotkey::, swallowed-key set, Drop/Null
├── platform/windows/mod.rs      # hook: own modifier tracking, positional VK, return LRESULT(1) when swallowing
├── platform/keylabel.rs (or per-OS) # BIND-09 resolve_key_label
src/
├── keymap.ts            # add punctuation rows, delete modifier rows from VK map, isModifierCode(), formatChord()
└── App.tsx / components # capture rewrite, badge, notice
```

### Pattern 1: One shared `Chord` normalizer used by capture-validation, conflict check, and both hooks
**What:** `hotkey.rs` defines the four canonical bits and per-platform native masks, and one `matches(binding, keycode, raw_mods)`. `check_trigger_key_conflict` (`state/mod.rs:263`) compares `(keycode, normalize(mods))` and the callbacks call the same matcher.
**When to use:** every place that stores, compares, or dispatches a binding.
**Example:**
```rust
// Source: derived from constants read this session
//   macOS: platform/macos/observer.rs:636-644 (test pins Shift 0x20000, Control 0x40000, Alternate 0x80000, Command 0x100000)
//   Windows: platform/windows/mod.rs:455-466 (MOD_ALT 0x0001, MOD_CONTROL 0x0002, MOD_SHIFT 0x0004, MOD_WIN 0x0008)
pub const MAC_MASK: u64 = 0x20000 | 0x40000 | 0x80000 | 0x100000;
pub const WIN_MASK: u64 = 0x0001 | 0x0002 | 0x0004 | 0x0008;

#[cfg(target_os = "macos")] pub const NATIVE_MASK: u64 = MAC_MASK;
#[cfg(not(target_os = "macos"))] pub const NATIVE_MASK: u64 = WIN_MASK;

pub fn normalize(raw: u64, mask: u64) -> u64 { raw & mask }          // D-13: exact over 4 bits
pub fn matches(b_key: u16, b_mods: u64, key: u16, raw: u64, mask: u64) -> bool {
    b_key == key && normalize(b_mods, mask) == normalize(raw, mask)  // equality, NOT subset
}
```
Take `mask` as a parameter (not only `cfg`) so both platforms' logic is unit-testable on the macOS host.

### Pattern 2: Precomputed "will fire" snapshot for suppression
**What:** Extend `HotkeyBinding` (macOS) and `WindowsHotkeyBinding` with `will_fire: bool`. `build_hotkey_bindings_vec` computes it from `AppState`: engine on, not emergency-stopped, macro eligible (not flagged), target scoping passes. The callback only reads it.
**Why:** Windows removes a hook whose procedure exceeds `LowLevelHooksTimeout` (max 1000 ms), and a blocked macOS tap is disabled by the OS; neither tolerates an actor round trip. [CITED: learn.microsoft.com/en-us/windows/win32/winmsg/lowlevelkeyboardproc]
**Gap to close:** `reevaluate_all_macros` refreshes the table (`state/mod.rs:926`) but `Intent::ToggleEngineHotkey` when turning the engine OFF only sends `StopAll` and does not call it (`state/mod.rs:811-820`). Add a refresh there, or the snapshot will say "will fire" while the engine is off and the key is swallowed for nothing (violates BIND-11). Also refresh on `TriggerEmergencyStop` and `ActiveAppChanged` (the latter already goes through `reevaluate_all_macros`).

### Pattern 3: Swallowed-key set for key-up and auto-repeat
**What:** A `static Mutex<HashSet<u16>>` (touched only by the tap/hook thread, so contention-free) holding keycodes whose key-down was swallowed. Key-down of a keycode already in the set = auto-repeat: swallow, do not fire (D-11). Key-up of a keycode in the set: swallow and remove (D-10). This works even if the user releases the modifier before the trigger key, because the key-up lookup is by keycode only.
**Reset:** clear the set whenever the tap is re-initialized (`TAP_INITIALIZED` reset paths, `observer.rs:265-277,439-469`) and when the Windows hook is (re)installed, otherwise a missed key-up leaves a key permanently swallowed.
**macOS extra:** `EventField::KEYBOARD_EVENT_AUTOREPEAT` (= 8) exists in both core-graphics versions; the set approach is sufficient and identical on both platforms.

### Pattern 4: Pure, total, idempotent migration at the load choke point
**What:** `hotkey::migrate_profile(&mut ProfileData)` called inside `ProfileManager::load_profile` (`persistence.rs:120-141`). Every load path (startup `Intent::LoadProfile("default")` in `lib.rs`, IPC `load_profile`, profile switching) passes through it, so migration cannot be bypassed. For each macro: if `trigger_key.is_some()` and `normalize(trigger_modifiers) == 0` then set `legacy_trigger_key = trigger_key`, `trigger_key = None`, `trigger_modifiers = 0`, `enabled = false`. Then `schema_version = CURRENT`. Second run: `trigger_key` is `None`, so nothing matches (idempotent, MIGR-04). No `unwrap`, no indexing, no panics (MIGR-03).
**Note:** The existing `Intent::LoadProfile` success branch calls `auto_save_default()` after loading (`state/mod.rs:889-893`), so the migrated form is written to `default.json` on the first successful load. That is acceptable because the legacy key is retained (D-04), but see F8 on taking a one-time backup.

### Anti-Patterns to Avoid
- **Frontend-only validation of the modifier rule.** SC-2 explicitly requires backend rejection. Frontend text is UX only.
- **Storing the legacy key in `trigger_key` with `enabled=false`.** `ToggleMacroHotkey` flips `enabled` (`state/mod.rs:800-803`) and `build_hotkey_bindings_vec` registers any macro with a `trigger_key` regardless of `enabled` (`state/mod.rs:384-398`), so a hotkey press could switch a flagged macro on. Keep it in a separate field with `trigger_key = None`.
- **Two normalizers.** Do not leave the old `trigger_modifiers == modifiers` raw comparison in `check_trigger_key_conflict` while adding a masked matcher elsewhere.
- **Calling `TISGetInputSourceProperty` / `UCKeyTranslate` from a tokio worker or the tap thread** (F6).
- **Using `GetAsyncKeyState` for the modifier mask inside the hook** (F5).

## Don't Hand-Roll

| Problem | Don't Build | Use Instead | Why |
|---------|-------------|-------------|-----|
| Layout-aware key label | A per-locale glyph table | `UCKeyTranslate` (macOS) / `ToUnicodeEx` (Windows) | Locale tables rot; REQUIREMENTS BIND-09 mandates the APIs. |
| Dropping an event on macOS | Fake "consumed" flag | `CallbackResult::Drop` (core-graphics 0.25) or `CGEventType::Null` on 0.24 | Only a real drop stops delivery. |
| Blocking a key on Windows | Re-sending a compensating key | Return nonzero from the LL hook (`LRESULT(1)`) | Documented mechanism. [CITED: learn.microsoft.com/en-us/windows/win32/winmsg/lowlevelkeyboardproc] |
| Schema evolution | Ad-hoc "if field missing" checks scattered in callers | `schema_version: u32` + one `migrate_profile` | MIGR-03/04. |
| Modifier display order/glyphs | Reusing `modifierChips` | New `formatChord(code, mods)` | Existing helper orders Shift, Ctrl, Option, Cmd (`App.tsx:179-205`), which is not the native `⌃⌥⇧⌘` order. |

**Key insight:** every "hard" piece here already has an OS primitive; the risk is in drift between three copies of the same rule (frontend, conflict check, callbacks), so the plan should be organized around one shared module rather than around UI screens.

## Runtime State Inventory

> This is a data-schema migration phase (not a rename), so the five categories are answered for the persisted-schema change.

| Category | Items Found | Action Required |
|----------|-------------|------------------|
| Stored data | `<app_data_dir>/profiles/*.json` (`default.json` plus named profiles) contain `trigger_key` with `trigger_modifiers` absent/0 for every pre-v2.1 bare-key macro (`persistence.rs:5-8,95-98`). | Data migration (in-memory at load, persisted on next save) via `migrate_profile`. Recommend a one-time `default.json` backup before the first migrating save (F8). |
| Live service config | None. No external service stores trigger data. | None, verified by architecture read (persistence is the only store). |
| OS-registered state | None for triggers. Hooks are installed at process start and hold no persisted state. | None. |
| Secrets/env vars | None reference trigger keys. | None. |
| Build artifacts | None. `tcc_granted.flag` is unrelated to triggers. | None. |

Additional persisted-vs-code distinction: **data migration** (existing records: flag + disable + move key) and **code edit** (new writes must go through `validate_trigger`) are separate tasks and both must appear in the plan.

## Findings (numbered; referenced above)

### F1. Frontend capture bug and missing punctuation [VERIFIED: src/keymap.ts, src/App.tsx read this session]
- `DOM_KEYCODE_TO_VK` contains modifier rows: `src/keymap.ts:139` `ShiftLeft: 0x10, ShiftRight: 0x10,`, `:142` `CapsLock: 0x14,`, `:143` `MetaLeft: 0x5b, MetaRight: 0x5c,` (Control/Alt rows sit between). `startCapture` (`App.tsx:697-733`) does `const nativeCode = domKeycodeToNative(e.code); if (nativeCode === null) return; onCommit(nativeCode, mods);`. On Windows, pressing Ctrl first therefore commits VK 0x11 with mods=Ctrl immediately. On macOS the map has no modifier rows so modifiers are ignored (which is why macOS "works").
- Neither table has any punctuation `e.code` (`Minus`, `Equal`, `BracketLeft`, `BracketRight`, `Semicolon`, `Quote`, `Backslash`, `Comma`, `Period`, `Slash`, `Backquote`, `IntlBackslash`). `CGKEYCODE_TO_NAME` already has the macOS names (`src/keymap.ts:86`: `23: "5", 24: "=", 25: "9", 26: "7", 27: "-", 28: "8", 29: "0",` continuing `30: "]"`, `33: "["`, `39: "'"`, `41: ";"`, `42: "\\"`, `43: ","`, `44: "/"`, `47: "."`, `50: "\`"`). `VK_TO_NAME` has none.
- Modifier state is read only on keydown, so the live echo goes stale when a modifier is released (there is no keyup listener).
- Platform detection is inconsistent: `keymap.ts:3` uses `navigator.platform`, `App.tsx:155,183` use `navigator.userAgent`. Use one source.

### F2. Divergent matching [VERIFIED: observer.rs:48-53, windows/mod.rs:538-549]
macOS: `keycode == self.keycode && (flags.bits() & self.modifiers) == self.modifiers` (subset; unmasked event flags). Windows: `binding.keycode == keycode && binding.modifiers == mod_mask` (exact; masked by construction). D-13 makes both exact over the four bits.

### F3. macOS cannot suppress today [VERIFIED: observer.rs:234-237; core-graphics-0.24.0/src/event.rs:433-442; core-graphics-0.25.0/src/event.rs:511-542]
- The tap is created with `CGEventTapOptions::ListenOnly` (`observer.rs:237`). A listen-only tap cannot modify or drop events. [CITED: Apple Developer Forums/CGEventTapCreate discussion via web search; consistent with the CGEventTapOptions definition]
- In 0.24.0 the trampoline does `let event = match new_event { Some(new_event) => new_event, None => event };` i.e. `None` means "pass the original event", not "drop". The existing `return None` on tap-disable (`observer.rs:276`) is therefore harmless but is not a suppression mechanism.
- 0.25.0: `CallbackResult::Drop => ptr::null_mut()`.
- Consequence for permissions: an active (`Default`) tap requires Accessibility trust to create; the app already gates on `check_accessibility_permissions` before `initialize_tap` (`observer.rs:580`). Input Monitoring probe (`check_input_monitoring`, `platform/macos/mod.rs:101`) remains a separate ListenOnly probe. Plan a device test that the tap still creates after the switch, and that an active tap that is disabled by timeout does not leave input blocked (the existing disable branch already stops the run loop).
- Test surface: `probe_event_tap_invalidate_prevents_leak` in `platform/macos/mod.rs:164` constructs a `ListenOnly` tap; it needs no change but should not be copied for the production tap.

### F4. Emergency stop interaction [VERIFIED: observer.rs:316-402, windows/mod.rs:515-529]
- macOS emergency check: `keycode == 12 && has_cmd && has_shift` uses `flags.contains` (subset). Windows: `keycode == 0x51 && ctrl_down && shift_down`. Both fire on **supersets**, e.g. Cmd+Shift+Option+Q.
- Therefore `validate_trigger` must reject any chord with the Q key whose normalized modifiers **contain** {Cmd, Shift} (macOS) or {Ctrl, Shift} (Windows), not just the exact combo (D-12 as literally worded would let Cmd+Shift+Option+Q through, and pressing it would run `process::exit(1)`). The emergency branch stays first and unconditional.
- Keycodes: macOS Q = 12 (`observer.rs:329`), Windows VK_Q = 0x51 (`windows/mod.rs:519-520`).

### F5. Windows hook: modifiers and layout [VERIFIED: windows/mod.rs:470-491; CITED: MS Learn]
- `build_mod_mask` reads `GetAsyncKeyState`. Microsoft states the LL callback runs "before the asynchronous state of the key is updated. Consequently, the asynchronous state of the key cannot be determined by calling GetAsyncKeyState from within the callback function." This is safe for modifiers held earlier but unreliable in edge cases (modifier pressed in the same instant, missed events). Recommended: track modifier down/up from the hook's own events (VK_LSHIFT/RSHIFT/LCONTROL/RCONTROL/LMENU/RMENU/LWIN/RWIN, with `WM_KEYUP/WM_SYSKEYUP`) into a local bitmask, and reset it on hook install.
- OEM VKs vary by layout: MS table marks `VK_OEM_1` (0xBA), `VK_OEM_2` (0xBF), `VK_OEM_3` (0xC0), `VK_OEM_4` (0xDB), `VK_OEM_5` (0xDC), `VK_OEM_6` (0xDD), `VK_OEM_7` (0xDE), `VK_OEM_102` (0xE2) as "It can vary by keyboard", while `VK_OEM_PLUS` 0xBB, `VK_OEM_COMMA` 0xBC, `VK_OEM_MINUS` 0xBD, `VK_OEM_PERIOD` 0xBE are "For any country/region". [CITED: learn.microsoft.com/en-us/windows/win32/inputdev/virtual-key-codes]
- The frontend maps physical `e.code` to the US-positional VK, so persisted Windows values are already "US-positional VK". The hook receives the layout's VK, so on non-US layouts (and even letters on AZERTY/QWERTZ) it will not equal the stored value. **Recommendation:** in the hook, map `KBDLLHOOKSTRUCT.scanCode` (+ extended flag) through a static Set-1 scancode-to-US-VK table for the alphanumeric/OEM block and use `vkCode` for everything else (F-keys, arrows, nav are layout-invariant). This needs no schema change. [ASSUMED: scancode values from training knowledge of PS/2 Set 1; build the table from a source and unit-test it round-trips with the frontend table.] Verify on a real non-US layout (see Open Question 3).
- `LLKHF_INJECTED` guard stays as is (`platform/mod.rs:52-56`) and must cover key-up handling too.
- Alt/Win tap side effects: swallowing the trigger while Alt or Win is held can leave the OS seeing a bare Alt/Win press-release (menu-bar activation / Start menu). [ASSUMED: known AutoHotkey behavior; AHK compensates with a dummy Ctrl keystroke. Verify on device; avoid adding the compensation unless observed.]

### F6. BIND-09 label resolution [CITED: web search results + Apple/Microsoft docs]
- macOS: `TISCopyCurrentKeyboardInputSource` and `TISGetInputSourceProperty` are asserted to run on the main queue on recent macOS (multiple crash reports: dispatch_assert_queue_fail in `TSMGetInputSourceProperty` when called from a background thread; enforced on macOS 26.x per a reported issue). The dev machine is macOS 26 (Tahoe). Tauri async commands run on tokio workers, so the Rust command must hop to the main thread (`AppHandle::run_on_main_thread` + oneshot reply). [CITED: github.com/hainguyents13/mechvibes-dx/issues/95; github.com/Dilan-B/OpenFlow/pull/7]
- Use `kUCKeyActionDisplay` with `kUCKeyTranslateNoDeadKeysBit`. Handle a NULL `kTISPropertyUnicodeKeyLayoutData` (some input sources, e.g. Japanese kana/IME sources, have no `uchr` data) by falling back to `TISCopyCurrentASCIICapableKeyboardLayoutInputSource`. [ASSUMED: fallback API name from training knowledge.]
- Keyboard-type argument: pass the current keyboard type (`LMGetKbdType()` / `CGEventSourceGetKeyboardType`). [ASSUMED]
- Windows: `ToUnicodeEx(vk, scancode, keystate[256], buf, len, flags, hkl)`; **bit 2 of wFlags = "keyboard state is not changed" (Windows 10 1607+)**, so use `0x4` to avoid corrupting dead-key state; return value < 0 = dead key (spacing accent written to buffer), 0 = no translation. Only the Caps Lock toggle bit of the state array matters; to get the shifted glyph set the Shift byte (`0x80`). [VERIFIED: learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-tounicodeex]
- Windows layout to use: the HKL of the thread that owns AutoMux's window (`GetKeyboardLayout(GetWindowThreadProcessId(GetForegroundWindow()...))`), not a tokio worker thread's default. [ASSUMED: thread-local input locale behavior.]
- Labels are resolved at render time and are not persisted (BIND-08, BIND-F2 excluded). Special keys (F-keys, arrows, Space, Return, Tab, Delete) keep static names; only the printable/punctuation block calls the resolver. Return one string per key; cache per (keycode, layout id) on the frontend to avoid an IPC per render.

### F7. Toggle semantics and D-09 ambiguity [VERIFIED: state/mod.rs:800-810, 384-398, 297-325]
`ToggleMacroHotkey` does `mac.enabled = !mac.enabled` with no engine, target, or enabled gating. So (a) a *disabled* macro's hotkey turns it **on**, and (b) target scoping is not currently checked at toggle time; scoping is applied later in `reevaluate_all_macros` (`state/mod.rs:940-956`) and `action_should_inject` Gate 3. D-09's literal gate "macro enabled AND target scoping passes" conflicts with (a) and (b). See Open Questions 1-2.

### F8. Persistence hazards relevant to MIGR-03 [VERIFIED: persistence.rs:120-141,195-207; state/mod.rs:856-909; lib.rs:29-37]
- `load_profile` is a read-only function (good) and a failed load does not save (T-k9l-01 test at `persistence.rs:333-391`).
- **Hazard:** at startup a *parse failure* of an existing `default.json` (e.g. a corrupt or future-schema file) leaves `state.macros` empty; the next user mutation calls `auto_save_default` and **overwrites the unparseable file** with the new state. That violates "a profile that fails to load leaves the saved profile on disk untouched" in spirit. Mitigation (small): when the startup load fails with a *parse* error (file exists), copy it to `default.json.bak-<timestamp>` (or set a flag that blocks `auto_save_default` until a successful load or explicit user action) and emit `auto-save-error`.
- `load_or_create_default` (`persistence.rs:197`) is unused (grep found no callers) and would overwrite on any `Err`; do not start using it.
- Recommend a one-time backup `default.json.pre-v2.1.bak` written before the first migrating save (only if `schema_version < CURRENT` was read and no backup exists). Cheap, reversible, and makes D-04 "costly" schema decision less risky.
- Unknown-newer `schema_version` (downgrade): serde will ignore unknown fields but the app would then re-save with an older version number. Decide policy: refuse to overwrite when `schema_version > CURRENT` (treat as load failure). [ASSUMED policy recommendation.]

### F9. AddMacro silently drops conflicting triggers [VERIFIED: state/mod.rs:544-564]
`AddMacro` replies with a bare `Uuid` and coerces a conflicting trigger to `None/0`. For BIND-04 it must reject a bare-key trigger. The reply type is `oneshot::Sender<Uuid>` (`state/mod.rs:155`); options: change to `Result<Uuid, String>` (touches `ipc::add_macro` and the frontend call site) or sanitize to `None` and let the UI pre-validate. Recommend `Result` so the backend rejection is observable and consistent with the other three paths.

## Common Pitfalls

### Pitfall 1: Suppressing when the macro will not fire
**What goes wrong:** key swallowed while engine off / wrong target app / macro flagged: the user's typing disappears.
**Why:** the platform callback decides without eligibility data, or the snapshot is stale (e.g. engine-off path does not refresh, F pattern 2).
**How to avoid:** `will_fire` computed in `build_hotkey_bindings_vec`; refresh on every state change that affects it (bind/unbind, enable, engine toggle incl. OFF, emergency, active-app, load).
**Warning signs:** unit test `should_swallow` truth table fails; on device, typing the chord with engine off still eats it.

### Pitfall 2: Orphaned key-up / stuck swallowed key
**What goes wrong:** key-up delivered without key-down (apps mis-handle) or a key stays swallowed forever after a missed key-up.
**How to avoid:** swallowed-set (Pattern 3), cleared on tap/hook re-init; key-up swallowed by keycode regardless of current modifiers.

### Pitfall 3: Emergency stop reachable by a superset binding
See F4. Reject superset combos at validation time and keep the emergency branch first.

### Pitfall 4: A flagged legacy macro fires
**What goes wrong:** legacy macro with `enabled=false` but `trigger_key` kept gets toggled on by its own key (F7).
**How to avoid:** `trigger_key=None` for flagged macros; `SetMacroEnabled(id,true)` and `ToggleMacroHotkey` refuse while `legacy_trigger_key.is_some()`; unit-test all three.

### Pitfall 5: macOS active tap and the timeout
**What goes wrong:** an active tap whose callback blocks (e.g. `.lock()` contention) is disabled by the OS and can stall input briefly.
**How to avoid:** keep the callback allocation-light; keep using `try_lock` on the binding table (existing, `observer.rs:407`); on failure to lock, **pass the event through** (never swallow on uncertainty).

### Pitfall 6: Windows non-US layouts silently never fire
See F5. Also Windows on AZERTY/QWERTZ for letters. Verify on a real layout.

### Pitfall 7: TIS API off the main thread crashes the app (macOS 26)
See F6. Never call from the tap thread, tokio workers, or the Tauri async command body directly.

### Pitfall 8: `trigger_modifiers` carries junk bits
The frontend sends raw bits; an old profile or direct IPC call can carry CapsLock (0x10000) or device bits. Normalize on **write** (StateActor) and on **read** (migration) so stored values are always within the 4-bit mask; otherwise exact-match never fires.

### Pitfall 9: Duplicated platform check
`IS_MACOS` is computed two ways in the frontend (F1). A mismatch would send macOS bit values to Windows-style matching. Centralize in `keymap.ts` and export.

### Pitfall 10: Escape handling in capture vs. Modifier+Escape
D-08: bare Escape cancels; Modifier+Escape binds. Current code cancels on `e.key === "Escape"` regardless of modifiers (`App.tsx:711`), which contradicts D-08's "Modifier+Escape remains bindable". Fix: cancel only if no modifier is held. (Note: the CONTEXT claims this is current behavior; the code says otherwise.)

## Code Examples

### Static keycode tables to add (values quoted from sources read this session)
```ts
// macOS CGKeyCode — verified against the existing CGKEYCODE_TO_NAME in src/keymap.ts:86 and following
// ("24: '=', 27: '-', 30: ']', 33: '[', 39: ''', 41: ';', 42: '\\', 43: ',', 44: '/', 47: '.', 50: '`'")
Minus: 27, Equal: 24, BracketLeft: 33, BracketRight: 30, Semicolon: 41, Quote: 39,
Backslash: 42, Comma: 43, Period: 47, Slash: 44, Backquote: 50,
IntlBackslash: 10,   // [ASSUMED: kVK_ISO_Section = 0x0A; not in the repo table; verify on ISO keyboard or omit]

// Windows VK — CITED: learn.microsoft.com/en-us/windows/win32/inputdev/virtual-key-codes
Semicolon: 0xba, Equal: 0xbb, Comma: 0xbc, Minus: 0xbd, Period: 0xbe, Slash: 0xbf,
Backquote: 0xc0, BracketLeft: 0xdb, Backslash: 0xdc, BracketRight: 0xdd, Quote: 0xde,
IntlBackslash: 0xe2,
// DELETE from DOM_KEYCODE_TO_VK (src/keymap.ts:139-143): ShiftLeft/Right, ControlLeft/Right, AltLeft/Right, CapsLock, MetaLeft/Right
```

### Capture: classify by `e.code`, never commit modifiers
```ts
const MODIFIER_CODES = new Set([
  "ShiftLeft","ShiftRight","ControlLeft","ControlRight","AltLeft","AltRight","MetaLeft","MetaRight","CapsLock","Fn",
]);
function onKeyDown(e: KeyboardEvent) {
  e.preventDefault(); e.stopPropagation();
  if (e.isComposing || e.repeat) return;
  const mods = computeModifiers(e);
  setRecordingModifiers(mods);                       // live echo (D-05)
  if (MODIFIER_CODES.has(e.code)) return;            // BIND-03: wait for a real key
  if (e.code === "Escape" && mods === 0) { cancel(); return; }   // D-08
  const nativeCode = domKeycodeToNative(e.code);
  if (nativeCode === null) return;
  if (mods === 0) { setCaptureError("Add a modifier (Ctrl, Alt, Shift, ...) so normal typing isn't hijacked."); return; } // D-06: stay open
  onCommit(nativeCode, mods);
}
// also: keyup listener (or getModifierState) to refresh the echo; cancel capture on window blur.
```

### Shared decision function (unit-testable on any host)
```rust
pub struct FireCtx { pub is_emergency: bool, pub matched: bool, pub will_fire: bool, pub lock_ok: bool }
pub fn should_swallow(c: &FireCtx) -> bool {
    !c.is_emergency && c.lock_ok && c.matched && c.will_fire     // BIND-11: uncertainty => pass through
}
```

### macOS tap changes (sketch)
```rust
// Source: core-graphics 0.25 event.rs:511-542 (CallbackResult); observer.rs:234-237 currently ListenOnly
CGEventTap::new(
    CGEventTapLocation::HID, CGEventTapPlacement::HeadInsertEventTap,
    CGEventTapOptions::Default,               // was ListenOnly
    events, move |_p, ty, ev| { /* ... */ if swallow { CallbackResult::Drop } else { CallbackResult::Keep } })
```

### Migration + idempotence test skeleton
```rust
#[test] fn migrate_is_idempotent() {
    let mut p = legacy_profile_with_bare_key(97 /*F6*/);
    hotkey::migrate_profile(&mut p);
    let once = serde_json::to_string(&p).unwrap();
    hotkey::migrate_profile(&mut p);
    assert_eq!(once, serde_json::to_string(&p).unwrap());
    let m = p.macros.values().next().unwrap();
    assert_eq!((m.trigger_key, m.legacy_trigger_key, m.enabled), (None, Some(97), false));
}
```
Hand-crafted legacy JSON test should mirror `profile_backwards_compat` (`state/mod.rs:1374-1442`), whose fixture uses `"trigger_key": 96` with no `trigger_modifiers` and no `schema_version`.

## State of the Art

| Old Approach | Current Approach | When Changed | Impact |
|--------------|------------------|--------------|--------|
| Return `None` from core-graphics 0.24 tap to drop | `CallbackResult::Drop` in 0.25 | core-graphics 0.25.0 | Milestone research assumption ("return nil") is invalid on the pinned 0.24.0. |
| `GetAsyncKeyState` in LL hook for modifiers | Track modifier state from hook events | documented caveat | Removes stale-state edge cases. |
| HIToolbox TIS calls from any thread | Main-queue only | enforced on recent macOS (reported through 26.x) | BIND-09 needs a main-thread hop. |

**Deprecated/outdated:**
- Milestone SUMMARY.md/ARCHITECTURE.md guidance to "clear `trigger_key` on migration" is superseded by D-04 (retain via a separate legacy field, flag, disable).

## Assumptions Log

| # | Claim | Section | Risk if Wrong |
|---|-------|---------|---------------|
| A1 | `windows` 0.61 exposes `ToUnicodeEx`, `MapVirtualKeyExW`, `GetKeyboardLayout`, `GetKeyboardState` under `Win32_UI_Input_KeyboardAndMouse` | Standard Stack | Cargo feature list needs one more entry; CI Windows build fails until fixed |
| A2 | `AppHandle::run_on_main_thread` is the right Tauri 2 primitive for the TIS call | Standard Stack, F6 | Different API name; small rework |
| A3 | Carbon framework link attribute covers both `TIS*` and `UCKeyTranslate` | Standard Stack | Link error; add CoreServices/HIToolbox link |
| A4 | Static Set-1 scancode-to-US-VK table is sufficient and matches frontend `e.code` table | F5 | Non-US layout bindings still miss; needs device verification |
| A5 | Bare-Alt/Win release after swallowed trigger triggers menu/Start on Windows | F5 | Extra compensation code needed (or none) |
| A6 | `CGEventType::Null` workaround drops the event on 0.24 | Alternatives | Fallback unusable; must bump to 0.25 |
| A7 | `kVK_ISO_Section` = 0x0A for `IntlBackslash` | Code Examples | Wrong key bound on ISO boards; omit IntlBackslash if unverified |
| A8 | TIS ASCII-capable fallback and keyboard-type argument names | F6 | Minor API rework |
| A9 | Refuse-to-overwrite policy for `schema_version > CURRENT` | F8 | User choice; low risk |
| A10 | Thread input locale of a tokio worker differs from the UI thread's | F6 | Wrong layout label on Windows; low risk |

## Open Questions

1. **What does D-09 mean for a hotkey that toggles a macro from disabled to enabled?**
   - Known: `ToggleMacroHotkey` flips `enabled` (`state/mod.rs:800-803`); a disabled macro's chord is the way to turn it on.
   - Unclear: literal D-09 ("macro enabled") would pass the keystroke through in exactly the case where the macro is being turned on, leaking the character (violates BIND-10).
   - Recommendation: treat "fires" as "the toggle will be applied": eligible = engine on AND not emergency AND not flagged AND target scoping passes; both on-to-off and off-to-on presses are swallowed. Needs user confirmation before it becomes locked.

2. **Should target-app scoping gate the toggle itself?**
   - Known: today the toggle ignores `target_app` (F7).
   - Unclear: D-09 passes the key through when scoping fails, but the macro would still toggle.
   - Recommendation: gate both consistently (no toggle, no swallow when the target app is not frontmost). This is a shipped-behavior change; confirm with the user.

3. **Windows non-US layouts: adopt hook-side scancode normalization (F5) in this phase?**
   - Recommendation: yes, it keeps storage unchanged and makes BIND-08 true on Windows; requires verification on a real non-US layout, which no automated test here can provide.

4. **Bump core-graphics to 0.25 or use the `Null` workaround?**
   - Recommendation: spike the bump first (small API surface: three call sites in `platform/macos/`); fall back to the workaround if the build breaks.

5. **Backup policy for MIGR-03 (F8):** add the `.pre-v2.1.bak` copy and the parse-failure guard? Recommendation: yes, both are a few lines and reversible.

6. **Does a reassign-on-conflict flow already exist in the UI (D-16)?** `ConflictErrorToast`/`showConflictError` exist (`App.tsx:238`, comments), but the researcher did not audit whether any override control exists. Planner should grep `MacroForm.tsx`/`MacroCard.tsx` and flag it per D-16.

## Environment Availability

| Dependency | Required By | Available | Version | Fallback |
|------------|------------|-----------|---------|----------|
| Rust toolchain | build/tests | yes | rustc 1.98.1, cargo 1.98.1 | — |
| `cargo test --lib` baseline | validation | yes | 25 tests pass (run this session) | — |
| macOS host (Tahoe 26) | macOS callbacks, TIS, tap | yes | Darwin 25.6.0 | — |
| Windows compile target (`x86_64-pc-windows-msvc`) | Windows code | no (`rustup target list --installed` printed nothing) | — | Keep Windows logic in cfg-free `hotkey.rs`; compile Windows-only code via the release CI workflow or a Windows machine |
| Windows CI running tests | Windows regression | no (only `.github/workflows/release.yml`, which builds) | — | Add a Windows `cargo test` job (recommended small task) or manual device verification |
| Non-US keyboard layout for verification | BIND-08/09 | unknown | — | Add a second input source in System Settings / Windows language settings (per PITFALLS.md guidance) |
| Node/npm + `tsc` | frontend checks | assumed present (build_command in config) | — | — |

**Missing dependencies with no fallback:** a Windows machine for on-device verification of hook behavior (blocking for claiming "verified on both platforms", per the cross-cutting constraint).
**Missing dependencies with fallback:** Windows compile target (CI or device).

## Validation Architecture

### Test Framework
| Property | Value |
|----------|-------|
| Framework | Rust built-in `#[test]` / `#[tokio::test]`; no frontend test framework (CLAUDE.md, TESTING.md) |
| Config file | none; `workflow.test_command` = `cargo test --manifest-path src-tauri/Cargo.toml --lib` (`.planning/config.json`) |
| Quick run command | `cargo test --manifest-path src-tauri/Cargo.toml --lib hotkey` |
| Full suite command | `cargo test --manifest-path src-tauri/Cargo.toml --lib && npx tsc --noEmit` |

### Phase Requirements to Test Map
| Req ID | Behavior | Test Type | Automated Command | File Exists? |
|--------|----------|-----------|-------------------|-------------|
| BIND-04 | `validate_trigger` rejects mods==0, junk-only mods, modifier keycodes (both key spaces) | unit | `cargo test ... hotkey::tests::rejects` | Wave 0 |
| BIND-05 | exact match: Ctrl+F vs Ctrl+Shift+F, CapsLock/Fn/device bits ignored (both masks) | unit | `cargo test ... hotkey::tests::exact_match` | Wave 0 |
| BIND-06 | conflict check uses the same normalizer; raw-differs-but-normalized-equal conflicts | unit | `cargo test ... state::tests::conflict_uses_normalizer` | Wave 0 |
| BIND-08 | stored shape = keycode + native mask; round-trip JSON | unit | `cargo test ... persistence` | partial |
| BIND-10/11 | `should_swallow` truth table; emergency never swallowed; lock failure passes through | unit | `cargo test ... hotkey::tests::swallow` | Wave 0 |
| D-10/D-11 | swallowed-set: repeat = swallow no-fire; key-up swallowed after modifier released | unit (pure state machine extracted from callback) | `cargo test ... hotkey::tests::keyup_repeat` | Wave 0 |
| D-12/F4 | emergency combo and supersets rejected on both platforms | unit | `cargo test ... hotkey::tests::emergency_supersets` | Wave 0 |
| MIGR-01 | legacy bare key becomes flagged, disabled, `trigger_key=None`, legacy retained; flagged cannot be enabled/toggled | unit | `cargo test ... migrate` | Wave 0 |
| MIGR-03 | failed load leaves file untouched (existing) + parse-failure backup guard | unit (`tokio::test`) | `cargo test ... persistence::tests` | extends existing |
| MIGR-04 | idempotence + property over a table of legacy shapes | unit | `cargo test ... migrate_is_idempotent` | Wave 0 |
| BIND-01/02/03/07 | keymap tables, capture classification, `formatChord` | manual + `tsc` (no TS test framework) | `npx tsc --noEmit` | manual-only: no frontend test runner; justify in plan or add a tiny pure-function test via `node --test` on a `.mjs` copy (optional) |
| BIND-09 | label resolution on non-US layout | manual on device (both OS) | n/a | manual-only |
| BIND-10 (real OS suppression) | keystroke does not reach a focused text field | manual on device (both OS) | n/a | manual-only |

### Sampling Rate
- **Per task commit:** `cargo test --manifest-path src-tauri/Cargo.toml --lib hotkey` (under 30 s)
- **Per wave merge:** full suite command above
- **Phase gate:** full suite green plus the manual device checklist (macOS and Windows) before `/gsd-verify-work`

### Wave 0 Gaps
- [ ] `src-tauri/src/hotkey.rs` with inline `#[cfg(test)]` module: covers BIND-04/05/06/10/11, D-10..D-12, MIGR-01/04
- [ ] Extend `persistence.rs` tests: legacy-JSON load, migration persisted form, parse-failure guard
- [ ] Extend `state/mod.rs` tests: flagged macro cannot be enabled or toggled; validator wired into Bind/SetTrigger/Update/Add
- [ ] Manual verification script (both OS): chord matrix (Shift+9, Option/Alt+backtick, Ctrl+F vs Ctrl+Shift+F), suppression into a text field, engine-off passthrough, wrong-target passthrough, emergency stop, non-US layout label

## Security Domain

### Applicable ASVS Categories

| ASVS Category | Applies | Standard Control |
|---------------|---------|-----------------|
| V2 Authentication | no | n/a (local desktop app) |
| V3 Session Management | no | n/a |
| V4 Access Control | yes (limited) | OS-enforced: macOS Accessibility (now required for the active tap) and Input Monitoring; Windows integrity level for injection into elevated windows |
| V5 Input Validation | yes | Single Rust `validate_trigger` at the StateActor boundary (keycode range, modifier mask, modifier-key rejection); serde with `#[serde(default)]`; profile name sanitization already exists (`sanitize_name`) |
| V6 Cryptography | no | n/a |

### Known Threat Patterns for this stack

| Pattern | STRIDE | Standard Mitigation |
|---------|--------|---------------------|
| Key hijack: a trigger swallows a user's normal typing | Denial of Service | Mandatory modifier (BIND-04), swallow only when will-fire (BIND-11), pass through on any uncertainty |
| Emergency stop shadowed or suppressed | Denial of Service / safety | First-branch invariant, superset rejection at bind time (F4), `@safety-officer:` comment preserved |
| Injected (self-generated) keystrokes retriggering a macro | Spoofing | Keep `LLKHF_INJECTED` / `LLMHF_INJECTED` guards ahead of matching and swallow logic |
| Stuck swallowed key after tap/hook restart | Denial of Service | Clear swallowed-set on re-init; key-up handled by keycode |
| Malformed/hostile profile JSON | Tampering | Total, panic-free migration; no `unwrap`/indexing; failed load never overwrites disk (F8) |
| Direct IPC call bypassing UI checks | Tampering | Validation in the StateActor for all four mutation intents (F9) |
| Low-level hook removed silently by timeout | Denial of Service | Do minimal work in the hook; no actor round trip; `try_lock` and pass through |

## Project Constraints (from CLAUDE.md)

- Stack fixed: Tauri 2 + Rust + SolidJS. No framework changes; dependency additions minimized (none needed here).
- Both macOS (arm64 + x86_64) and Windows (x64) builds must keep working.
- macOS Accessibility is OS-enforced; fixes must work within what Tauri/CGEvent allow (relevant to the `Default` tap change).
- All state mutations go through the `Intent` channel; only `StateActor::inject_input()` injects input. Static `OnceLock<Mutex<...>>` registries remain the platform-thread pattern.
- Emergency stop must remain the first branch of the tap/hook (`@safety-officer:` invariant). Do not break `// @safety-officer:` markers.
- No per-macro spawned tasks; scheduler stays a single task.
- Rust: `snake_case` modules/functions, `PascalCase` types, `#[derive(Debug, Clone, Serialize, Deserialize)]`; platform errors dropped via `if let Ok(...)`; `#[cfg(debug_assertions)]` for debug logging.
- TypeScript: strict, `noUnusedLocals`/`noUnusedParameters`, `createSignal`/`createEffect`, `onCleanup` for subscriptions, `Show`/`For`, Tailwind utility classes via `class=`, handlers named `handle*`; type mirroring between Rust structs and TS interfaces is by hand (mirror `legacy_trigger_key`, `schema_version`).
- IPC command names identical `snake_case` in Rust and `invoke()`.
- GSD workflow enforcement: file edits must start through a GSD command (planning/execution, not this research step).
- Rust unit tests inline in `#[cfg(test)]`; no frontend test framework exists.

## Sources

### Primary (HIGH confidence)
- In-repo files read this session: `src-tauri/src/platform/macos/observer.rs`, `platform/windows/mod.rs` (lines 380-670), `platform/mod.rs`, `platform/macos/mod.rs` (grep), `state/mod.rs` (lines 86-430, 692-1003 and greps), `persistence.rs`, `lib.rs`, `ipc/mod.rs` (greps), `src/keymap.ts`, `src/App.tsx` (lines 145-215, 365-395, 690-740 and greps), `src/components/KeyCaptureField.tsx`, `.planning/config.json`, planning docs.
- Local cargo registry sources: `core-graphics-0.24.0/src/event.rs`, `core-graphics-0.25.0/src/event.rs` and `Cargo.toml`.
- Microsoft Learn: Virtual-Key Codes; LowLevelKeyboardProc; ToUnicodeEx.
- `cargo test --lib` baseline run: 25 passed.

### Secondary (MEDIUM confidence)
- Web search: TIS/HIToolbox main-thread assertion crash reports (mechvibes-dx issue #95, OpenFlow PR #7); CGEventTap ListenOnly cannot modify/drop events and permission implications.
- Project research docs `.planning/research/{SUMMARY,FEATURES,PITFALLS,ARCHITECTURE}.md` (note: their "return nil to swallow" claim is superseded by F3).

### Tertiary (LOW confidence)
- All items in the Assumptions Log (A1-A10): training-knowledge, to be confirmed at plan/execution time.

## Metadata

**Confidence breakdown:**
- Standard stack: MEDIUM-HIGH. In-repo and registry facts verified; Tauri/`windows` crate API names for new calls are assumed.
- Architecture: HIGH for macOS and shared logic (verified against source); MEDIUM for Windows (cannot compile or run here).
- Pitfalls: HIGH for F1-F4, F7-F9 (read from source); MEDIUM for F5/F6 platform behaviors (docs + reports, not exercised).

**Research date:** 2026-09-20
**Valid until:** 2026-10-20 (macOS main-thread enforcement and Tauri APIs are the fast-moving parts)
