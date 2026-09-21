---
phase: 11-precision-trigger-binding-safe-migration
plan: 01
subsystem: hotkey
tags: [rust, hotkey, chord, normalizer, suppression]
requires: []
provides:
  - "hotkey::{MAC_MASK, WIN_MASK, NATIVE_MASK, normalize, matches, validate_trigger, emergency_chord, should_swallow, SwallowedKeys}"
affects: [11-03, 11-05, 11-06, 11-07]
tech-stack:
  added: []
  patterns: ["mask-as-parameter pure module, ungated so Windows logic is testable on macOS host"]
key-files:
  created: [src-tauri/src/hotkey.rs]
  modified: [src-tauri/src/lib.rs, src-tauri/src/state/mod.rs]
key-decisions:
  - "Swallowed-key store is an owned struct (SwallowedKeys), not a global static"
  - "validate_trigger returns the normalized mask; emergency rejection is by containment"
requirements-completed: [BIND-03, BIND-04, BIND-05, BIND-06, BIND-10, BIND-11]
duration: 15 min
completed: 2026-09-21
status: complete
commits: 1
plan_head_before: bdbb4474c494e0911af80a9de738d7a0acad221f
actuals:
  tokens: 9000
  tasks: 3
  commits: 1
---

# Phase 11 Plan 01: Shared hotkey chord module Summary

Platform-neutral `hotkey` module with exact-match modifier normalizer (both platform masks), trigger validator (mandatory modifier, no modifier-key triggers, emergency-superset rejection) and swallow decision plus swallowed-key state machine; the conflict check now delegates to it.

## Accomplishments
- `normalize`/`matches`: exact (not subset) match; junk and left/right bits stripped; `check_trigger_key_conflict` routes through `hotkey::matches`.
- `validate_trigger`: zero-modifier, modifier-key and emergency-shadow (containment) rejection; Shift-only accepted.
- `should_swallow` (one of 16 combinations swallows) and `SwallowedKeys` (auto-repeat, keycode-only key-up, reset).
- Tests: 47 pass (25 baseline + 22 new); `cargo build` clean.

## Deviations from Plan

**1. [Process] Three tasks committed as one commit.** All three tasks build one new file (`hotkey.rs`) written together with their tests; a single commit `2395fe9` covers them. No behavioral impact. RED-first commit separation was not performed.

Otherwise none.

## Known Stubs
None. `should_swallow`/`SwallowedKeys` have no production consumer yet (plans 11-06/11-07); `validate_trigger` is wired in 11-05.

## Self-Check: PASSED
- hotkey.rs exists, `pub mod hotkey;` ungated in lib.rs; commit 2395fe9 found; full suite green.
