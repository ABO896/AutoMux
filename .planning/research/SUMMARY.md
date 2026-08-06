# Project Research Summary

**Project:** AutoMux v2.1 "Precision Binding & Targeting"
**Domain:** Desktop input-automation / global hotkey binding UX (Tauri 2 + Rust + SolidJS, shipped codebase)
**Researched:** 2026-08-06
**Confidence:** HIGH

## Executive Summary

v2.1 is a hardening milestone, not a greenfield feature milestone. Every capability in scope — symbol/punctuation trigger keys, modifier combinations, mandatory-modifier enforcement, a fixed process picker, and a settings page with self-exclusion — is achievable by fixing and extending code AutoMux already owns (`keymap.ts`, the platform hotkey observers, `ProfileManager`). No new dependency is required, and one candidate dependency (`global-hotkey` / `tauri-plugin-global-shortcut`) is explicitly rejected for this milestone because it would drop the `LLKHF_INJECTED`/injected-event filtering that a v2.0 bugfix specifically added to stop a macro from re-triggering itself — swapping the trigger engine would reintroduce a self-triggering feedback-loop bug class this codebase already paid down.

Two independently-corroborated defects anchor the milestone's real risk. First, **modifier-match asymmetry**: macOS's `HotkeyBinding::matches` does subset/containment matching while Windows does exact matching, and `check_trigger_key_conflict` uses exact-equality on *both* platforms — so two bindings that pass conflict detection (e.g. `Ctrl+F` and `Ctrl+Shift+F`) can silently double-fire on macOS only. Second, the **Windows premature-commit bug**: `DOM_KEYCODE_TO_VK` contains entries for the modifier keys themselves, so `startCapture` commits a binding the instant a modifier is pressed, while `DOM_KEYCODE_TO_CGKEYCODE`'s omission of those same entries accidentally masks the identical bug on macOS today. This is the milestone's sharpest landmine: completing the macOS table to add symbol-key support (in scope) will silently reintroduce this bug on macOS unless `startCapture` gains an explicit modifier-code guard checked before table lookup. Treat that guard as a hard, structural requirement of the symbol-key phase, not an afterthought.

The recommended approach: store all bindings as physical keycode + modifier bitmask (never a resolved character, to survive non-US layouts), enforce the mandatory-modifier rule and self-exclusion at the StateActor's single authoritative mutation boundary (never trust frontend-only or IPC-layer checks), migrate legacy bare-key bindings via a fail-closed, non-destructive, schema-versioned load-time transform that disables and flags rather than silently clears or auto-fixes, and rebuild the process picker around a custom in-DOM listbox with pre-warmed data rather than re-attempting fixes to the native `<select>` — a fix class already proven to fail once in this codebase (`reconcile()` on a plain `createSignal`). Key open decisions for the roadmap: whether key suppression (vs. pass-through) ships this milestone (the owner selected "require a modifier," not suppression, so this needs an explicit call), and whether the panic key becomes user-configurable now or stays hardcoded.

## Key Findings

### Recommended Stack

No new dependencies for v2.1. All four capabilities extend existing, already-hardened code: `keymap.ts` needs 11 additive macOS forward-map rows (values already correct in the reverse map) plus 11 net-new Windows `VK_OEM_*` rows; the existing Rust hotkey observers need a matching-semantics fix, not new capability; settings persistence reuses `ProfileManager`'s exact `tokio::fs`+`serde_json`+`app_handle.path()` pattern via a new sibling `SettingsManager`. `global-hotkey`/`tauri-plugin-global-shortcut` (both actively maintained, verified live against crates.io/npm) is a legitimate future fallback only if the targeted matching-logic fix proves insufficient — and even then it must ship as its own phase with an explicit injected-event-feedback-loop test, because Carbon `RegisterEventHotKey` / Win32 `RegisterHotKey` have no equivalent to `LLKHF_INJECTED`. `tauri-plugin-store`, `confy`, and `directories` are all explicitly rejected as redundant with `ProfileManager`'s existing pattern and Tauri's own path resolver.

**Core technologies (extend, don't add):**
- `src/keymap.ts` — extend forward maps with verified `kVK_ANSI_*` (macOS) and `VK_OEM_*` (Windows) entries; keep physical-keycode storage, never resolved characters
- Existing Rust hotkey observers (`platform/macos/observer.rs`, `platform/windows/mod.rs`) — fix `HotkeyBinding::matches` to exact-match masked to the 4 canonical modifier bits; Windows side is already correct
- `ProfileManager` pattern (`persistence.rs`) — clone the pattern for a new `SettingsManager` writing a sibling `settings.json`, not `tauri-plugin-store`

### Expected Features

**Must have (table stakes):**
- Modifier-required trigger validation, with function keys exempt — every purpose-built trigger tool surveyed (Keyboard Maestro, Hammerspoon, PowerToys) enforces this; bare-key hijacking is a defect in this category, not a feature
- Load-time migration of legacy bare-key binds: disable + flag, never delete, never auto-prefix, never grandfather
- Physical-key-based binding storage + platform-native display labels (⌃⌥⇧⌘ glyph order on macOS, `Ctrl+Shift+9` word form on Windows) — avoids the documented non-US-layout `code`-vs-`key` mismatch bug class
- Process picker: no stuck "Loading," correct row-click hit-testing, manual refresh
- Self-exclusion (AutoMux cannot target itself), start-on-login, minimize-to-tray, global enable/disable, confirm-before-destructive-action

**Should have / open decision:**
- Key suppression on trigger fire (universal default across every tool surveyed, and the platform capability already exists via `CGEventTap`/`WH_KEYBOARD_LL`) — **the project owner has not yet selected this policy**; they chose "require a modifier" as the fix, not suppression. Flag as an explicit roadmap decision, not an assumed requirement.
- Resolved-character secondary annotation on symbol binds (e.g. "⇧9 → (") — genuine differentiator, no surveyed tool does it well

**Defer (v2.1.x / v2+):**
- User-configurable panic key (currently hardcoded Cmd/Ctrl+Shift+Q) — real gap, every mainstream auto-clicker has it, but not in this milestone's explicit scope; if added later it MUST obey the same modifier-required + suppression rules or it reintroduces the exact bug being fixed
- Live OS-layout-switch re-resolution of binding labels — explicitly out of scope
- Search/filter in process picker

### Architecture Approach

This is a wiring update against the existing actor model, not a new architecture. StateActor remains the sole owner of `AppState` and the sole input-injection site; every new validation, migration, and enforcement point attaches to Intent handlers already in `state/mod.rs`, never to the frontend or IPC layer (both are non-authoritative by this codebase's own established convention).

**Major components (new/modified):**
1. `StateActor::resolve_trigger_key_update` (+ `AddMacro`, `BindHotkey`) — gains one shared `validate_mandatory_modifier` guard, the single authoritative enforcement point for the modifier-required rule
2. `platform/macos/observer.rs::HotkeyBinding::matches` — changes from subset-match to exact-match masked to the 4 canonical `CGEventFlags` modifier bits, bringing it into agreement with Windows and with `check_trigger_key_conflict`
3. `persistence.rs::ProfileManager::load_profile` — gains a `schema_version`-gated, total, panic-free `migrate()` step that only ever clears `trigger_key`/`trigger_modifiers` on macros violating the new rule, never removes a macro, never auto-persists
4. New `SettingsManager` + `AppSettings { self_exclude: bool }` + `Intent::UpdateSettings` — settings live in a separate `settings.json`, not inside `ProfileData` (self-exclusion must not vary by which profile is loaded)
5. New `ProcessPicker.tsx` — replaces the native `<select>` with an in-DOM `role="listbox"` component; `list_running_apps` stays a one-shot IPC query (never added to `AppState`, to avoid broadcast-amplifying `state-changed` for data unrelated to macro state), fetch trigger moves from `onFocus` to mount-time pre-warm + interval poll

### Critical Pitfalls

1. **Layout-dependent static display-name tables** — filling the symbol-key gap by hardcoding literal US-ANSI glyphs (`"="`, `"["`, etc.) mislabels every non-US-layout user's captured key. Resolve display labels live via `UCKeyTranslate` (macOS, with `kUCKeyTranslateNoDeadKeysBit`) / `ToUnicodeEx` (Windows, with a Shift-bit keyboard-state array) — binding storage (physical keycode) is already layout-safe and must stay that way.
2. **Modifier-match subset/exact asymmetry (cross-confirmed by ARCHITECTURE and PITFALLS)** — macOS subset-matches, Windows exact-matches, and `check_trigger_key_conflict` exact-matches on both — so `Ctrl+F` + `Ctrl+Shift+F` pass conflict detection but double-fire on macOS only at runtime. Fix: exact match masked to the 4 canonical modifier bits (Shift|Control|Option|Command, `0x1E0000`) on macOS; add a cross-platform test vector pinning "Ctrl+F fires on Ctrl+F, not on Ctrl+Shift+F" on both platforms.
3. **Windows premature-commit root cause is now diagnosed, and the fix is a trap (cross-confirmed by PITFALLS, independently verified from source)** — `DOM_KEYCODE_TO_VK` includes modifier-key entries so `startCapture` commits on the first modifier keydown; `DOM_KEYCODE_TO_CGKEYCODE`'s omission of the same entries accidentally masks the bug on macOS today. Completing the macOS table for symbol-key work will silently reintroduce this bug on macOS unless `startCapture` gains an explicit `MODIFIER_CODES` guard, checked before table lookup, on both platforms. This resolves STACK.md's open question about root cause — do not carry that uncertainty into planning.
4. **Bare-key validation must be backend-enforced, not frontend-only** — Tauri IPC is the real trust boundary; enforcing "modifier required" only in `KeyCaptureField.tsx` is bypassable via direct IPC calls, hand-edited profile JSON, or a stale frontend build. Enforce inside `resolve_trigger_key_update` (the shared choke point for `SetMacroTriggerKey`, `UpdateMacro`, and `AddMacro`'s trigger-key path).
5. **Migration must fail closed, mirroring an already-shipped fix pattern** — every pre-v2.1 saved binding has `trigger_modifiers: 0` by default; a naive `if trigger_modifiers == 0 { trigger_key = None }` on load silently strips working macros with zero user-visible signal. Reuse the `failed_load_does_not_wipe_saved_default_profile` pattern: migration is a pure, total, non-persisting in-memory transform, gated by a new `schema_version` field, that flags rather than clears, and never auto-writes the lossy result back to disk.

## Implications for Roadmap

ARCHITECTURE.md §7's wave-based dependency analysis is the recommended phase-grouping basis; carry it forward directly rather than inventing a different split.

### Phase 1: Modifier Matching & Mandatory-Modifier Enforcement (with Migration)
**Rationale:** (a) trigger-validation/matching-fix and (b) profile migration are the highest-risk, most interdependent cluster in the milestone — shipping validation without migration turns every existing user's saved trigger into rejected state with no recovery path on next launch; shipping migration without validation is harmless but pointless. Code-independent, but must ship as one deliverable. This is also the phase most likely to touch/regress shipped v2.0 safety machinery (emergency stop, conflict detection, injected-event filtering, CGEventTap mask, parallel execution) — sequence it first so regression risk is caught early, not compounded by later UI work landing on top of a still-shifting matching semantic.
**Delivers:** exact-match modifier matching (masked, both platforms agree), shared `validate_mandatory_modifier` guard wired into all three call sites, schema-versioned fail-closed migration of legacy bare-key bindings (disable + flag, never delete/auto-prefix/grandfather), symbol/punctuation keymap table completion with the modifier-commit guard added simultaneously (never split across phases — see Pitfall 3).
**Addresses:** modifier-required triggers, symbol/punctuation binding, modifier combinations, migration UX (reusing UX-11's conflict-reassignment UI pattern)
**Avoids:** Pitfall 2 (subset/exact asymmetry), Pitfall 3 (premature-commit reintroduction), Pitfall 5 (frontend-only enforcement), Pitfall 6 (destructive migration)

### Phase 2: Process Picker Rework
**Rationale:** Fully independent subsystem — touches only `list_running_apps`, `ProcessPicker.tsx`, `MacroForm.tsx`, `MacroCard.tsx`. Can run in parallel with Phase 1 or Phase 3; no shared `Intent` variants, no shared matching code.
**Delivers:** custom in-DOM listbox replacing the native `<select>` (the fix class needed after `reconcile()`-on-`createSignal` already failed once in this codebase), mount-time pre-warm + interval refresh replacing `onFocus`-triggered fetch, manual refresh affordance.
**Addresses:** stuck "Loading" on first open, row-click hit-testing correctness, list accuracy
**Avoids:** Pitfall 7 (re-attempting the already-failed diffing fix instead of addressing the actual native-popup timing root cause)

### Phase 3: Settings Page & Self-Exclusion
**Rationale:** Fully independent subsystem — new `SettingsManager`/`settings.json`, new `AppSettings` state, new `Intent::UpdateSettings`. Depends on Phase 2's process-picker fix landing first only for the picker-level self-exclusion filter (same enumeration code path); the StateActor-level authoritative gate is independent.
**Delivers:** `settings.json` persistence (separate file, not part of `ProfileData`), self-exclusion enforced at two named gates (picker-level filter for UX + StateActor mutation-time rejection for correctness, with an `action_should_inject` backstop), start-on-login, minimize-to-tray, global enable/disable.
**Uses:** `ProfileManager`'s async JSON pattern, Tauri's built-in autostart/tray plugin support
**Implements:** `SettingsManager`, `AppSettings`, dual-gate self-exclusion pattern

### Phase Ordering Rationale

- Phase 1 must land first (or at minimum, be substantially resolved) because it touches the shared `HOTKEY_BINDINGS` matching semantic that both conflict detection and runtime dispatch depend on — any UI work built against an unstable matching semantic risks needing rework.
- Phases 2 and 3 are architecturally isolated from Phase 1 and each other (different files, no shared `Intent` variants) and can run in parallel with Phase 1 or with each other, per ARCHITECTURE.md's explicit wave analysis.
- Grouping migration with modifier-validation (rather than as a follow-up) directly avoids the single worst failure mode identified across all four research files: shipping the validation rule without the migration path.

### Research Flags

Needs research during planning:
- **Phase 1** — the `UCKeyTranslate`/`ToUnicodeEx` live-resolution work for non-US layout display labels is new platform-API surface for this codebase (no existing precedent); the exact `schema_version` migration mechanics are a new pattern for `persistence.rs` (only field-accretion `#[serde(default)]` precedent exists today, not value-invalidation).

Standard patterns (skip deep research):
- **Phase 2** — process picker fix is a well-understood web-UI pattern (custom listbox replacing native `<select>` for async-populated data); no new platform APIs.
- **Phase 3** — settings persistence is a direct clone of `ProfileManager`'s already-proven pattern; Tauri autostart/tray are documented official plugins.

## Confidence Assessment

| Area | Confidence | Notes |
|------|------------|-------|
| Stack | HIGH | All versions verified live against crates.io/npm registry JSON APIs, cross-checked against Apple HIToolbox headers and Microsoft's official VK reference — not training-data recall |
| Features | MEDIUM | Grounded in official docs/support pages for 7+ established tools, cross-checked ≥2 sources per claim, but sourced via web search rather than a curated documentation index |
| Architecture | HIGH | Every claim grounded in direct reads of this codebase's own source files with file:line references; only the general serde `schema_version` pattern is MEDIUM (no in-repo precedent) |
| Pitfalls | HIGH for codebase-grounded findings (direct source reads); MEDIUM for general OS-API-behavior claims (verified against Microsoft Learn / Apple Developer docs, cross-corroborated) |

**Overall confidence:** HIGH

### Gaps to Address

- **Suppress-vs-pass-through policy is unresolved.** FEATURES.md found suppress-by-default is universal in this tool category and the platform capability already exists — but the project owner selected "require a modifier" as the fix, not suppression, and has not made this policy call. The roadmapper should surface this as an explicit decision point before Phase 1 planning locks in scope, since an unsuppressed `Ctrl+Shift+9` still leaks a literal `(` or a Ctrl-chord to the focused app even with the modifier-required rule.
- **`AddMacro`'s silent-drop-on-conflict inconsistency** (ARCHITECTURE) — today `AddMacro` silently coerces a conflicting trigger to `None` rather than surfacing an error like `BindHotkey`/`UpdateMacro` do. Same root cause as the mandatory-modifier work; recommend fixing in the same pass but confirm with the roadmapper whether it's in scope.
- **Self-exclude default: on vs. opt-in** (ARCHITECTURE) — not resolved by any of the four research files; needs a product decision before Phase 3 implementation.
- **Configurable panic key** — flagged as a real gap by FEATURES but explicitly out of this milestone's stated scope; confirm it stays deferred.
- **Left/right modifier distinction** (PITFALLS) — neither platform's modifier-flag API used here distinguishes physical side (documented hard platform ceiling, not a bug); needs to be a documented decision so nobody scopes "left-Ctrl-only bindings" in by mistake.

## Sources

### Primary (HIGH confidence)
- Direct codebase reads: `src-tauri/src/state/mod.rs`, `src-tauri/src/ipc/mod.rs`, `src-tauri/src/persistence.rs`, `src-tauri/src/platform/macos/observer.rs`, `src-tauri/src/platform/windows/mod.rs`, `src/App.tsx`, `src/keymap.ts`, `.planning/PROJECT.md`, `CLAUDE.md`
- `https://crates.io/api/v1/crates/<name>` and `https://registry.npmjs.org/<name>` JSON APIs — live version/maintenance data for `global-hotkey`, `tauri-plugin-global-shortcut`, `tauri-plugin-store`, `confy`, `directories`, `rdev`, `device_query`, `keyboard-types`
- `https://raw.githubusercontent.com/tauri-apps/global-hotkey/dev/src/platform_impl/{macos,windows}/mod.rs` — confirmed Carbon/Win32 registration mechanisms and absence of injected-event filtering
- Apple `HIToolbox/Events.h` (via phracker/MacOSX-SDKs mirror) and Microsoft Learn `Winuser.h` Virtual-Key Codes reference — verified `kVK_ANSI_*`/`VK_OEM_*` hex values
- Apple Developer Docs (`UCKeyTranslate`, `CGEventFlags`, `TISGetInputSourceProperty`), Microsoft Learn (`LowLevelKeyboardProc`, `RegisterHotKey`, `ToUnicodeEx`/`MapVirtualKeyEx`)

### Secondary (MEDIUM confidence)
- Keyboard Maestro, Hammerspoon, PowerToys, AutoHotkey, Karabiner-Elements, BetterTouchTool, Raycast official docs — modifier-required policy, suppression defaults, binding-display conventions (cross-checked ≥2 tools per claim)
- `getpaseo/paseo` #1007, tkainrad.dev, mjtsai.com — non-US layout `code`-vs-`key` mismatch bug class
- `input-leap/input-leap` #1458 — `WH_KEYBOARD_LL`/`GetAsyncKeyState` ordering race

### Tertiary (LOW confidence)
- None flagged — all four research files applied ≥2-source cross-checking per claim where the claim wasn't a direct codebase read.

---
*Research completed: 2026-08-06*
*Ready for roadmap: yes*
