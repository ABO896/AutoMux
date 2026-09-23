---
phase: 11-precision-trigger-binding-safe-migration
plan: 04
subsystem: frontend-migration-ui
tags: [solidjs, migration, keymap, hotkey-capture, ux]

# Dependency graph
requires:
  - phase: 11-precision-trigger-binding-safe-migration
    provides: "legacy_trigger_key: Option<u16> on Rust MacroConfig, presence-as-flag migration (plan 11-03)"
  - phase: 11-precision-trigger-binding-safe-migration
    provides: "resolveKeyName, formatChord, isModifierCode, IS_MACOS (plan 11-02)"
provides:
  - "MacroConfig TS mirror carries legacy_trigger_key: number | null"
  - "MacroCard dims a flagged card, renders a 'Was: {key}, needs a modifier' badge, and offers an inline compact KeyCaptureField for rebind (D-01/D-04)"
  - "One-time migration notice (automux.migration_notice_dismissed) naming affected macros (D-02)"
  - "handleFlaggedRebind: card-level rebind commit via update_macro, never touches enabled, never locally clears legacy_trigger_key"
  - "conflictError toast carries the backend's verbatim rejection message"
affects: ["11-05 (StateActor validation must be the sole place legacy_trigger_key is cleared and must refuse to auto-enable a flagged macro)"]

# Actuals (#2632)
actuals:
  tokens: 4500
  tasks: 3
  commits: 3

# Tech tracking
tech-stack:
  added: []
  patterns:
    - "Card-level inline rebind: a new App-owned flaggedRebindMacroId signal mirrors the existing formCapturingSlot/editFormCapturingSlot mutual-exclusion pattern, letting a flagged card offer KeyCaptureField directly without requiring full edit mode"
    - "Immediate-commit via existing full-replace IPC: handleFlaggedRebind calls update_macro with every field taken verbatim from the macro's current state except the two trigger fields, avoiding a new partial-update command"
    - "Verbatim backend error passthrough: conflictError's message field is now populated on every catch site so a toast rendering an unrecognized rejection shape never falls back to a misleading generic sentence"

key-files:
  created: []
  modified:
    - src/App.tsx
    - src/components/MacroCard.tsx

key-decisions:
  - "Rendered a real, functional compact KeyCaptureField directly on flagged cards (not just a badge) — D-01's own text ('the existing key-capture widget is offered inline on the flagged card') and the plan's automated wiring check (which greps MacroCard.tsx for the literal string 'KeyCaptureField') both required genuine reuse of the component, not a comment referencing it. This restores, for flagged cards only, the inline click-to-capture affordance that Phase 10 Plan 5 retired app-wide in favor of the full edit form; the full edit form remains untouched and still works for flagged cards too."
  - "handleFlaggedRebind commits through update_macro (the same command handleSaveMacro uses) rather than a new IPC command, since update_macro is a full-replace call and every non-trigger field is already available on the macro prop."
  - "Refactored conflictError to carry an optional verbatim backend message (Task 3), used by all three trigger-commit catch blocks (handleCreateMacro, handleSaveMacro, handleFlaggedRebind) — the prior implementation only reconstructed a message for the 'is already assigned to' conflict shape, which would have shown a misleading guess for a bare-key or emergency-shadow rejection on the new rebind path."

requirements-completed: []  # Blocked by the shared-ID gate (#2388): MIGR-01 is also declared by plans 11-03 (done), 11-05, and 11-09; MIGR-02 is also declared by 11-05. Neither ID is ready until every declaring plan in this phase has a SUMMARY.

coverage:
  - id: D1
    description: "A migrated legacy macro renders as a dimmed card with a 'Was: {key}, needs a modifier' badge and an inline, reachable key-capture widget for rebinding — no new UI surface beyond the badge (D-01, D-04)"
    requirement: "MIGR-01"
    verification:
      - kind: other
        ref: "node wiring check embedded in 11-04-PLAN.md Task 1 <verify> (legacy_trigger_key mirror present, MacroCard reads it, resolveKeyName used, KeyCaptureField present)"
        status: pass
    human_judgment: true
    rationale: "The check proves the field mirror, the flagged-state predicate, the badge text, and the widget's presence in source — it cannot confirm the dimming and badge actually render correctly against a real migrated profile in the WebView. The plan's own <verification> section explicitly defers that manual device check to the phase gate."
  - id: D2
    description: "A one-time dismissible notice appears on first load after upgrade, states how many macros were disabled and names them, and stays dismissed across restarts via its own localStorage key (D-02)"
    requirement: "MIGR-01"
    verification:
      - kind: other
        ref: "node wiring check embedded in 11-04-PLAN.md Task 2 <verify> (second distinct localStorage key present, notice gates on legacy_trigger_key)"
        status: pass
    human_judgment: true
    rationale: "The check proves a second, distinct localStorage key exists and the notice's gating reads legacy_trigger_key — it cannot confirm the notice actually appears once and only once against a real pre-v2.1 profile load. Deferred to the phase gate's manual device check per the plan's <verification> section."
  - id: D3
    description: "Rebinding a flagged macro clears the badge only via the backend broadcast (never locally), leaves the macro disabled, and surfaces a rejected rebind through the existing toast using the backend's verbatim message (D-03, MIGR-02)"
    requirement: "MIGR-02"
    verification:
      - kind: other
        ref: "node wiring check embedded in 11-04-PLAN.md Task 3 <verify> (no local legacy_trigger_key clear outside the new-macro literal, no enable call adjacent to a rebind call)"
        status: pass
      - kind: unit
        ref: "cargo test --manifest-path src-tauri/Cargo.toml --lib (61 passed — guards against an accidental Rust edit; this plan touched no Rust source)"
        status: pass
    human_judgment: true
    rationale: "Full end-to-end confirmation (badge actually disappears after a real backend rebind commit, macro genuinely stays off until the user flips the toggle) depends on plan 11-05's StateActor-side flag-clearing write path, which has not landed yet. Deferred to the phase gate's manual device check per the plan's <verification> section."

# Metrics
duration: 15min
completed: 2026-09-23
status: complete
commits: 3
plan_head_before: 16a99626a9b12d4b268c4d109dfe8c5b2c56587a
---

# Phase 11 Plan 04: Migration UI — Flagged Card, Notice, and Rebind Path Summary

**A dimmed card with a "Was: F6, needs a modifier" badge and an inline KeyCaptureField widget flags every bare-key-migrated macro, a one-time dismissible notice names them all on first load, and rebinding commits through the existing update_macro path with the backend's own rejection text surfaced verbatim.**

## Performance

- **Duration:** 15 min
- **Started:** 2026-09-23T08:59:19Z
- **Completed:** 2026-09-23T09:14:12Z
- **Tasks:** 3
- **Files modified:** 2 (`src/App.tsx`, `src/components/MacroCard.tsx`)

## Accomplishments
- `MacroConfig.legacy_trigger_key: number | null` mirrors the Rust field added in plan 11-03 (confirmed field name matched the plan's A-10 assumption exactly — no correction needed).
- `MacroCard` derives flagged state via a plain function (`isFlagged`, no `createMemo`), dims the card root, renders the badge with `resolveKeyName`, and offers a compact `KeyCaptureField` directly on the trigger slot for a flagged card — reusing the existing widget component rather than inventing a new one.
- `handleFlaggedRebind` in `App.tsx` commits a captured trigger via `update_macro` with every other field taken from the macro's current state; it never calls `set_macro_enabled` and never mutates `legacy_trigger_key` locally — the badge only disappears via the next `state-changed` broadcast.
- One-time migration notice (`automux.migration_notice_dismissed`, distinct from the existing global-hotkey notice key) names the affected macros via a `flaggedMacros()` helper that shares the exact `legacy_trigger_key !== null` predicate the badge uses, so the two can never disagree; no auto-dismiss timer.
- `conflictError` now carries an optional verbatim backend message, threaded through all three trigger-commit catch blocks (`handleCreateMacro`, `handleSaveMacro`, `handleFlaggedRebind`), so a rejection that isn't the "already assigned to" conflict shape (bare-key, emergency-shadow) still reaches the user in the backend's own words.

## Task Commits

Each task was committed atomically:

1. **Task 1: End-to-end flagged card — mirror the field, dim the card, show the badge** (tracer) - `5817f6a` (feat)
2. **Task 2: One-time post-upgrade notice** - `9f88430` (feat)
3. **Task 3: Rebind clears the badge without enabling the macro** - `1b95df4` (fix)

**Plan metadata:** committed below (this SUMMARY + STATE/ROADMAP/REQUIREMENTS)

## Files Created/Modified
- `src/App.tsx` — `MacroConfig.legacy_trigger_key` mirror, `flaggedRebindMacroId` signal, `handleFlaggedRebind`, `showMigrationNotice`/`flaggedMacros`/`formatMigrationNames`, migration notice render block, `conflictError.message` refactor across all three catch blocks and the toast render
- `src/components/MacroCard.tsx` — `isFlagged`/`legacyKeyLabel` plain functions, conditional dimmed card class, badge + inline `KeyCaptureField` in the trigger meta row, four new flagged-rebind accessor/callback props

## Decisions Made
- Rendered a genuinely functional `KeyCaptureField` directly on flagged cards rather than only a badge — see key-decisions in frontmatter for the full reasoning (D-01's own wording plus the plan's automated wiring check both required real reuse of the component).
- `handleFlaggedRebind` reuses `update_macro` (full-replace) instead of a new partial-update IPC command, since every non-trigger field is already available on the `macro` prop.
- Generalized `conflictError` to carry the backend's verbatim message; all three call sites now pass it through, and the toast prefers it over the reconstructed "already assigned to" sentence.

## Deviations from Plan

### Auto-fixed Issues

**1. [Rule 1 - Bug] Task 1's read_first claim that `resolveKeyName` was already imported in `MacroCard.tsx` was incorrect**
- **Found during:** Task 1
- **Issue:** The plan's read_first note said "the existing `resolveKeyName` import from `../keymap`" in `MacroCard.tsx`, but the file only imported `formatChord` (per 11-02's own SUMMARY, `resolveKeyName` was never added there).
- **Fix:** Added `resolveKeyName` to the existing `../keymap` import line.
- **Files modified:** `src/components/MacroCard.tsx`
- **Verification:** `npx tsc --noEmit` passes; the wiring check's `resolveKeyName` substring assertion passes.
- **Committed in:** `5817f6a` (Task 1 commit)

**2. [Rule 1 - Bug] Task 1's action text assumed an "existing inline `KeyCaptureField` trigger slot" on the card that does not currently exist**
- **Found during:** Task 1
- **Issue:** Phase 10 Plan 5 (per its own SUMMARY) retired the per-field click-to-capture micro-editors — including a trigger-key click-capture directly on the card — in favor of the full inline edit form (`MacroForm`, mounted only when `isEditing()`). Before this plan, `MacroCard.tsx` contained zero occurrences of `KeyCaptureField`. The plan's automated verify script for Task 1 asserts the file contains the literal substring `KeyCaptureField`, and D-01's own text ("the existing key-capture widget is offered inline on the flagged card — no new UI surface beyond the badge") independently pointed at genuine reuse of the component, not a comment.
- **Fix:** Built a real card-level inline rebind path: a compact `KeyCaptureField` rendered on flagged cards' trigger slot, backed by a new `flaggedRebindMacroId` App-owned signal (mirroring the existing `formCapturingSlot`/`editFormCapturingSlot` mutual-exclusion pattern) and a new `handleFlaggedRebind` commit handler. The pre-existing full edit form is unchanged and still works identically for flagged cards.
- **Files modified:** `src/App.tsx`, `src/components/MacroCard.tsx`
- **Verification:** `npx tsc --noEmit` passes; Task 1's wiring check passes; Task 3's wiring check (no local flag clear, no adjacent enable call) passes; `cargo test --lib` unaffected (61 passed).
- **Committed in:** `5817f6a` (Task 1), refined in `1b95df4` (Task 3)

---

**Total deviations:** 2 auto-fixed (both Rule 1 — the plan's own read_first/action text made incorrect assumptions about pre-existing code that the underlying design intent, and the automated verify scripts, both required correcting toward).
**Impact on plan:** Both auto-fixes were necessary to satisfy the plan's own acceptance criteria and verify scripts; no scope creep beyond what D-01/D-02/D-03/MIGR-02 already required.

## Issues Encountered
None beyond the two auto-fixed deviations above.

## User Setup Required

None - no external service configuration required.

## Next Phase Readiness
- `legacy_trigger_key` is now mirrored end-to-end (Rust → TypeScript → UI); the badge, notice, and card-level rebind path are all wired and passing their automated checks.
- Plan 11-05 (StateActor validation on all four mutation paths) is the remaining piece that makes the full loop authoritative: it must be the ONLY place `legacy_trigger_key` is actually cleared (this plan's frontend never clears it locally, by design) and must refuse to enable a macro whose `legacy_trigger_key.is_some()` — until 11-05 lands, a successful `update_macro` rebind commit will change `trigger_key`/`trigger_modifiers` but the backend has not yet been confirmed to clear `legacy_trigger_key` in response (11-03's SUMMARY explicitly deferred that refusal/clear-on-rebind logic to 11-05).
- MIGR-01 and MIGR-02 requirement IDs remain "Pending" in REQUIREMENTS.md by design (shared-ID gate #2388) — 11-05 and 11-09 also declare MIGR-01, and 11-05 also declares MIGR-02; both will flip to Complete once every declaring plan in this phase has a SUMMARY.
- The manual device check in this plan's own `<verification>` section (load a pre-v2.1 profile, confirm notice/badge/dimming/rebind end-to-end) is explicitly deferred to the phase gate, consistent with how 11-01/11-02/11-03 deferred their own manual checks.
- No blockers.

---
*Phase: 11-precision-trigger-binding-safe-migration*
*Completed: 2026-09-23*

## Self-Check: PASSED
</content>
