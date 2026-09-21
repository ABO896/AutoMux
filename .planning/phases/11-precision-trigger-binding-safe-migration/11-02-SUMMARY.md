---
phase: 11-precision-trigger-binding-safe-migration
plan: 02
subsystem: frontend-key-capture
tags: [solidjs, keymap, hotkey-capture, windows, macos]
requires: []
provides:
  - "src/keymap.ts: IS_MACOS, isModifierCode, formatChord, punctuation tables"
  - "Capture handler that never commits a modifier and rejects bare trigger keys inline"
affects: [11-04, 11-08]
tech-stack:
  added: []
  patterns: ["classify by e.code, not table-lookup miss", "single detachCapture() cleanup for keydown/keyup/blur"]
key-files:
  created: []
  modified:
    - src/keymap.ts
    - src/App.tsx
    - src/components/KeyCaptureField.tsx
    - src/components/MacroForm.tsx
    - src/components/MacroCard.tsx
key-decisions:
  - "startCapture takes { requireModifier } so only trigger slots reject bare keys; the action-key slot still commits bare keys"
  - "IntlBackslash omitted on macOS (unverified kVK_ISO_Section), Windows-only (0xE2)"
  - "Modifier names kept in CGKEYCODE_TO_NAME / VK_TO_NAME for legacy display; removed only from capture tables"
requirements-completed: [BIND-01, BIND-02, BIND-03, BIND-07]
duration: 15 min
completed: 2026-09-21
status: complete
commits: 3
plan_head_before: 2741b506b6adf2465e0a1fc548006b7fe7640ed0
actuals:
  tokens: 6000
  tasks: 3
  commits: 3
---

# Phase 11 Plan 02: Frontend key capture fix Summary

Fixed WebView key capture: punctuation keys now resolve on both platforms, modifier keypresses can no longer commit a binding (root cause of the Windows single-letter bug), and chords display in each platform's native convention.

## Accomplishments
- Punctuation rows added to both keycode tables plus glyph names in `VK_TO_NAME`; `IS_MACOS` exported as the single platform source.
- `isModifierCode` classifier; Escape alone cancels, Modifier+Escape binds; bare trigger key shows an inline message and leaves capture open; keyup and blur handled through one `detachCapture()`.
- `formatChord` drives live echo and committed display (MacroForm trigger label, MacroCard trigger label); `modifierChips` deleted.
- Modifier rows removed from `DOM_KEYCODE_TO_VK`.

## Task Commits
1. Task 1 (tracer): 69db80e - keymap punctuation, isModifierCode, formatChord
2. Task 2: 1ef58b2 - capture handler, inline error, chord display wiring
3. Task 3: 48b7e2f - remove Windows modifier capture rows

## Deviations from Plan

**1. [Rule 1 - Bug] Action-key slot would have rejected bare keys**
- **Found during:** Task 2
- **Issue:** `startCapture` is shared with the Key Press action-key slot, which has no modifier requirement; plan's unconditional bare-key rejection would break it.
- **Fix:** Added `opts.requireModifier`, passed only from the two trigger call sites.
- **Files modified:** src/App.tsx

**2. [Scope] Task 3 App.tsx work landed in Task 2 commit**
- `modifierChips` removal and `navigator.userAgent` removal share App.tsx with the capture rewrite, so they were committed together in 1ef58b2; the Task 3 commit contains the keymap.ts table cleanup.

**3. [Rule 3] MacroCard also edited** to thread `editTriggerCaptureError` and use `formatChord` for the committed trigger label (not listed in plan files_modified).

**Total deviations:** 3 auto-fixed. **Impact:** none on outcomes.

## Verification
- `npx tsc --noEmit` passes; all three tasks' automated checks pass.
- `cargo test --lib`: 47 passed.
- Manual device checks (Shift+9, Option/Alt+backtick, Ctrl+F per platform) deferred to phase-gate checklist per plan.

## Known Stubs
None.

## Self-Check: PASSED
