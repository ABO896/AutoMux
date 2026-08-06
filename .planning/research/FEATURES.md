# Feature Research: Precision Binding & Targeting (v2.1)

**Domain:** Desktop input-automation / hotkey-binding UX (auto-clicker & macro tool)
**Researched:** 2026-08-06
**Confidence:** MEDIUM — grounded in official docs/support pages for AutoHotkey, Keyboard Maestro, Hammerspoon, Karabiner-Elements, BetterTouchTool, Microsoft PowerToys, Apple Support, and Raycast, retrieved via web search rather than a curated documentation index; cross-checked across ≥2 independent tools per claim where possible (see Sources). No claim here is single-sourced from a forum post alone.

This research answers five concrete questions for AutoMux v2.1 by grounding them in how established, widely-used tools actually behave — not by surveying options in the abstract. Each subsection ends with a decisive recommendation, not a menu.

---

## (a) Modifier-Required Trigger Keys

### How established tools actually handle it

| Tool | Policy | Source |
|------|--------|--------|
| **Keyboard Maestro** | Hot Key trigger: *"Except for function keys, you must specify at least one modifier."* Modifier-only triggers are explicitly unsupported on the Hot Key trigger — Keyboard Maestro redirects users wanting bare-modifier triggers to a different trigger type (USB Device Key). | [Keyboard Maestro Wiki: trigger:Hot Key](https://wiki.keyboardmaestro.com/trigger/Hot_Key), confirmed on forum.keyboardmaestro.com |
| **Hammerspoon** | `hs.hotkey.bind(mods, key, ...)` — at least one modifier key is structurally required by the API signature. There is no code path for a bare-key global hotkey at all; it's not a runtime warning, it's not expressible. | Hammerspoon GitHub issue #2322, hammerspoon.org docs |
| **PowerToys Keyboard Manager** | UI-enforced: *"Shortcuts must begin with a modifier key (Ctrl, Shift, Alt, or Win) and end with a non-modifier action key."* The remap-a-shortcut UI will not let you commit a bare-key shortcut; max length 4 keys (5 for chords). | [Microsoft Learn: Keyboard Manager](https://learn.microsoft.com/en-us/windows/powertoys/keyboard-manager) |
| **AutoHotkey** | The exception that proves the rule: AHK *does* allow bare-key hotkeys/remaps (`F1::`, `a::b`), because its stated purpose is low-level system remapping, not "safe" app-scoped triggers. It ships explicit suppression controls (`$`, `~` prefixes, fire-on-release for prefix keys) precisely *because* bare keys are dangerous by default and it needs escape hatches. | autohotkey.com/docs/v2/Hotkeys.htm |
| **Karabiner-Elements** | Also allows bare-key remapping (it's a remapper, not a trigger-binding tool), but strongly recommends Complex Modifications (conditional profiles, per-app rules) once a bare key is repurposed, specifically to avoid it colliding with normal typing. | karabiner-elements.pqrs.org/docs |
| **Raycast** | Global commands require modifier+key by default. The one documented exception is a rebuilt hotkey recorder that allows **fn** (macOS) or **Win** (Windows) as a single-tap modifier-only hotkey — a deliberate, narrow carve-out for keys that produce no character on their own, not a general bare-key allowance. | [Raycast Manual: Settings](https://manual.raycast.com/settings), Raycast changelog v0.33 |

**Pattern:** Tools purpose-built as *general remappers* (AutoHotkey, Karabiner) allow bare keys because remapping keyboard input IS the product. Tools purpose-built as *trigger/launcher binding systems* (Keyboard Maestro, Hammerspoon, PowerToys, Raycast) require a modifier, because a bare-key trigger colliding with normal typing is considered a defect, not a feature. **AutoMux is squarely in the second category** — it fires macros while the user is doing normal work in other apps, which is exactly the Keyboard Maestro/PowerToys/Hammerspoon use case, not the AutoHotkey "I want to remap my keyboard" use case. The one universal exception across every tool surveyed is **function keys** — F1–F12 never collide with typing, so every tool (Keyboard Maestro explicitly, Raycast implicitly via fn) treats them as safe bare triggers.

### Migration: what real tools do when a saved binding becomes invalid

None of the surveyed tools document a case of "we changed the rules and your saved config became invalid" in exactly AutoMux's shape (introducing a new modifier requirement retroactively), because most of them enforced the modifier requirement from day one at the API/UI level — invalid bindings were never persisted in the first place (PowerToys' remap-a-shortcut UI physically blocks submission; Hammerspoon's API can't express it). Karabiner-Elements is the closest analog for "config becomes invalid after an upgrade": its own troubleshooting docs describe breaking changes causing configs to silently reset or manipulators to be dropped as **entries in a known troubleshooting page** — i.e., Karabiner does NOT silently auto-fix or auto-migrate; it documents the failure mode and expects the user to re-check their config, and post-4.x versions increasingly validate config on load and surface parse errors rather than guessing intent.

**Recommendation (decisive):** On profile load, detect any macro whose trigger lacks a modifier bit (excluding function keys, which stay exempt). For each one:
1. **Do not delete the macro or its actions/timing.** Only the trigger binding is invalid — the macro definition is still valid data.
2. **Force the macro into a disabled state** and mark it with a distinct, visible flag (e.g., a "Trigger needs a modifier" badge on the `MacroCard`), reusing the existing conflict-reassignment UI pattern from UX-11 rather than inventing a new one.
3. **Do not auto-prefix a modifier** (e.g., silently turning `a` into `Ctrl+a`). This changes user intent unpredictably and risks silently colliding with a different existing binding — worse than doing nothing.
4. **Do not grandfather the old bind.** That defeats the entire purpose of the change (the bare-key-hijacks-typing bug is exactly what shipped and exactly what a migration must not reintroduce).
5. Route the user through the existing key-capture widget to rebind, pre-filled with nothing (force an explicit new choice, don't pre-suggest a modifier).

This is a **one-time, load-time migration pass** — cheap, deterministic, and consistent with how AutoMux already surfaces "this binding needs your attention" (hotkey conflict detection, UX-11). It is the least destructive option that still fully closes the bug.

**Categorization:** TABLE STAKES (the modifier requirement itself — every purpose-built trigger tool in this category enforces it; AutoMux shipping without it is the currently-reported defect). Migration handling is TABLE STAKES too — it's not optional once the rule changes, since AutoMux has real saved profiles with legacy bare binds.
**Complexity:** LOW for the validation rule (a bitmask check at bind time + at load time); LOW–MEDIUM for the migration pass (touches profile load path in `persistence.rs` and needs a UI flag state, but no new architecture).
**Depends on:** existing `HOTKEY_BINDINGS` single registry, `KeyCaptureField.tsx`, JSON profile persistence, UX-11 conflict-reassignment UI pattern.

---

## (b) Key Suppression vs Pass-Through

### What established tools do

- **AutoHotkey** — suppress-by-default is the baseline behavior for any defined hotkey; the native key function is blocked from reaching the active window unless the `~` prefix is used to explicitly pass it through. The `$` prefix exists as a narrower control to stop the hotkey's own `Send` calls from re-triggering itself. **Default = suppress; pass-through is opt-in.** (autohotkey.com/docs/v2/Hotkeys.htm)
- **Keyboard Maestro** — explicitly documented: *"the system swallows the keystroke and executes the macro."* No pass-through option is offered for the Hot Key trigger; suppression is not configurable, it's definitional. (wiki.keyboardmaestro.com/trigger/Hot_Key)
- **Karabiner-Elements / Hammerspoon** — both operate as system-level event interceptors; a bound key's original signal is consumed unless the remap rule explicitly re-emits it.

**Platform mechanics — this is where the two OSes genuinely diverge, and it directly matters for AutoMux's existing architecture:**

- **macOS:** `CGEventTap` **can** swallow an event — return `nil`/no-op from the tap callback and the event never reaches the focused app. `NSEvent.addGlobalMonitorForEvents` **cannot** — it only receives copies of events already delivered to other apps; suppression is structurally impossible with it. AutoMux already uses `CGEventTap` (narrowed to 8 consumed event types, per PROJECT.md), so the capability to suppress is already architecturally present — this is a policy decision (which events to swallow), not a new capability to build. (Sources: developer.apple.com forum threads on `CGEventTapCreate` vs `NSEvent.addGlobalMonitorForEvents`; keepassxreboot/keepassxc issue #3393 documents exactly this migration for the same reason — needing suppression.)
- **Windows:** `RegisterHotKey` auto-suppresses but can't do conditional/per-app logic. A low-level keyboard hook (`WH_KEYBOARD_LL`) is required for conditional suppression — the hook callback must explicitly return a non-zero value to swallow the key; if it returns `CallNextHookEx`, the key passes through normally. AutoMux already uses `WH_KEYBOARD_LL` with injected-event filtering (per PROJECT.md), so — same as macOS — suppression capability already exists; it's a return-value decision at dispatch time, not new plumbing.

**Sane default:** Suppress the triggering keystroke from reaching the focused app when a hotkey fires. This is universal across every purpose-built trigger tool surveyed (AHK's suppress-by-default, Keyboard Maestro's unconfigurable swallow, Karabiner/Hammerspoon interception). The rationale is simple: if a bound key were *not* suppressed, every hotkey press would double as ordinary input to whatever app is focused — exactly the "hijacks typing" bug AutoMux is fixing in (a), just for modifier-key macros instead of bare-key macros. Since AutoMux now requires a modifier on every trigger, an unsuppressed `Ctrl+Shift+9` would still leak a literal `(` or a Ctrl-chord into the focused app — clearly wrong.

**Categorization:** TABLE STAKES. Suppression-by-default with no exposed toggle in v2.1 (AutoHotkey's `~` pass-through opt-in is a power-user feature none of AutoMux's closer analogs — Keyboard Maestro, PowerToys, Hammerspoon — expose at all; treat it as a DIFFERENTIATOR for a future milestone, not v2.1 scope).
**Complexity:** LOW on macOS (mask policy on existing `CGEventTap`), LOW–MEDIUM on Windows (return-value branch in the existing `WH_KEYBOARD_LL` hook, must be careful not to suppress the modifier-only chord if a *different* hotkey is also watching it — ties into conflict detection, UX-11).
**Depends on:** existing `CGEventTap` observer (macOS), existing `WH_KEYBOARD_LL` hook + injected-event filtering (Windows), the single `HOTKEY_BINDINGS` registry (need to know *before* deciding suppression whether the exact chord is a registered trigger).

---

## (c) Symbol/Punctuation and Combination Binding UX

### How established tools present bindings

- **macOS system convention (Apple Support, confirmed via Daring Fireball's documented modifier-order rule):** Modifier glyphs always render in the fixed order **⌃ (Control) → ⌥ (Option) → ⇧ (Shift) → ⌘ (Command)**, with Fn first if present. Glyph notation is written with **no separator** (`⌘C`, not `⌘-C`); word notation uses hyphens (`Command-C`). This is a strict, load-bearing convention across every macOS menu bar and System Settings pane.
- **BetterTouchTool** — records shortcuts live (press-to-capture, matching AutoMux's existing key-capture widget) and differentiates left/right modifier variants; supports `cmd`, `ctrl`, `shift`, `option`, `fn` combinations with per-app or global scope. (docs.folivora.ai)
- **PowerToys Keyboard Manager** — displays shortcuts in Windows word convention (`Ctrl+Shift+9`), consistent with Windows-wide UI language; enforces modifier-first, action-key-last ordering at the validation layer, not just display.
- **Windows word convention** generally: `Ctrl+Alt+Del`-style plus-joined words, no glyphs (Windows has no equivalent iconography to ⌘/⌥/⇧ in mainstream UI).

### The Shift+9 problem — what tools actually do

None of the surveyed tools display a **resolved character** (`(`) as the primary label for a modifier+digit binding. Keyboard Maestro, BetterTouchTool, and macOS System Settings all display the **physical key plus modifier** (`⇧9`, `Shift-9`), not the character it produces. This is not an aesthetic choice — it's a technical necessity documented independently by multiple sources: the physical key is what the OS actually reports (a keycode/scancode), while the resulting character is a layout-dependent *interpretation* of that keycode. A binding recorded as "the `(` key" is not portable across layouts or reliably re-derivable; a binding recorded as "physical key `9` + Shift" is unambiguous and layout-stable.

### Non-US layouts — the documented pitfall

This is a well-documented failure class, not a hypothetical: a 2026 open-source bug report (`getpaseo/paseo` issue #1007) describes shortcuts dispatching on **both** `KeyboardEvent.code` (physical position) and `KeyboardEvent.key` (layout-resolved character) simultaneously, causing two physically different keystrokes to fire the same action and the displayed binding to mismatch the one that actually fires. Independent guidance (tkainrad.dev, Michael Tsai/mjtsai.com) converges on the same fix: **bind and store the physical key** (`code`/virtual-keycode), **resolve the display label from the active layout at render time**, never store the resolved character as the canonical binding. Some layouts don't have a dedicated key for certain symbols at all (documented for square brackets on several non-US layouts), which is a hard constraint AutoMux's symbol-key work in this milestone must be aware of when validating "is this a legal trigger" — the answer is layout-dependent for symbol keys, layout-independent for digit/letter/function keys.

### Recommendation (decisive)

1. **Store the canonical binding as physical key code (macOS: `CGEvent` virtual keycode; Windows: virtual-key code) + modifier bitmask** — never store the resolved character. This is what AutoMux's underlying injection already uses (per the existing `keymap.ts` / platform key-mapping layer), so this is a display-layer decision, not a data-model change.
2. **Display the physical key + modifier as the primary label, in each platform's native convention** — macOS: glyph order `⌃⌥⇧⌘` + key, no separators (`⇧9`); Windows: word form, plus-joined (`Shift+9`). This matches every tool surveyed and matches AutoMux's existing platform-specific UI split (Apple-inspired macOS UI vs modern Windows UI already shipped in v2.0).
3. **Show the resolved character as a secondary annotation when it differs from the key's face value under the current layout** — e.g., `⇧9 →  (` — so users can visually confirm what they're binding without doing layout math themselves. This is the one UX refinement none of the surveyed tools do particularly well (most just show the physical-key label and expect the user to know their own layout), and it's a legitimate differentiator given AutoMux's target user (gamers/power users who may not think of "the 9 key" and "the ( key" as the same physical object).
4. **Table stakes:** correct physical-key binding + correct platform-native label rendering. **Nice-to-have (not v2.1-blocking):** re-resolving the secondary character annotation live if the user changes OS keyboard layout while AutoMux is running — worth flagging to the roadmapper as a possible follow-up, not a v2.1 requirement, since v2.1's stated scope is fixing the *forward-map gap* (macOS) and *OEM key absence* (Windows) for symbol keys, not full runtime layout-switch tracking.

**Categorization:** TABLE STAKES (physical-key storage + platform-native display, non-US layout correctness for the keys AutoMux already claims to support). DIFFERENTIATOR (resolved-character secondary annotation).
**Complexity:** MEDIUM — requires extending the existing keymap layer to carry a display-label resolver, and (for the secondary annotation) querying the active keyboard layout, which is a new platform call on both OSes (not currently done, since v2.0 never mapped symbols).
**Depends on:** existing `KeyCaptureField.tsx`, existing platform keymap layer, the symbol/punctuation forward-map work called out as this milestone's own scope gap.

---

## (d) Application/Process Picker

### How established tools present it

- **BetterTouchTool** (docs.folivora.ai/docs/configuration/global-vs-app-specific/): app-scoping picker offers **both** modes — add from currently running apps, or drag/browse from the filesystem (all-installed) — presented as a sidebar list with app icon + display name, not a raw executable/process string. The picker is explicitly a *separate, standing list* the user builds up over time (add once, reuse across many triggers), not a fresh enumeration dialog every time.
- **Common pattern across icon-based pickers** (BetterTouchTool, Alfred, Raycast-style app pickers, and the general convention documented across macOS/Windows app-choosers): icon + human-readable display name is the table-stakes presentation; the underlying process/bundle identifier is hidden unless the user needs to debug something. AutoMux already made this exact decision in v1.0 (UX-02/03 "Process picker instead of text input" specifically because "users have no reliable way to know the exact process name string" — PROJECT.md Key Decisions).

### AutoMux's specific, already-diagnosed complaints

Per PROJECT.md, two picker defects are explicitly named as this milestone's targets:
1. **Stuck "Loading" on first open** — this is a *state/lifecycle* bug (the picker is likely blocking on process enumeration before rendering anything, with no loading→populated transition guaranteed on first mount), not a missing-feature gap. Comparable tools avoid this by enumerating running processes asynchronously and rendering a skeleton/empty state immediately, then populating incrementally — never blocking first paint on the enumeration call completing.
2. **Clicking the lower half of a row selects the row below it** — this is a **hit-testing/DOM bug**, not a UX-pattern gap. PROJECT.md's Key Decisions log already links this to "a second distinct picker defect (stale `<option>` DOM node reuse)" fixed post-v2.0-close on 2026-08-04 — i.e., this is a known class of defect (SolidJS list reuse/keying issue against a live-updating process list), and the row-selects-wrong-target symptom is consistent with list virtualization/reuse without stable per-row keys, or with click targets not matching visual row boundaries after a re-render shifted row content underneath a still-registered click handler.

Both are correctness bugs in an already-decided UX approach (icon + display name, running-process picker), not missing table-stakes features. The "what makes a picker feel correct" bar established tools set is: **immediate visual feedback (no stuck loading state), stable click targets that match what's visually under the cursor, icon + display name (not raw process name) by default, and a way to refresh without reopening the dialog.**

**Categorization:** TABLE STAKES — fixing both defects is table stakes (the picker as a *concept* is already validated/shipped; these are regressions/bugs against an established bar, not new feature scope). A manual refresh affordance (if not already present) is TABLE STAKES for a running-process picker specifically, since the running-process list is stale the moment it's drawn and users will expect to re-scan without closing/reopening. Search/filter-by-name is a DIFFERENTIATOR (valuable once a user has many running processes, but not a defect if absent — none of the surveyed tools treat it as mandatory for a *running-processes-only* picker, only for all-installed-apps pickers with much longer lists).
**Complexity:** LOW–MEDIUM for the two named bugs (lifecycle/state fix + stable-key list rendering fix — both are within the existing `App.tsx`/extracted component structure, no new architecture). LOW for a manual refresh button if not already present.
**Depends on:** existing NSWorkspace/EnumProcesses enumeration (UX-02/03), the 2026-08-04 stale-`<option>`-node fix (this milestone's row-selection bug is very likely the same underlying class of defect resurfacing or incompletely fixed).

---

## (e) App Settings Page

### Table stakes for a small desktop utility

Cross-referencing the surveyed tools (BetterTouchTool, PowerToys, mainstream auto-clickers — murgee.com, AG Auto Clicker, OP Auto Clicker per direct product documentation) plus general Windows/macOS utility conventions, a settings page for a tool in AutoMux's category typically includes:

| Setting | Table stakes? | Precedent |
|---|---|---|
| Start on login / launch at startup | TABLE STAKES | AG Auto Clicker documents this explicitly; BetterTouchTool, PowerToys, and virtually every macOS menu-bar utility offer it — users expect a background automation tool to persist across reboots without manual relaunch. |
| Minimize to tray / dock-hide | TABLE STAKES | Documented across multiple auto-clicker products (murgee.com, AG Auto Clicker) as a standard option — the tool runs in the background while the user works elsewhere, so it needs to get out of the way without fully quitting (which would drop all active macros/hotkeys). |
| Configurable panic/emergency-stop key | DIFFERENTIATOR for AutoMux specifically, but TABLE STAKES for the category generally | Mainstream auto-clickers document assignable stop hotkeys (default F6-style, user-reconfigurable) as standard. AutoMux currently **hardcodes** Cmd/Ctrl+Shift+Q (per PROJECT.md) — every comparable tool surveyed lets the user pick their own panic key. This is a legitimate gap to flag to the roadmapper, though it's not named in this milestone's explicit target-feature list, so treat it as a candidate for the Settings page rather than a hard requirement — see Anti-Feature note below on why *making it configurable carelessly* is a risk. |
| Global enable/disable (kill switch for all macros) | TABLE STAKES | Distinct from per-macro enable/disable (already shipped, UX-existing) — a single top-level toggle to suspend all input injection without deleting/disabling every macro individually is standard across automation tools and is the natural settings-page complement to the hardcoded panic key. |
| Confirm-before-destructive-action (e.g., delete macro/profile) | TABLE STAKES | Standard across desktop utilities generally; not unique to this category, but its absence is a known usability complaint pattern. Worth checking against AutoMux's existing delete flow (UX-08, shipped v2.0 Phase 10) — if delete is currently a single click with no confirm, this is a gap. |
| Self-exclusion (AutoMux cannot target itself) | TABLE STAKES for AutoMux, and it IS the established pattern once you look at the underlying problem class | See below — this is not a common named setting in the surveyed general-purpose automation tools, but the *underlying safety problem it solves* (an automation tool acting on its own state and re-triggering itself) is a well-documented class in the RPA/automation space generally (Power Automate's trigger-condition and "exclude self-authored changes" patterns exist specifically to prevent this). AutoMux's version of the problem is narrower and simpler: exclude AutoMux's own process/window from the process-picker's target list entirely, which is a structural fix (filter one entry out of an enumeration), not a runtime loop-detection system. |

### Self-exclusion specifically

None of the keyboard/hotkey tools surveyed (Karabiner, Hammerspoon, BetterTouchTool, Keyboard Maestro) need this exact setting, because none of them support "scope this action to only fire when app X is focused" where X could be the automation tool's own window in a way that causes runaway self-triggering — that's a specific consequence of AutoMux's process-targeting feature (a macro CAN be scoped to a specific running app) combined with AutoMux itself appearing in its own running-process picker. The closer analog is general RPA/automation self-trigger-loop prevention (Power Automate, Excel macro `EnableEvents=False` pattern), where the universal fix is: **the automation system must never be able to select itself as a valid target for automation actions it will itself execute.** For AutoMux, the correct implementation is the simplest one in that family: filter AutoMux's own process/bundle identifier (`com.alvaro.automux`) out of the process picker's enumeration, so it is structurally impossible to select as a scoped target — not a runtime check that fires and blocks after the fact.

**Categorization:** TABLE STAKES: self-exclusion (as scoped for this milestone — filter own process from the picker), start-on-login, minimize-to-tray, global enable/disable. DIFFERENTIATOR: user-configurable panic key (currently hardcoded; flagged as a gap but not in this milestone's explicit scope per PROJECT.md's target list — the roadmapper should decide whether to fold it in or defer). ANTI-FEATURE risk: making the panic key *itself* freely reconfigurable to any single key without the same modifier-required + suppression rules from (a)/(b) would reintroduce the exact hijacking bug this milestone fixes for macro triggers — if panic-key configurability is added, it must obey the same modifier-required rule, or better, stay hardcoded until that's true.
**Complexity:** LOW for self-exclusion (a filter predicate on the existing process enumeration), LOW for start-on-login (Tauri has built-in autostart plugin support) and minimize-to-tray (Tauri tray API), MEDIUM for a fully reconfigurable panic key (touches the same suppression/registry machinery as (a) and (b), and must never allow it to end up unbound, since the panic key is the app's fail-safe).
**Depends on:** process picker (UX-02/03, this milestone's picker fixes), app identifier `com.alvaro.automux`, the modifier-required trigger rule from (a) if panic-key configurability is added.

---

## Feature Landscape Summary

### Table Stakes (Users Expect These)

| Feature | Why Expected | Complexity | Notes |
|---------|--------------|------------|-------|
| Modifier-required macro triggers (bare-key binds rejected) | Every purpose-built trigger tool (Keyboard Maestro, Hammerspoon, PowerToys) enforces this; bare keys colliding with typing is a defect, not a feature, in this tool category | LOW | Function keys stay exempt, matching Keyboard Maestro's own carve-out |
| Load-time migration of legacy bare-key binds (disable + flag, not auto-fix or grandfather) | AutoMux has real saved profiles with the old bare-key behavior; silently breaking or silently "fixing" them both fail the user | LOW–MEDIUM | Reuses UX-11 conflict-reassignment UI pattern |
| Suppress triggering keystroke from reaching focused app (no pass-through in v2.1) | Universal default across AutoHotkey, Keyboard Maestro, Karabiner, Hammerspoon | LOW (macOS) / LOW–MEDIUM (Windows) | Capability already exists in `CGEventTap` and `WH_KEYBOARD_LL`; this is a policy decision |
| Physical-key-based binding storage + platform-native display label (⌘/⌥/⇧/⌃ glyphs on macOS, `Ctrl+Shift+9` words on Windows) | Matches macOS system convention and Windows convention exactly; avoids the documented non-US-layout mismatch bug class | MEDIUM | Extends existing keymap layer with a display resolver |
| Process picker: no stuck "Loading" state, correct row-click hit-testing, manual refresh | Established as the correctness bar by every icon+name picker surveyed; these are regression fixes against AutoMux's own already-validated UX-02/03 pattern | LOW–MEDIUM | Likely same defect class as the 2026-08-04 stale-`<option>` fix |
| Self-exclusion: AutoMux cannot be selected as a macro target | Structural fix to a real runaway-self-trigger risk; matches the general RPA "can't automate yourself" safety pattern | LOW | Filter one entry out of the existing process enumeration |
| Start on login, minimize to tray, global enable/disable, confirm-before-destructive-action | Standard settings-page contents across BetterTouchTool, PowerToys, and mainstream auto-clickers | LOW each | Tauri has built-in plugin support for autostart + tray |

### Differentiators (Competitive Advantage)

| Feature | Value Proposition | Complexity | Notes |
|---------|-------------------|------------|-------|
| Resolved-character secondary annotation on symbol binds (e.g., "⇧9 → (") | No surveyed tool does this well; genuinely helps AutoMux's target users (gamers/power users) who don't naturally think in "physical key" terms | MEDIUM | Requires an active-layout query on both platforms, not currently done |
| User-configurable panic/emergency-stop key | Every mainstream auto-clicker offers this; AutoMux currently hardcodes it | MEDIUM | Must obey the same modifier-required + suppression rules as macro triggers, or it reintroduces the exact bug being fixed |
| Live layout-switch re-resolution of binding labels | Handles the edge case of switching OS keyboard layout while AutoMux is running | MEDIUM–HIGH | Explicitly out of this milestone's stated scope; flag as a future candidate only |

### Anti-Features (Commonly Requested, Often Problematic)

| Feature | Why Requested | Why Problematic | Alternative |
|---------|---------------|------------------|-------------|
| Auto-prefixing a modifier onto legacy bare-key binds during migration | Feels "helpful" — preserves the user's macro without requiring action | Silently changes user intent and can silently collide with an existing binding, worse than surfacing the problem explicitly | Disable + flag for explicit rebind (see (a) recommendation) |
| Freely reconfigurable panic key with no modifier requirement | Users want full control over their emergency-stop binding | Reintroduces the exact bare-key-hijacks-typing bug this milestone exists to fix, but for the app's own fail-safe — worst possible place for that bug to resurface | Apply the same modifier-required + suppression rules to the panic key as to macro triggers, or keep it hardcoded until that's built |
| Storing the resolved character as the canonical binding (e.g., binding literally stores "(") | Simpler to display, "just show what the user pressed" | Breaks the moment the OS keyboard layout differs from the layout that was active when the bind was recorded — documented, real bug class (paseo #1007) | Store physical key code + modifier bitmask; resolve display label at render time |
| Runtime self-trigger loop detection (watch for AutoMux's own actions and suppress re-firing) | Looks like the "thorough" RPA-grade solution used by Power Automate-style tools | Massive overkill for AutoMux's actual failure mode, which is fully preventable structurally (AutoMux's own window just can't be a valid picker entry) — adds runtime complexity and new failure modes for no benefit here | Filter AutoMux's own process out of the picker enumeration (structural, not runtime-detected) |

## Feature Dependencies

```
Modifier-required trigger validation (a)
    └──requires──> existing HOTKEY_BINDINGS registry
    └──requires──> existing KeyCaptureField.tsx

Load-time bare-key migration (a)
    └──requires──> Modifier-required trigger validation
    └──requires──> existing JSON profile persistence
    └──enhances──> UX-11 conflict-reassignment UI (reused, not duplicated)

Key suppression policy (b)
    └──requires──> existing CGEventTap (macOS) / WH_KEYBOARD_LL (Windows)
    └──enhances──> Modifier-required trigger validation (suppression must know the exact registered chord)

Physical-key binding + display resolver (c)
    └──requires──> existing platform keymap layer
    └──requires──> this milestone's symbol/punctuation forward-map work (macOS gap, Windows OEM-key gap)
    └──enables──> Resolved-character secondary annotation (differentiator)

Process picker fixes (d)
    └──requires──> existing NSWorkspace/EnumProcesses enumeration (UX-02/03)
    └──relates-to──> 2026-08-04 stale-<option>-node fix (same defect class)

Self-exclusion (e)
    └──requires──> Process picker fixes (d) — filters the same enumeration
    └──requires──> app identifier com.alvaro.automux

Settings page (e)
    └──requires──> Self-exclusion (first setting)
    └──enables──> future configurable panic key (differentiator, requires (a) rules)
```

### Dependency Notes

- **Migration (a) requires Modifier-required trigger validation:** the migration pass is literally "detect what the new validation rule would reject in already-saved data" — the validation logic must exist first, then get applied retroactively at load time.
- **Suppression (b) enhances Modifier-required trigger validation (a):** suppression should only fire for chords that are actually registered triggers — a modifier+key combo the user is typing normally but hasn't bound to anything should never be swallowed. This means the suppression decision needs a registry lookup, not a blanket "suppress everything with a modifier" rule.
- **Physical-key display (c) requires this milestone's symbol/punctuation forward-map work:** you cannot correctly display "⇧9 → (" if the underlying platform layer doesn't yet map the OEM/symbol key to a keycode at all — this is exactly the "macOS forward-map gap; Windows OEM keys absent entirely" gap named in PROJECT.md's target features.
- **Self-exclusion (e) requires Process picker fixes (d):** self-exclusion is implemented as a filter on the same process enumeration the picker fixes touch — sequencing these in the same phase, or self-exclusion immediately after, avoids re-touching that code path twice.

## MVP Definition (v2.1 scope, per PROJECT.md target features)

### Launch With (v2.1)

- [ ] Symbol/punctuation keys bindable on both platforms (macOS forward-map gap, Windows OEM keys) — stated milestone scope
- [ ] Modifier combinations work end-to-end, including the Windows premature-commit defect — stated milestone scope
- [ ] Modifier-required trigger validation + load-time migration of legacy bare binds — stated milestone scope, this research's (a)
- [ ] Key suppression on trigger fire (no pass-through) — implied requirement of (a)/(b), not explicitly named but necessary for the modifier requirement to actually solve the hijacking problem
- [ ] Physical-key-based binding storage + platform-native display labels — necessary to correctly implement symbol/combo binding at all (c)
- [ ] Process picker: fix stuck "Loading", fix row-click hit-testing — stated milestone scope
- [ ] Settings page with self-exclusion as first setting — stated milestone scope

### Add After Validation (v2.1.x or v2.2)

- [ ] Resolved-character secondary annotation on symbol binds — nice-to-have refinement of (c), not blocking
- [ ] User-configurable panic key — real gap identified in (e), but not in this milestone's explicit target list; add once modifier-required rules are proven solid
- [ ] Search/filter in process picker — valuable once a user has many running processes, not a defect today

### Future Consideration (v3+)

- [ ] Live layout-switch re-resolution of binding labels — explicitly out of scope per PROJECT.md (Fn-key and other deep native-capture work is already deferred for similar reasons)
- [ ] Configurable key pass-through (AutoHotkey-style `~` opt-in) — power-user feature with no precedent in AutoMux's closer analogs (Keyboard Maestro, PowerToys, Hammerspoon all lack it too)

## Sources

- [AutoHotkey v2 Hotkeys documentation](https://www.autohotkey.com/docs/v2/Hotkeys.htm) — suppression defaults, `$`/`~` prefixes, fire-on-release for prefix keys
- [AutoHotkey v1 Remapping documentation](https://www.autohotkey.com/docs/v1/misc/Remap.htm) — bare-key remap syntax
- [Keyboard Maestro Wiki: trigger:Hot Key](https://wiki.keyboardmaestro.com/trigger/Hot_Key) — modifier-required policy, function-key exemption
- [Keyboard Maestro Discourse: modifier-only hot keys](https://forum.keyboardmaestro.com/t/how-can-i-use-just-modifier-keys-as-hot-key-triggers/35641)
- Hammerspoon GitHub issue #2322 (`hs.hotkey.bind` modifier requirement) and hammerspoon.org docs
- [Karabiner-Elements: Features](https://karabiner-elements.pqrs.org/docs/getting-started/features/), [Simple Modifications](https://karabiner-elements.pqrs.org/docs/manual/configuration/configure-simple-modifications/), [Breaking changes](https://karabiner-elements.pqrs.org/docs/help/troubleshooting/breaking-changes/)
- [BetterTouchTool: Keyboard Shortcut Triggers](https://docs.folivora.ai/docs/201_keyboard_shortcuts.html), [Global and App Specific Triggers](https://docs.folivora.ai/docs/configuration/global-vs-app-specific/)
- [Microsoft Learn: PowerToys Keyboard Manager](https://learn.microsoft.com/en-us/windows/powertoys/keyboard-manager) — modifier-first/action-key-last enforcement, chord length limits
- [Apple Support: Mac keyboard shortcuts](https://support.apple.com/en-us/102650), [What are those symbols shown in menus on Mac?](https://support.apple.com/guide/mac-help/what-are-those-symbols-shown-in-menus-cpmh0011/mac)
- [Daring Fireball: Modifier Key Order for Keyboard Shortcuts](https://daringfireball.net/2026/03/modifier_key_order_for_keyboard_shortcuts)
- [Raycast Manual: Settings](https://manual.raycast.com/settings), [Raycast changelog v0.33](https://www.raycast.com/changelog/windows/0-33) — fn/Win single-tap modifier exception
- `getpaseo/paseo` GitHub issue #1007 — documented `code` vs `key` layout-mismatch bug in shortcut dispatch
- [tkainrad.dev: Why Keyboard Shortcuts don't work on non-US keyboard layouts](https://tkainrad.dev/posts/why-keyboard-shortcuts-dont-work-on-non-us-keyboard-layouts-and-how-to-fix-it/)
- [Michael Tsai: Keyboard Shortcuts and non-US Layouts](https://mjtsai.com/blog/2021/04/09/keyboard-shortcuts-and-non-us-layouts/)
- Apple Developer Forums threads on `CGEventTapCreate` vs `NSEvent.addGlobalMonitorForEvents` suppression capability; `keepassxreboot/keepassxc` GitHub issue #3393 (real-world migration for the same suppression need)
- AutoHotkey Community: [Understanding SendInput and keyboard hooks](https://www.autohotkey.com/boards/viewtopic.php?style=23&f=96&t=127074) — `RegisterHotKey` vs low-level hook tradeoffs
- Mainstream auto-clicker product docs: murgee.com/auto-clicker, agautoclicker.com, opautoclick.com — start-on-login, minimize-to-tray, configurable panic-key conventions
- Power Automate self-trigger-loop prevention patterns (Microsoft/community docs) — general RPA analog for AutoMux's self-exclusion problem
- `/Users/alvaro/AutoClicker/.planning/PROJECT.md` — AutoMux's existing shipped features, architecture, and this milestone's explicit target scope

---
*Feature research for: desktop input-automation / hotkey-binding UX*
*Researched: 2026-08-06*
