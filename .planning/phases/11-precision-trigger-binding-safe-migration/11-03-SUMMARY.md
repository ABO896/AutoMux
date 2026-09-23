---
phase: 11-precision-trigger-binding-safe-migration
plan: 03
subsystem: persistence
tags: [rust, serde, migration, schema-versioning, tauri, safe-migration]

# Dependency graph
requires:
  - phase: 11-precision-trigger-binding-safe-migration
    provides: "hotkey.rs shared chord normalizer (normalize, validate_trigger, matches) from plan 11-01"
provides:
  - "schema_version: u32 field on ProfileData, defaulting to 0 for every pre-v2.1 file"
  - "legacy_trigger_key: Option<u16> field on MacroConfig — presence IS the 'needs rebind' flag"
  - "hotkey::migrate_profile — pure, total, idempotent migration called from ProfileManager::load_profile"
  - "hotkey::CURRENT_SCHEMA_VERSION constant"
  - "Newer-schema refusal in load_profile (A-09)"
  - "One-time pre-migration backup (.pre-v2.1.bak) written alongside a below-current-version profile"
  - "AppState.auto_save_blocked guard closing the F8 parse-failure-then-overwrite hazard"
affects: ["11-04 (migration UI badge/notice needs legacy_trigger_key)", "11-05 (StateActor validation must refuse to re-enable a flagged macro)"]

# Actuals (#2632)
actuals:
  tokens: 7578
  tasks: 3
  commits: 3

# Tech tracking
tech-stack:
  added: []
  patterns:
    - "Presence-as-flag: legacy_trigger_key.is_some() is the single source of truth for 'needs rebind', avoiding a boolean that could disagree with the key field"
    - "Clear-not-disable for structural unbindability: migrate_profile clears trigger_key rather than merely setting enabled=false, so build_hotkey_bindings_vec structurally cannot register the macro"
    - "In-memory-only migration at the load choke point: migrate_profile runs after deserialize, before any disk write, so a refused or failed load never touches the saved file"
    - "Best-effort backup: tokio::fs::copy failures are discarded, matching the existing load_or_create_default discard-on-save-failure idiom"

key-files:
  created: []
  modified:
    - src-tauri/src/hotkey.rs
    - src-tauri/src/persistence.rs
    - src-tauri/src/state/mod.rs
    - src-tauri/src/scheduler/mod.rs
    - src-tauri/src/ipc/mod.rs

key-decisions:
  - "migrate_profile treats junk-only modifier bits (outside the native mask) as bare, since they would never match at runtime otherwise — matches the plan's explicit behavior requirement"
  - "Newer-schema refusal is checked before migration and reuses the existing Err path, so it costs no new disk-write branch"
  - "auto_save_blocked is armed only when profile_mgr.profile_exists(&name) is true in the Err branch, so a genuine first run (no file) is never permanently blocked"

requirements-completed: [BIND-08, MIGR-01, MIGR-03, MIGR-04]

coverage:
  - id: D1
    description: "A pre-v2.1 bare-key macro survives load: never deleted, never auto-assigned a modifier, structurally unable to fire (trigger_key cleared, not disabled)"
    requirement: "MIGR-01"
    verification:
      - kind: unit
        ref: "hotkey::tests::migrate_bare_key_is_preserved_flagged_and_unbindable"
        status: pass
      - kind: unit
        ref: "hotkey::tests::migrate_junk_only_modifiers_treated_as_bare"
        status: pass
      - kind: unit
        ref: "hotkey::tests::migrate_legacy_fixture_deserializes_and_migrates"
        status: pass
    human_judgment: false
  - id: D2
    description: "The original bare keycode is retained in legacy_trigger_key so the UI can name it later (D-04)"
    verification:
      - kind: unit
        ref: "hotkey::tests::migrate_bare_key_is_preserved_flagged_and_unbindable"
        status: pass
    human_judgment: false
  - id: D3
    description: "Migration is total and panic-free on any deserializable profile (empty map, max keycode, already-current version)"
    requirement: "MIGR-03"
    verification:
      - kind: unit
        ref: "hotkey::tests::migrate_totality_table"
        status: pass
    human_judgment: false
  - id: D4
    description: "Running migration twice produces a byte-identical profile"
    requirement: "MIGR-04"
    verification:
      - kind: unit
        ref: "hotkey::tests::migrate_is_idempotent"
        status: pass
    human_judgment: false
  - id: D5
    description: "A newer-schema profile is refused, naming both versions, rather than silently downgraded"
    requirement: "MIGR-03"
    verification:
      - kind: unit
        ref: "persistence::tests::newer_schema_profile_is_refused_and_file_untouched"
        status: pass
    human_judgment: false
  - id: D6
    description: "A profile that fails to parse leaves the file on disk untouched"
    requirement: "MIGR-03"
    verification:
      - kind: unit
        ref: "persistence::tests::malformed_json_profile_leaves_file_untouched"
        status: pass
    human_judgment: false
  - id: D7
    description: "A one-time pre-migration backup is written alongside a below-current-version profile; a second load does not clobber it; a current-version profile writes no backup; a backup failure never fails the load"
    verification:
      - kind: unit
        ref: "persistence::tests::below_current_schema_triggers_one_time_backup"
        status: pass
      - kind: unit
        ref: "persistence::tests::current_schema_triggers_no_backup"
        status: pass
      - kind: unit
        ref: "persistence::tests::backup_write_failure_does_not_fail_load"
        status: pass
    human_judgment: false
  - id: D8
    description: "A parse-failure auto-save guard closes the F8 hazard: an unreadable EXISTING profile blocks the next auto-save; a missing file never blocks it"
    verification:
      - kind: unit
        ref: "state::tests::auto_save_blocked_defaults_false_and_is_not_serialized"
        status: pass
    human_judgment: true
    rationale: "The arm/clear/gate logic itself lives in Intent::LoadProfile's handler and auto_save_default, both StateActor methods that require a concrete tauri::AppHandle<Wry> and cannot be constructed headlessly — the same infeasibility already documented on failed_load_does_not_wipe_saved_default_profile. Verified structurally by code inspection (arm condition profile_mgr.profile_exists(&name), clear on Ok, gate at the top of auto_save_default) and by the unit test proving the flag's default/serde-skip contract. A human or later integration test should exercise the full startup-failure-then-mutation sequence against a real Tauri app handle."

# Metrics
duration: ~90min (across an interrupted session, resumed 2026-09-23)
completed: 2026-09-23
status: complete
---

# Phase 11 Plan 03: Profile Schema Versioning and Safe Migration Summary

**Explicit `schema_version` on every profile, a pure/total/idempotent `hotkey::migrate_profile` that preserves pre-v2.1 bare-key triggers as disabled-and-unbindable rather than deleting or auto-modifying them, plus a one-time backup and a parse-failure guard that closes the auto-save-overwrites-unreadable-file hazard.**

## Performance

- **Duration:** ~90 min total (interrupted by a usage-limit pause mid-Task-1, resumed and completed same day)
- **Completed:** 2026-09-23
- **Tasks:** 3
- **Files modified:** 5 (`hotkey.rs`, `persistence.rs`, `state/mod.rs`, `scheduler/mod.rs`, `ipc/mod.rs`)

## Accomplishments
- `MacroConfig.legacy_trigger_key: Option<u16>` — the pre-v2.1 bare keycode retained by migration; its presence alone is the "needs rebind" flag (no separate boolean that could disagree with it)
- `ProfileData.schema_version: u32` (defaults to 0 for every file that predates this plan) plus `hotkey::CURRENT_SCHEMA_VERSION` as the single source of truth for the current version
- `hotkey::migrate_profile` — total (no `unwrap`/`expect`/indexing), idempotent (proven by serialization comparison), called from `ProfileManager::load_profile` between deserialize and the debug log, with no disk write in `load_profile` itself
- A migrated macro has `trigger_key` cleared (not merely `enabled = false`) so `build_hotkey_bindings_vec` structurally cannot register it — this is what makes MIGR-01's "flagged macro fires from no hotkey binding at all" guarantee true rather than aspirational
- Newer-schema refusal: `load_profile` returns `Err` naming both versions when the stored `schema_version` exceeds the current constant, reusing the existing read-only failure path (A-09)
- One-time pre-migration backup (`<profile>.json.pre-v2.1.bak`), written only when the loaded profile's version is below current, skipped if the backup already exists, best-effort (copy failure never fails the load)
- `AppState.auto_save_blocked` (serde-skipped, next to `loading_profile`): armed by `Intent::LoadProfile`'s `Err` branch only when the failed load's file actually exists on disk, cleared on the next successful load, checked at the top of `auto_save_default` — closes RESEARCH's F8 hazard where a startup parse failure left `state.macros` empty and the next mutation silently overwrote the unreadable file

## Task Commits

Each task was committed atomically:

1. **Task 1: End-to-end migration — schema field, legacy field, pure migrate, called at the load choke point** - `e40eed4` (feat)
2. **Task 2: Panic-free totality and the newer-schema refusal** - `48c88fd` (feat)
3. **Task 3: One-time pre-migration backup and the parse-failure auto-save guard** - `b5738a5` (feat)

**Plan metadata:** committed below (this SUMMARY + STATE/ROADMAP/REQUIREMENTS)

## Files Created/Modified
- `src-tauri/src/hotkey.rs` - `CURRENT_SCHEMA_VERSION` const, `migrate_profile`, and 8 new migration/totality unit tests
- `src-tauri/src/persistence.rs` - `schema_version` field, newer-schema refusal, `backup_pre_migration`/`profile_exists`, and 8 new tests (refusal, malformed-JSON, unknown-field, and three backup tests)
- `src-tauri/src/state/mod.rs` - `legacy_trigger_key` field, `AppState.auto_save_blocked` guard, arm/clear logic in `Intent::LoadProfile`, gate in `auto_save_default`, and 1 new structural test
- `src-tauri/src/scheduler/mod.rs` - `legacy_trigger_key: None` added to test-only `MacroConfig` literals (compiler-driven sweep)
- `src-tauri/src/ipc/mod.rs` - `schema_version` added to the `save_profile` IPC command's `ProfileData` literal (compiler-driven sweep)

## Decisions Made
- Junk-only modifier bits (outside the native mask) are treated as bare during migration, since such a trigger would never match at runtime anyway — matches the plan's explicit behavior spec, not left ambiguous
- The newer-schema check runs before migration so a refused load costs nothing extra and reuses the existing `Err` disk-untouched contract
- The backup guard (`auto_save_blocked`) is armed strictly on `profile_mgr.profile_exists(&name)` in the `Err` branch — a missing file (genuine first run) is never blocked, only an existing-but-unreadable one

## Deviations from Plan

None - plan executed exactly as written. The one adaptation was in the migration fixture for `migrate_legacy_fixture_deserializes_and_migrates`: rather than literally reusing `state::tests::profile_backwards_compat`'s JSON string (which asserts a *different* backward-compat contract — `trigger_modifiers` defaulting for a v2.0 profile with a real modifier already set), a fresh legacy-shape fixture with a genuinely bare `trigger_key` (no `trigger_modifiers` field at all) was hand-crafted so the test exercises the migration path the plan actually describes. This is a same-spirit substitution, not a scope change — the plan's intent ("legacy fixture deserializes and migrates without panicking") is met.

## Issues Encountered

Execution was interrupted mid-Task-1 by a usage-limit pause (no commits existed yet; edits were sitting uncommitted in the four source files). Resumed same day: reran `git diff`/`git status` to confirm the exact in-flight state, finished the remaining `legacy_trigger_key: None` literal sweep (3 sites: `ipc::save_profile`, `StateActor::auto_save_default`, and one `state::mod` test literal), then proceeded through Tasks 2 and 3 as planned. No rework was needed — the interrupted edits were consistent with the finished Task 1.

## User Setup Required

None - no external service configuration required.

## Next Phase Readiness
- `legacy_trigger_key` is ready for plan 11-04's migration UI (badge, dimmed card, notice) to consume directly
- `schema_version`/`migrate_profile` give every future migration a versioned choke point at `load_profile` — no other load path exists to bypass
- Plan 11-05 (StateActor validation on all four mutation paths) must additionally refuse to re-enable a macro whose `legacy_trigger_key.is_some()` without first clearing it and assigning a real trigger — this plan does not add that refusal (T-11-03-03's disposition explicitly defers it to 11-05)
- No blockers

---
*Phase: 11-precision-trigger-binding-safe-migration*
*Completed: 2026-09-23*

## Self-Check: PASSED
