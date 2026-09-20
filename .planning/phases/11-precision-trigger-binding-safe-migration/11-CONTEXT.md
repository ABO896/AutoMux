# Phase 11: Precision Trigger Binding & Safe Migration - Context

**Gathered:** 2026-09-20
**Status:** Ready for planning

<domain>
## Phase Boundary

Users can bind a macro trigger to any letter, digit, symbol, or punctuation key combined with a modifier. The combination is captured correctly, matched exactly and identically on macOS and Windows, and displayed in each platform's native convention. Every pre-v2.1 saved trigger is preserved through migration rather than silently broken by the new mandatory-modifier rule.

Requirements: BIND-01..BIND-11, MIGR-01..MIGR-04 (see `.planning/REQUIREMENTS.md`). Every requirement must hold on BOTH platforms; a capability verified on one and assumed on the other does not count.

</domain>

<decisions>
## Implementation Decisions

### Bare-key migration UX (MIGR-01/02)
- **D-01:** A migrated legacy macro (bare-key trigger) is shown as a **dimmed card with an inline "Needs new trigger" badge**, with the existing key-capture widget offered inline. No new UI surface beyond the badge.
- **D-02:** On first load after upgrade, show a **one-time dismissible notice** listing how many / which macros were disabled. Dismissal is remembered in `localStorage`, following the existing `automux.hotkey_global_notice_dismissed` pattern in `src/App.tsx`.
- **D-03:** Rebinding a flagged macro **clears the flag only**; the macro **stays disabled** until the user explicitly enables it. Nothing starts firing unexpectedly on capture commit.
- **D-04:** Migration **retains the original bare keycode** so the badge can read e.g. "Was: F6, needs a modifier". This adds a persisted legacy-key field to the macro schema — **Reversibility:** costly — it becomes part of the versioned profile schema (MIGR-03) that migration must carry forever.

### Capture flow & rejection feedback (BIND-02/03/04)
- **D-05:** While modifiers are held during capture, the widget **live-echoes them** (e.g. `⌃⇧ + …` on macOS, `Ctrl + Shift + …` on Windows). Capture commits only when a non-modifier key arrives (BIND-03).
- **D-06:** A bare-key attempt is rejected with an **inline message under the widget; capture stays open** so the user can retry immediately. Wording explains why: a modifier is needed so normal typing isn't hijacked.
- **D-07:** **Any modifier counts**, including Shift-only (Shift+9 is BIND-02's own example). BIND-10 suppression prevents the typed character leaking when the trigger fires.
- **D-08:** **Escape cancels capture** and is not bindable on its own; Modifier+Escape remains bindable (current behavior, `src/App.tsx` ~711).

### Suppression policy (BIND-10/11)
- **D-09:** The triggering keystroke is swallowed **only when the macro actually fires**: binding matched AND engine on AND macro enabled AND target-app scoping passes. Otherwise the key passes through untouched (BIND-11).
- **D-10:** The **paired key-up** of a swallowed key-down is also swallowed, so no orphan key-up reaches the app. Requires tracking which keycodes were swallowed — **Reversibility:** costly — introduces cross-callback state in both the macOS tap and the Windows hook.
- **D-11:** **Auto-repeat** events for a held trigger are swallowed and fire **once** (first key-down toggles; repeats ignored).
- **D-12:** A trigger identical to the emergency-stop combo (Cmd/Ctrl+Shift+Q) is **rejected at bind time** with a clear message. The emergency stop stays the first branch in the tap/hook and is never suppressible or overridable (BIND-11).

### Exact-match semantics & conflicts (BIND-05/06)
- **D-13:** Matching is **exact on both platforms** over the four relevant modifier bits (Ctrl, Alt/Option, Shift, Cmd/Win), with event flags masked to those bits first. CapsLock, NumLock, Fn, and device-dependent bits are ignored so they cannot break matching. This replaces macOS's current subset match (`(flags.bits() & self.modifiers) == self.modifiers`, `observer.rs:51`) so Ctrl+F never fires on Ctrl+Shift+F.
- **D-14:** **Left and right modifiers are treated as the same.** Distinguishing them is deferred (BIND-F3, a documented platform ceiling).
- **D-15:** Two bindings **conflict iff same keycode + identical normalized modifier mask**. Because matching is exact, Ctrl+F and Ctrl+Shift+F do not conflict. **The conflict check must reuse the exact same normalizer/matcher as runtime** so the two cannot drift (BIND-06).
- **D-16:** On conflict: **reject with a message naming the existing macro; no override / reassign flow**. If a reassign flow already exists in the UI, the planner should flag it rather than silently keep or remove it. — **Reversibility:** reversible.

### Claude's Discretion
- Exact wording of the flag badge, first-launch notice, and rejection message (subject to D-01, D-02, D-06).
- Where the normalizer/matcher lives (a shared function callable from both platform modules and the StateActor conflict check) is a planning decision.
- Layout-aware label resolution (BIND-09, `UCKeyTranslate` / `ToUnicodeEx`), schema versioning, and migration-failure handling (MIGR-03/04) were **not discussed**. The researcher and planner should treat them per REQUIREMENTS.md and research flags. BIND-09 has no precedent in this codebase.

### Folded Todos
User chose to fold all three pending todos matched to this phase:
- **Windows hotkey binding limited to single letters** (major, `src-tauri/src/platform/windows/mod.rs`): only single letters bind on Windows; combos and non-letters (backtick, `<`) cannot. Overlaps BIND-01/02 directly. Root cause not yet reproduced; the fix is part of this phase's Windows work.
- **Unclear whether macro engine is on or off** (minor, `src/App.tsx`): needs a clearer, unambiguous indicator for the engine toggle (`engineActive`) and per-macro enabled state. Loosely related: the flagged/disabled migration state (D-01, D-03) also needs a visible cue. **Note: this is outside Phase 11's ROADMAP scope; planner should size it as a small UI task and keep it separable.**
- **Accessibility permission prompt shows on Windows** (minor, `src/App.tsx`, `src-tauri/src/ipc/mod.rs`): the macOS-only Accessibility gate appears on Windows. Unrelated to binding. **Note: this is outside Phase 11's ROADMAP scope; planner should keep it as its own small, separable task.**

</decisions>

<canonical_refs>
## Canonical References

**Downstream agents MUST read these before planning or implementing.**

### Requirements and roadmap
- `.planning/REQUIREMENTS.md` — BIND-01..11, MIGR-01..04 definitions; "Notes on Selected Trade-offs" (BIND-09 new platform API, BIND-10 policy change); Out of Scope table (`global-hotkey` adoption rejected because it would drop `LLKHF_INJECTED` filtering).
- `.planning/ROADMAP.md` — Phase 11 goal and success criteria.
- `.planning/PROJECT.md` — core value: a set-up macro must fire reliably.
- `.planning/research/` — v2.1 milestone research (stack and pitfalls for binding, suppression, layout resolution).

### Codebase maps
- `.planning/codebase/ARCHITECTURE.md`, `CONVENTIONS.md`, `CONCERNS.md`, `TESTING.md` — Intent-channel rules, `@safety-officer:` invariants, test conventions.

### Todos folded
- `.planning/todos/pending/2026-09-20-windows-hotkey-binding-limited-to-single-letters.md`
- `.planning/todos/pending/2026-09-20-unclear-whether-macro-engine-is-on-or-off.md`
- `.planning/todos/pending/2026-09-20-accessibility-permission-prompt-shows-on-windows.md`

</canonical_refs>

<code_context>
## Existing Code Insights

### Reusable Assets
- `src/App.tsx` key-capture (`keydown` capture listener ~711, `domKeycodeToNative(e.code)`, `computeModifiers`, `_keyCaptureListener`): the existing widget that D-05/D-06 extend.
- `localStorage` notice pattern (`automux.hotkey_global_notice_dismissed`, ~377/1083): reuse for D-02.
- `src-tauri/src/platform/macos/observer.rs` `HotkeyBinding::matches` (line ~50), `HOTKEY_BINDINGS`, `update_hotkey_bindings` / `add_hotkey_binding` / `remove_hotkey_bindings_for`.
- `src-tauri/src/platform/windows/mod.rs` `WindowsHotkeyBinding`, `build_mod_mask` (~470), `hook_callback` (~503, exact match at ~541), `LLKHF_INJECTED` guard.
- `src-tauri/src/state/mod.rs` `Intent::BindHotkey(Uuid, u16, u64, reply)`, `UnbindHotkey`, `ToggleMacroHotkey`, `build_hotkey_bindings_vec` (~374), and the conflict check inside the BindHotkey / set-trigger handlers.
- `src-tauri/src/persistence.rs` `ProfileManager` and its inline `#[cfg(test)]` module: home for migration tests (MIGR-03/04).

### Established Patterns
- **Divergence:** macOS matches as a modifier subset, Windows matches exactly; D-13 unifies both.
- Modifier bitmasks are platform-native (CGEventFlags on macOS, MOD_* on Windows), sent from the frontend as `trigger_modifiers` (UX-13). BIND-08 requires persisting the physical keycode plus a modifier bitmask, never a resolved character.
- The emergency stop is the first branch in the macOS tap callback and must fire before any configurable hotkey (`@safety-officer:` invariant).
- All mutations go through the `Intent` channel; only `StateActor::inject_input()` injects input. Static `OnceLock<Mutex<…>>` registries hold the hotkey tables in the platform modules.
- Type mirroring: Rust structs and TypeScript interfaces are kept in sync by hand; new persisted fields (legacy key, needs-trigger flag, schema version) must be mirrored.

### Integration Points
- Suppression (D-09..D-11) lives in the macOS CGEventTap callback and the Windows low-level keyboard hook, and needs a decision channel from the StateActor: whether the macro will fire (engine on, enabled, target scoping) is known to the StateActor, not the platform callbacks.
- Migration runs at profile load (`persistence.rs`) and at startup restoration (`lib.rs`), before bindings are registered.

</code_context>

<specifics>
## Specific Ideas

- Badge text example: "Was: F6, needs a modifier".
- Capture live-echo uses each platform's native convention (macOS `⌃⌥⇧⌘` glyphs unseparated; Windows plus-joined words), consistent with BIND-07.

</specifics>

<deferred>
## Deferred Ideas

- Left/right modifier distinction (BIND-F3).
- `Fn` + key bindings (BIND-F1).
- Live re-resolution of labels on keyboard layout switch (BIND-F2).
- Reassign-on-conflict flow (rejected in D-16; revisit only if users ask).

</deferred>

---

*Phase: 11-Precision Trigger Binding & Safe Migration*
*Context gathered: 2026-09-20*
