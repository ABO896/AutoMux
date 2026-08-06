# Architecture Research — AutoMux v2.1 "Precision Binding & Targeting"

**Domain:** Desktop macro automation tool (Tauri 2 + Rust + SolidJS), existing shipped codebase
**Researched:** 2026-08-06
**Confidence:** HIGH — every claim below is grounded in direct reads of `state/mod.rs`, `ipc/mod.rs`, `persistence.rs`, `platform/macos/observer.rs`, `platform/windows/mod.rs`, `App.tsx`, and `keymap.ts` (all quoted with file:line references). The only MEDIUM-confidence pieces are the general Rust/serde "schema_version + migration function" pattern in (b), sourced from serde's own docs since this codebase has no such precedent yet.

This is not generic domain research — it is a wiring diagram for v2.1 against the actor model that already exists. Read it alongside the four files above; line numbers will drift as the codebase evolves but the invariants and call-site names will not.

---

## 1. System Overview (current, annotated with v2.1 attachment points)

```
┌─────────────────────────────────────────────────────────────────────────┐
│ SolidJS Frontend (src/)                                                  │
│  App.tsx (signals, no store) ── startCapture() [single keydown listener] │
│   ├─ KeyCaptureField.tsx  ◄── (a) symbol keymap + mandatory-mod UX gate  │
│   ├─ MacroForm.tsx / MacroCard.tsx                                       │
│   ├─ handlePickerFocus() ◄── (c) REPLACE: pre-warm + custom listbox      │
│   └─ [NEW] SettingsPage.tsx ◄── (d) settings tab, self-exclusion toggle  │
└───────────────────────────────┬───────────────────────────────────────-─┘
                                 │ invoke() / listen("state-changed")
┌────────────────────────────────▼──────────────────────────────────────-─┐
│ IPC Layer — src-tauri/src/ipc/mod.rs (thin translation only)             │
│  bind_hotkey / set_macro_trigger_key / update_macro / add_macro          │
│  list_running_apps ◄── (c) filter self; (d) self-exclusion enforcement   │
│  [NEW] get_settings / update_settings ◄── (d)                           │
└───────────────────────────────┬───────────────────────────────────────-─┘
                                 │ Intent enum (mpsc channel)
┌────────────────────────────────▼──────────────────────────────────────-─┐
│ StateActor — src-tauri/src/state/mod.rs                                  │
│  AUTHORITATIVE state owner. (a) validation belongs HERE:                 │
│   resolve_trigger_key_update() ◄── add mandatory-modifier guard          │
│   check_trigger_key_conflict() / BindHotkey / AddMacro handlers          │
│  (d) [NEW] AppState.settings: AppSettings field, gate in                 │
│   action_should_inject() Gate 3 + target_app mutation handlers           │
│  broadcast_state() → state-changed event (full AppState projection)      │
└─────────┬──────────────────────────────────────────────┬───────────────-┘
          │ SchedulerIntent / ActionReady                 │ build_hotkey_bindings_vec()
┌─────────▼──────────────┐                    ┌───────────▼──────────────-┐
│ Scheduler (timers only)│                    │ Platform layer             │
│ scheduler/mod.rs        │                    │ macos/observer.rs:        │
│ never injects           │                    │  HOTKEY_BINDINGS (single) │
└─────────────────────────┘                    │  HotkeyBinding::matches() │
                                                │  ◄── (a) exact-match fix  │
                                                │ windows/mod.rs:           │
                                                │  WindowsHotkeyBinding     │
                                                │  build_mod_mask() (OK)    │
                                                └────────────────────────-─┘
┌───────────────────────────────────────────────────────────────────────-─┐
│ Persistence — src-tauri/src/persistence.rs                               │
│ ProfileManager: save/load/list/delete named JSON profiles                │
│  load_profile() ◄── (b) migration runs HERE, single choke point          │
│ [NEW] SettingsManager (sibling struct) ◄── (d) separate app_settings.json│
└───────────────────────────────────────────────────────────────────────-─┘
```

## 2. Component Responsibilities (existing vs. v2.1 new/modified)

| Component | Responsibility | Status for v2.1 |
|-----------|-----------------|------------------|
| `state/mod.rs::StateActor` | Sole owner of `AppState`; sole input-injection site (`inject_input`, `state/mod.rs:512`) | **MODIFIED** — new validation call sites, new `AppState.settings` field, new target-app gate |
| `state/mod.rs::resolve_trigger_key_update` | Shared conflict-resolution helper reused by `SetMacroTriggerKey` and `UpdateMacro` | **MODIFIED** — gains mandatory-modifier check |
| `ipc/mod.rs` | Thin `#[command]` → `Intent` translation, no business logic | **MODIFIED** (additive commands only) — `get_settings`/`update_settings`; `list_running_apps` gains a self-filter |
| `platform/macos/observer.rs::HotkeyBinding::matches` | keycode+flags → bool match against a binding | **MODIFIED** — subset-match → masked exact-match |
| `platform/windows/mod.rs::build_mod_mask` + hook_callback match | keycode+mod_mask → bool | **NO CHANGE** — already exact-match, already correct |
| `persistence.rs::ProfileManager` | JSON save/load/list/delete of macro profiles | **MODIFIED** — `load_profile` gains a migration step |
| `keymap.ts` | DOM code → native keycode/display-name tables | **MODIFIED** — additive symbol/punctuation rows only |
| `App.tsx::startCapture` / `KeyCaptureField.tsx` | Single global keydown-capture listener | **MODIFIED** — UX-only mandatory-modifier hint, non-authoritative |
| `App.tsx::handlePickerFocus` + native `<select>` in `MacroForm.tsx`/`MacroCard.tsx` | Fetch running apps on dropdown focus | **REPLACED** — new `ProcessPicker.tsx` custom listbox, pre-warm on mount |
| *(new)* `persistence.rs::SettingsManager` or `settings.rs` | Load/save `app_settings.json` (singleton, not per-profile) | **NEW** |
| *(new)* `state::AppSettings` struct | `self_exclude: bool` (extensible) | **NEW** |
| *(new)* `Intent::UpdateSettings` | Mutate settings through the same Intent channel | **NEW** |
| *(new)* platform `self_process_identifier()` (macos + windows) | Resolve AutoMux's own bundle-id / exe path | **NEW**, small, independent |

---

## 3. (a) Trigger keys as (keycode + modifier mask) — where validation belongs

**Verdict: StateActor Intent handlers are the sole authoritative gate. Frontend and IPC are non-authoritative UX affordances only.**

### Why the layering has to be this way

- The frontend is documented as "a read-only projection" (`StateActor pushes full AppState on every change`) — it has no filesystem access and no channel into the platform hotkey registries. Any validation living only in `KeyCaptureField.tsx` / `startCapture` (`App.tsx:699-734`) can be skipped by any other caller of `invoke("bind_hotkey"...)` — dev tools, a future scripting surface, or simply a stale frontend build talking to a newer backend. It must not be the enforcement point.
- `ipc/mod.rs`'s own docstrings describe every command as delegating straight to `StateManager::send_intent()` with no business logic (`add_macro`, `bind_hotkey`, `set_macro_trigger_key`, `update_macro` — `ipc/mod.rs:9-195`). Putting the mandatory-modifier rule here would duplicate logic that must also exist in the StateActor (since IPC has no ability to reject `Intent::LoadProfile`-sourced or hotkey-observer-sourced state changes) and would violate this file's established "thin translation" contract.
- The StateActor is explicitly "the ONLY place input is injected" and the sole owner of `AppState` (`state/mod.rs:470-471`, `state/mod.rs:118`-adjacent doc comments). Every mutation is expressed as an `Intent` variant. This is where the rule must live so it cannot be bypassed by ANY caller — IPC, hotkey-driven `ToggleMacroHotkey`, or a future profile-import path.

### Concrete implementation

There are **three** call sites in `state/mod.rs` that currently accept a `(trigger_key, trigger_modifiers)` pair and must all enforce the same rule — this codebase already flags exactly this kind of duplication risk in its own comments ("reuse resolve_trigger_key_update... RESEARCH.md's Don't-Hand-Roll table flags duplication as a drift risk", `state/mod.rs:653-656`), so the fix should be **one new pure function**, not three copies of an `if`:

```rust
/// v2.1: A trigger_key without a modifier hijacks ordinary typing — reject it
/// at the single authoritative mutation boundary. Clearing (trigger_key=None)
/// is always allowed regardless of trigger_modifiers.
pub(crate) fn validate_mandatory_modifier(
    trigger_key: Option<u16>,
    trigger_modifiers: u64,
) -> Result<(), String> {
    if trigger_key.is_some() && trigger_modifiers == 0 {
        return Err("Trigger keys must include at least one modifier (⌘/Ctrl/Shift/Option).".into());
    }
    Ok(())
}
```

Call it at the top of:
1. **`resolve_trigger_key_update`** (`state/mod.rs:242-255`) — this single change covers BOTH `Intent::SetMacroTriggerKey` (`state/mod.rs:610`) and `Intent::UpdateMacro` (`state/mod.rs:652`), since both already funnel through this helper.
2. **`Intent::AddMacro`'s inline conflict check** (`state/mod.rs:556-563`) — today this silently *drops* a conflicting trigger key (`config.trigger_key = None`); it needs the same guard, and honestly should be refactored to also route through a shared helper rather than duplicating the conflict-check inline, since it is already visibly diverging from the `BindHotkey`/`UpdateMacro` reply-with-`Err` pattern (`AddMacro` never surfaces a rejection to the caller — it silently coerces). v2.1 planners should decide whether to fix that inconsistency in the same pass (recommended — it's the same root cause).
3. **`Intent::BindHotkey`** (`state/mod.rs:692-719`) — add the guard before the existing `check_trigger_key_conflict` call.

### The `HotkeyBinding::matches` change — this is the part most likely to be missed

`platform/macos/observer.rs:48-52`:
```rust
fn matches(&self, keycode: u16, flags: CGEventFlags) -> bool {
    keycode == self.keycode && (flags.bits() & self.modifiers) == self.modifiers
}
```
This is a **subset (containment) match**: it only requires the binding's modifier bits to be *present* in the live event's flags — it does not reject *extra* modifier bits. Two consequences, both real bugs once modifiers become mandatory and users start binding richer combos:

1. **Prefix ambiguity.** A macro bound to `Cmd+F` and another bound to `Cmd+Shift+F` will *both* match a live `Cmd+Shift+F` keypress (the required bits of the first binding are a subset of the second event's flags). The dispatch loop (`observer.rs:407-426`) does `for binding in bindings.iter() { if binding.matches(...) { ...; break; } }` — it fires whichever binding appears first in `Vec<HotkeyBinding>`, and that Vec is rebuilt from `HashMap<Uuid, MacroConfig>` iteration order (`build_hotkey_bindings_vec`, `state/mod.rs:384-398`), which is **unspecified per Rust's `HashMap`**. Today this is a low-probability wrong-macro-fires bug; mandatory modifiers will make multi-modifier combos common and raise the odds of collision.
2. **Inconsistency with Windows.** Windows already does **exact** equality — `binding.modifiers == mod_mask` (`platform/windows/mod.rs:541`, `mod_mask` built fresh per keypress by `build_mod_mask()`, `windows/mod.rs:469-491`). macOS and Windows currently have *different* combo-matching semantics for the identical `MacroConfig.trigger_modifiers` field. That's a correctness gap that predates v2.1 but becomes user-visible exactly when combos are the new expected feature.

**Fix:** mask `flags.bits()` down to only the four canonical `CGEventFlags` modifier bits before comparing (Shift `0x20000` | Control `0x40000` | Option `0x80000` | Command `0x100000` — pinned already by the `cg_event_flag_constants` test, `observer.rs:629-645`), then require **exact equality**, matching Windows:

```rust
const MODIFIER_MASK: u64 = 0x020000 | 0x040000 | 0x080000 | 0x100000;
fn matches(&self, keycode: u16, flags: CGEventFlags) -> bool {
    keycode == self.keycode && (flags.bits() & MODIFIER_MASK) == self.modifiers
}
```
**Pitfall to flag for the implementing phase:** do NOT compare raw `flags.bits()` without masking — `CGEventFlags` also carries CapsLock (`AlphaShift`, `0x10000`), Fn (`0x800000`), NumericPad (`0x200000`), Help (`0x400000`), and device-dependent low-byte bits. An unmasked exact-equality comparison would silently break every hotkey the instant a user toggles CapsLock. Masking to just the four bits before the equality check is what makes the exact-match fix safe.

**Does this violate the single-`HOTKEY_BINDINGS`-registry invariant?** No — `matches()` is a pure predicate consulted by the existing single registry; nothing about this change adds a second registry or a second dispatch path.

---

## 4. (b) Profile migration — where it lives and how it must fail safe

**Verdict: migration runs inside `persistence.rs::ProfileManager::load_profile`, as a pure post-deserialize transform, never in the StateActor and never in the UI.**

### Why the existing `#[serde(default)]` pattern is not enough

The codebase's only precedent — `profile_backwards_compat` (`state/mod.rs:1373-1442`) plus `#[serde(default)]` on `MacroConfig.trigger_modifiers` and `AppState.conflicts` — is a **pure field-accretion** pattern: a missing field silently defaults, and the default (`0`, `[]`) is a *valid, meaningful* value going forward. That works for adding new optional data. It structurally cannot express v2.1's need, which is the opposite shape of problem: an *old, previously-valid* value (`trigger_modifiers: 0` paired with `Some(trigger_key)`) must now be treated as **invalid** and actively cleared. Defaulting-on-missing-field cannot invalidate a value that *was present* in the old JSON. This is a genuinely different category of change from every prior serde-compat fix in this codebase, and needs an explicit migration step, not another `#[serde(default)]`.

### Recommended shape: explicit `schema_version` + a total, non-fallible migration function

This is the standard pattern for serde-persisted configs generally (see [serde's enum-representation docs](https://serde.rs/enum-representations.html) for the underlying mechanics serde offers — versioning itself is an application-level convention on top, not a serde feature): a `u32` version field, defaulted via the same `#[serde(default)]` trick for old files (they don't have the field → default `0`), and an explicit migration chain gated on version number rather than on structural sniffing.

```rust
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProfileData {
    #[serde(default)]  // absent in every pre-v2.1 file → 0
    pub schema_version: u32,
    pub name: String,
    pub macros: HashMap<Uuid, MacroConfig>,
    #[serde(default = "default_true")]
    pub engine_active: bool,
}

impl ProfileData {
    /// Total, panic-free. Only ever CLEARS a trigger binding — never removes
    /// a macro, never touches name/sequence/enabled/target_app.
    pub fn migrate(mut self) -> Self {
        if self.schema_version < 1 {
            for mac in self.macros.values_mut() {
                if mac.trigger_key.is_some() && mac.trigger_modifiers == 0 {
                    mac.trigger_key = None;
                    mac.trigger_modifiers = 0;
                }
            }
            self.schema_version = 1;
        }
        self
    }
}
```

Call `.migrate()` at the end of `ProfileManager::load_profile` (`persistence.rs:120-141`), right after `serde_json::from_str` succeeds:
```rust
let profile: ProfileData = serde_json::from_str(&json)
    .map_err(|e| format!("Failed to parse profile '{}': {}", name, e))?;
Ok(profile.migrate())
```

### Why this location and not StateActor / UI

- `load_profile` is the **single choke point** every profile read goes through — both the startup path (`load_or_create_default`, `persistence.rs:197-207`) and every named-profile load reachable from `Intent::LoadProfile` (`state/mod.rs:856-913`) and the `load_profile` IPC command (`ipc/mod.rs:383-394`). Migrating here guarantees no path can bypass it.
- Doing it in the StateActor would tie migration to `Intent::LoadProfile`'s handler specifically — any *other* future code path that calls `ProfileManager::load_profile` directly (there already are two: startup restoration and the IPC command) would silently see un-migrated data unless the StateActor intercepted every one of them, which it doesn't and shouldn't.
- Doing it in the UI is categorically wrong: the frontend has no filesystem access, no business-logic role (see `AppState` docs: frontend is "a read-only projection"), and pushing an un-migrated bare-key macro into `AppState` even briefly would let it re-arm `HOTKEY_BINDINGS` for at least one `broadcast_state()` cycle before any UI-side "fix" could apply — a race the backend-only approach avoids by construction.

### The data-loss failure mode, addressed directly

v2.1's migration design must satisfy the exact invariant that `Intent::LoadProfile`'s existing fix already encodes and tests for: **a failed load must never destroy previously-saved data.** That fix (`state/mod.rs:856-913`, tested by `failed_load_does_not_wipe_saved_default_profile`, `persistence.rs:332-391`) works by never calling `state.macros.clear()` until *after* `profile_mgr.load_profile()` returns `Ok`. Migration sits entirely inside that `Ok` path, so the same guarantee must be designed into `migrate()` itself:

1. **`migrate()` must be total and infallible by construction** — no `unwrap()`, no fallible step, `Result`-free signature. It is a pure `HashMap` walk that can only ever null out two fields (`trigger_key`, `trigger_modifiers`) on macros that already violate the new invariant. It cannot introduce a *new* load-failure mode, because it cannot fail at all.
2. **It only ever clears a binding, never a macro or a whole profile.** This is the design decision that specifically prevents "migration wipes a user's macros" from recurring: the blast radius of a migration bug is bounded to *one field on one macro*, which is trivially recoverable (the user re-binds a key) — not the whole-profile wipe class of bug this project already shipped and fixed once (`Intent::LoadProfile` clearing macros before a failed load).
3. **Do not eagerly rewrite the file on read.** Leave the on-disk JSON at its old `schema_version` until the *next* natural save — exactly how `trigger_modifiers` defaulting already behaves today (no rewrite-on-read anywhere in this codebase). The existing auto-save-after-every-mutation pipeline (`auto_save_default`, `state/mod.rs:983-1002`, RELY-04) will persist `schema_version: 1` the first time the user does anything. This avoids a half-migrated write hitting disk mid-session and keeps `load_profile` a read-only operation, matching its current contract.

### Required regression tests (mirror the existing two directly)

- A `migration_v0_clears_bare_key_bindings` test, structurally identical to `profile_backwards_compat` (`state/mod.rs:1373-1442`): hand-craft a pre-v2.1 JSON with `trigger_key: Some(50)` and no `trigger_modifiers`/`schema_version` fields; assert that after `ProfileManager::load_profile`, `trigger_key == None`, `trigger_modifiers == 0`, `schema_version == 1`, and every other field (`name`, `sequence`, `enabled`, `target_app`) is byte-identical to the input.
- Extend `failed_load_does_not_wipe_saved_default_profile` (`persistence.rs:332-391`) with a variant where the *saved* file is pre-v2.1 shaped, to prove the migration path doesn't reintroduce the exact bug class this test already guards against.

---

## 5. (c) Process picker — data-flow verdict

**Verdict: keep `list_running_apps` a one-shot IPC query (do NOT add it to `AppState`), but move the fetch trigger from "on `<select>` focus" to "pre-warm on form mount + light interval refresh while the form is open," AND replace the native `<select>` with a custom in-DOM listbox.**

### Should the running-apps list live in `AppState`?

**No.** Reasoning by comparison to the one derived field that *does* live in `AppState` today, `conflicts` (`state/mod.rs:132-136`): `conflicts` is recomputed by `recompute_conflicts()` **only** on state-mutating `Intent`s (add/remove/enable/rebind/load a macro) — it changes in lockstep with the data that's already being broadcast. The running-apps list has a completely different change cadence: it changes on OS process lifecycle events (another app launches/quits), which are **uncorrelated** with any `Intent` AutoMux's own StateActor processes. `state-changed` is already emitted on *every single* Intent (`run()`'s `tokio::select!` loop, `state/mod.rs:447-467`) — toggling one macro's enabled flag would have to also re-serialize and re-broadcast the entire running-apps list to every listener, for data nobody but an open picker cares about. That's a broadcast-amplification anti-pattern this codebase doesn't currently have anywhere else, and it would bloat the `state-changed` payload for reasons unrelated to macro state. Keep it a request/response IPC call, matching architecture's existing designation of `list_running_apps` as "Fetched on picker focus — no server-side caching (D-06)" (`ipc/mod.rs:121-123`) — only the *trigger timing* needs to change, not the transport.

**Can the existing NSWorkspace/EnumProcesses active-app observer be reused?** No — it is architecturally a different API surface. `MacPlatformObserver`/`WindowsPlatformObserver` (`observer.rs:495-605`, `platform/windows/mod.rs:368-390`) track *one* value, the currently-foreground app, pushed via `Intent::ActiveAppChanged` on every app switch. `list_running_apps_impl` (`observer.rs:178-198`, `windows/mod.rs:320-361`) enumerates the *entire* running-app set via a structurally different OS call (`NSWorkspace.runningApplications()` vs. `EnumWindows`). There is no way to derive one from the other without doing the full enumeration anyway. What CAN be reused is the *trigger*: since the NSWorkspace activation notification already fires on every app switch and already drives `ActiveAppChanged`, the frontend's picker-refresh interval can piggyback conceptually on the same signal by simply re-polling on a short interval while the form is open — no new backend event is needed for this.

### Fix for "first open shows Loading" and "click selects a neighbouring row"

Both symptoms trace to the same root cause already diagnosed in this codebase's own code comments (`App.tsx:736-766`): `handlePickerFocus` fetches **at focus time**, and a native `<select>`'s OS-rendered dropdown popup is not part of the DOM in the same way its `<option>` children are — mutating those children while the popup is open is documented there as "not safe across browsers/webviews and corrupts the click-to-value mapping." The 2026-08-04 fix (reference-preserving array merge, replacing an earlier broken `reconcile()` attempt) reduced *how often* the options mutate while open, but did not eliminate the underlying hazard: any refetch that lands while the dropdown is visually open can still desync the native popup's index-to-option mapping from what's rendered.

Two changes, both necessary:

1. **Change the fetch trigger.** Move the `list_running_apps` call from `onFocus` (`handlePickerFocus`, still wired to `onTargetFocus` in `App.tsx:1258`/`1361`) to an `onMount`-style pre-warm the first time the macro form/edit-card is opened, plus a light interval refresh (e.g. every 3–5s, mirroring the *already-established* 3s accessibility/input-monitoring poll pattern in `App.tsx:429-447`) for as long as the form stays open. By the time the user actually opens the dropdown, `apps()` is already populated and `appsLoading()` is already `false` — eliminating the "stuck Loading on first open" symptom, since there is no synchronous fetch racing the click-to-open.
2. **Replace the native `<select>` with a custom listbox.** Pre-warming *reduces* the odds of a refetch landing while the dropdown is open, but a 3–5s poll can still fire during an open dropdown, and the underlying native-popup-DOM-desync class of bug is not something client-side state management can fully close while a native `<select>` is in play. Given (i) Core Value is reliability, and (ii) this codebase already has precedent for hand-rolling custom controls instead of native ones where native controls don't fit the app's needs (`KeyCaptureField.tsx` is already a fully custom capture UI, not a native `<input type="text">`), the architecturally consistent fix is a new **`ProcessPicker.tsx`** component: a positioned `<div role="listbox">` with `<div role="option">` rows, entirely in-DOM. This removes the OS-overlay/DOM-desync hazard by construction — the browser's click event always resolves against whatever DOM node is actually rendered at that pixel, with no host-native intermediary that can hold a stale index mapping — so mutating the row list at any time, including while the listbox is visually open, is always safe. This also gives room for standard combobox affordances (type-to-filter, keyboard nav) the native `<select>` doesn't offer well in a Tauri WebView.

**Files touched:** new `src/components/ProcessPicker.tsx`; `MacroForm.tsx` and `MacroCard.tsx` swap their `<select>` usage for it; `App.tsx`'s `handlePickerFocus` becomes a mount-triggered `refreshRunningApps()` plus an interval, still calling the same `list_running_apps` IPC command — no backend change required for this part beyond (d)'s self-filter.

---

## 6. (d) Settings as state

**Verdict: settings are a new, separate, app-level (not per-profile) concern — new `AppSettings` struct, new `settings.json` file distinct from profiles, new `Intent` variant, and enforcement at TWO named gates (belt-and-suspenders, matching this codebase's established pattern of dual enforcement — see the hotkey conflict pre-check at `AddMacro` plus the authoritative check at `BindHotkey`).**

### Where settings live relative to `AppState` / `Intent` / `ProfileManager`

**Not part of `ProfileData`.** Profiles are explicitly a *swappable, multiple, named* concept (`ProfileManager::save_profile`/`load_profile`/`list_profiles`, `persistence.rs:100-193`) — the whole point is a user can have several and switch between them (`handleLoadProfile`, `App.tsx:819-835`). Self-exclusion is a singleton app-level preference; if it lived inside `ProfileData`, loading a different macro profile would silently change whether AutoMux can target itself — an unrelated, surprising side effect, and a violation of single-responsibility between "which macros am I running" and "how does this installation of AutoMux behave."

**A separate JSON file**, following the precedent already set by the TCC sentinel flag (`tcc_granted.flag`, `persistence.rs:210-249`): a file living directly in `app_data_dir` (not inside `profiles/`) so it survives all profile operations and is discoverable independently. Concretely, add to `persistence.rs` (or a new sibling `settings.rs` module, cfg-consistent with this file's existing organization):

```rust
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct AppSettings {
    #[serde(default)]
    pub self_exclude: bool,   // default true is a *behavioral* choice, see below
}

pub struct SettingsManager { path: PathBuf }
impl SettingsManager {
    pub fn from_app_handle(app_handle: &tauri::AppHandle) -> Result<Self, String> { /* app_data_dir().join("settings.json") */ }
    pub async fn load(&self) -> AppSettings { /* best-effort, default on missing/corrupt, mirrors load_or_create_default */ }
    pub async fn save(&self, s: &AppSettings) -> Result<(), String> { /* tokio::fs::write, mirrors save_profile */ }
}
```

**Part of `AppState`, so it's part of the pushed projection**, matching the treatment of `conflicts`: add `pub settings: AppSettings` to `AppState` (`state/mod.rs:121-137`) with `#[serde(default)]`. This is safe precisely *because* `AppState` is never serialized wholesale to disk — `ProfileData` is built field-by-field explicitly in `auto_save_default`/`save_profile` (`state/mod.rs:986-1002`, `ipc/mod.rs:368-374`), so adding a field to `AppState` cannot leak into profile JSON by accident. It DOES mean the Settings page can read live state via the exact same `state-changed` listener every other component already uses (`App.tsx:389-397`) — no new event channel needed.

**New `Intent::UpdateSettings(AppSettings, oneshot::Sender<Result<(), String>>)`**, handled in `StateActor::handle_intent` by writing `self.state.settings = settings`, calling `self.settings_mgr.save(&self.state.settings).await`, and replying. This is the same shape as every other mutating Intent in this file — no new architectural pattern, just one more variant. `StateActor` needs a `settings_mgr: Arc<SettingsManager>` field alongside its existing `profile_mgr: Arc<ProfileManager>` (`state/mod.rs:224`), constructed and injected the same way in `lib.rs`.

### How self-exclusion is actually enforced — name the gate(s)

**Two gates, both named, matching this codebase's own established defense-in-depth pattern** (the hotkey system already has an inline pre-check at `AddMacro` *and* an authoritative check at `BindHotkey` for the identical conflict rule — see §3 above; self-exclusion should follow the same shape):

1. **Picker-level filter (UX gate, prevents the mistake from being made).** `list_running_apps_impl` on both platforms (`observer.rs:178-198` for macOS, `windows/mod.rs:320-361` for Windows) filters AutoMux's own entry out of the returned `Vec<RunningApp>` before it ever reaches the frontend. Needs a small new per-platform helper, `fn self_process_identifier() -> Option<String>` — on macOS this can be a compile-time constant (`com.alvaro.automux`, the app identifier already fixed in `tauri.conf.json`) or read via `NSBundle.mainBundle().bundleIdentifier()` for correctness against future identifier changes; on Windows it requires `std::env::current_exe()` resolved to the same path-string shape `get_app_name_from_hwnd` already produces (`windows/mod.rs:280-314`), since Windows identifiers are full exe paths, not bundle IDs.
2. **StateActor mutation-time gate (the authoritative, name-this-one gate).** In the `Intent::SetMacroTargetApp` (`state/mod.rs:597-609`), `Intent::AddMacro` (`state/mod.rs:544-574`), and `Intent::UpdateMacro` (`state/mod.rs:652-691`) handlers, reject (or coerce to `None`, matching the `AddMacro` trigger-key precedent) any `target_app` equal to `self_process_identifier()` **whenever `state.settings.self_exclude` is true**. This is the gate that actually matters for correctness — the picker filter is UX-only and can be bypassed by anything that calls `set_macro_target_app` directly (a stale frontend, a future profile-import feature, a hand-edited profile JSON with `target_app: "com.alvaro.automux"` loaded via `Intent::LoadProfile`). Only the StateActor-side check closes that path, because — same as (a) — the StateActor is the sole authoritative owner and every mutation is an `Intent`.

**Do NOT make `action_should_inject`'s Gate 3 (`state/mod.rs:297-325`, target-app match) the primary enforcement point.** That function runs on the scheduler's hot injection path; it's the right place for a *cheap secondary backstop* (`target == self_id ⇒ false`, essentially free to add given Gate 3 already does a string comparison) but the primary design goal should be that a self-targeted macro can never be *created* in the first place, not that it's silently neutered at fire time while still existing (and still displaying as "waiting" rather than the actually-informative "can't target AutoMux" in the UI). Recommend implementing both: the mutation-time rejection (primary, gives the user a clear error) and the Gate 3 backstop (defense-in-depth, cheap, consistent with this file's `HoldRelease` bypass and Gate 1/2/3 style already being heavily commented for exactly this kind of belt-and-suspenders reasoning).

---

## 7. (e) Build order

Grouped by real dependency, not by requirement number. Everything in a numbered "Independent" bucket can run in parallel (different files, no shared state).

### Wave 1 — fully independent, no cross-dependencies

- **(a-data)** Symbol/punctuation keycode tables — additive rows in `keymap.ts` (`DOM_KEYCODE_TO_CGKEYCODE`/`DOM_KEYCODE_TO_VK` + name maps) plus any Windows OEM-key gap-filling in the same tables. Pure data, zero backend touch.
- **(a-matches)** `HotkeyBinding::matches` exact-match fix in `platform/macos/observer.rs` — self-contained, unit-testable via a new test alongside `cg_event_flag_constants`. No dependency on anything else in this list.
- **(c)** Process picker rework — `ProcessPicker.tsx`, mount/interval refresh in `App.tsx`, swap-in inside `MacroForm.tsx`/`MacroCard.tsx`. Fully independent subsystem; only touches `list_running_apps`, which nothing else in this milestone modifies except (d)'s self-filter (additive, non-conflicting).
- **(d-scaffold)** `AppSettings` struct, `SettingsManager`, `Intent::UpdateSettings`, `get_settings`/`update_settings` IPC commands, `AppState.settings` field, and a basic Settings tab UI — all buildable and testable end-to-end (toggle a boolean, see it persist and round-trip) without any enforcement logic wired in yet.
- **(d-self-id)** `self_process_identifier()` helpers on both platforms — small, isolated, no dependency on the settings scaffold (it's a pure OS query).

### Wave 2 — depends on Wave 1 pieces landing first

- **(a-enforce)** Mandatory-modifier validation (`validate_mandatory_modifier`, wired into `resolve_trigger_key_update`, `AddMacro`, `BindHotkey`) — depends on **(a-data)** being merged first, so validating "must have a modifier" doesn't accidentally block legitimate new symbol-key binds that only just became representable; also should land *after* **(a-matches)**, so a newly-valid multi-modifier combo actually dispatches correctly the moment it becomes bindable, rather than shipping a feature that's reachable through validation but still buggy at match time.
- **(b)** Profile migration — a pure read-path change inside `ProfileManager::load_profile`, so it has no code dependency on (a-enforce) and *could* be built in parallel with it. However it **must ship in the same release** as (a-enforce), and ideally be merged and tested together: shipping (a-enforce) without (b) means existing saved bare-key bindings remain live and un-migrated (continuing to hijack typing, the exact bug being fixed), while shipping (b) without (a-enforce) is harmless but pointless. Treat them as a single deliverable gated together even though the code is independent.
- **(d-enforce)** Self-exclusion wiring — depends on **(d-scaffold)** (needs `AppSettings`/`Intent::UpdateSettings` to exist) and **(d-self-id)** (needs the identifier helpers), both from Wave 1. The two gates named in §6 (picker filter, StateActor mutation-time check) can be built together since they're small and share the same `self_process_identifier()` helper.

### Notes for the roadmapper

- (a) and (b) together are the highest-risk, most interdependent cluster — recommend one phase covering both, since shipping either alone is incomplete or actively harmful (see above).
- (c) and (d) are each fully self-contained and can be their own phases, run in parallel with the (a)+(b) phase or with each other — no shared files, no shared `Intent` variants, no shared state beyond the common `AppState`/`state-changed` broadcast mechanism every feature already rides on.
- Every proposal above was checked against the two hard invariants called out in the milestone context: **StateActor remains the sole input-injection site** (nothing above adds an injection call anywhere but `inject_input`) and **the single consolidated `HOTKEY_BINDINGS` registry is preserved** (the `matches()` fix and mandatory-modifier validation both operate on the existing single registry/build path; no second registry is introduced).

---

## Sources

- Direct reads (HIGH confidence, this codebase): `src-tauri/src/state/mod.rs`, `src-tauri/src/ipc/mod.rs`, `src-tauri/src/persistence.rs`, `src-tauri/src/platform/macos/observer.rs`, `src-tauri/src/platform/windows/mod.rs`, `src/App.tsx`, `src/keymap.ts`, `.planning/PROJECT.md`, `CLAUDE.md`.
- [Serde — Enum representations](https://serde.rs/enum-representations.html) — general background on serde's tagging mechanics referenced in §4; the `schema_version`-field + explicit-migration-function convention itself is a general Rust/serde application-level pattern, not a serde library feature, applied here to fit this codebase's existing `#[serde(default)]` precedent.

---
*Architecture research for: AutoMux v2.1 "Precision Binding & Targeting"*
*Researched: 2026-08-06*
