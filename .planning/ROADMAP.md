# Roadmap: AutoMux

## Milestones

- ✅ **v1.0 MVP** — Phases 1–4 (shipped 2026-05-30)
- ✅ **v1.2.0 Reliability & Polish** — Phase 5 (shipped 2026-06-02; Phases 6–8 carried to v2.0)
- ✅ **v2.0 Redesign & Platform Excellence** — Phases 6–10 (shipped 2026-08-04)
- 🔄 **v2.1 Precision Binding & Targeting** — Phases 11–13 (in progress, started 2026-08-06)

## Phases

<details>
<summary>✅ v1.0 MVP (Phases 1–4) — SHIPPED 2026-05-30</summary>

- [x] Phase 1: Reliability & Safety (4/4 plans) — completed 2026-05-16
- [x] Phase 2: Cleanup & Credibility (4/4 plans) — completed 2026-05-30
- [x] Phase 3: Macro Setup UX (4/4 plans) — completed 2026-05-30
- [x] Phase 4: CI Hardening (2/2 plans) — completed 2026-05-30

Full phase details: `.planning/milestones/v1.0-ROADMAP.md`

</details>

<details>
<summary>✅ v1.2.0 Reliability & Polish (Phase 5) — SHIPPED 2026-06-02</summary>

- [x] **Phase 5: macOS Permissions & Reliability** — Fix false "not granted" detection after Request Access approval, arm CGEventTap on direct System Settings grant, and remove the deprecated block crate dependency (completed 2026-06-02)

Note: v1.2.0 Phases 6–8 (Windows cleanup, CI hardening, safety & error surface) were not executed and are folded into v2.0 as Phase 7.

</details>

<details>
<summary>✅ v2.0 Redesign & Platform Excellence (Phases 6–10) — SHIPPED 2026-08-04</summary>

- [x] Phase 6: macOS Tahoe 26 Compatibility (3/3 plans) — completed 2026-06-12
- [x] Phase 7: Carry Work — Platform, CI & Safety (3/3 plans) — completed 2026-06-17
- [x] Phase 8: Hotkey Reliability & Conflict Safety (6/6 plans) — completed 2026-08-04
- [x] Phase 9: Parallel Macro Execution (11/11 plans) — completed 2026-08-04
- [x] Phase 10: UI Redesign & Macro Management (6/6 plans) — completed 2026-08-04

Full phase details: `.planning/milestones/v2.0-ROADMAP.md`

</details>

### 🔄 v2.1 Precision Binding & Targeting (Phases 11–13) — IN PROGRESS

**Goal:** Make macro triggers precise and non-intrusive — bind any key or modifier combination without hijacking normal typing — and make app targeting actually select the app the user clicked.

- [ ] **Phase 11: Precision Trigger Binding & Safe Migration** - Bind any key/symbol/modifier combo reliably and identically on both platforms, with mandatory-modifier enforcement and fail-closed migration of legacy bare-key triggers
- [ ] **Phase 12: Process Picker Correctness** - Fix stuck-Loading, wrong-row-click, and stale-list defects in the running-app picker
- [ ] **Phase 13: Settings, Self-Exclusion & App Behavior** - Add a settings page for self-exclusion, configurable emergency stop, start-on-login, tray, and global enable/disable

## Phase Details

### Phase 11: Precision Trigger Binding & Safe Migration

**Goal**: Users can bind a macro trigger to any letter, digit, symbol, or punctuation key combined with a modifier — captured correctly, matched exactly and identically on both platforms, displayed in each platform's native convention — while every pre-v2.1 saved trigger is preserved through migration rather than silently broken by the new mandatory-modifier rule.
**Depends on**: Nothing (first phase of v2.1 milestone)
**Requirements**: BIND-01, BIND-02, BIND-03, BIND-04, BIND-05, BIND-06, BIND-07, BIND-08, BIND-09, BIND-10, BIND-11, MIGR-01, MIGR-02, MIGR-03, MIGR-04
**Success Criteria** (what must be TRUE):

  1. User can bind a macro trigger to any letter, digit, symbol, or punctuation key plus a modifier (e.g. Shift+9, Option+`, Ctrl+F) on both macOS and Windows, and the trigger is stored as a physical keycode + modifier bitmask (never a resolved character) so it survives non-US keyboard layouts.
  2. Pressing a modifier key alone during capture never commits a binding on either platform — capture keeps waiting for a real key — and a trigger without at least one modifier is rejected everywhere it could be created (capture widget AND any direct backend call), with a clear explanation shown to the user.
  3. A binding fires on its exact modifier combination only — e.g. a macro bound to Ctrl+F does not also fire on Ctrl+Shift+F — identically on macOS and Windows, and hotkey conflict detection agrees with runtime dispatch on both platforms. The bound combination displays in each platform's native convention (macOS glyph order, Windows plus-joined words), resolved against the user's actual active keyboard layout.
  4. When a bound trigger fires, the triggering keystroke is suppressed and does not reach the focused app — except the emergency stop always fires and is never suppressed, and a keystroke is never suppressed when its bound macro did not actually fire.
  5. Opening AutoMux with a pre-v2.1 profile preserves every bare-key macro, disables it, and visibly flags it as needing a new trigger (never deleted, never auto-assigned a modifier, never left able to fire); the user can rebind it through the existing key-capture widget to clear the flag; and reloading or re-running migration on the same profile twice produces an identical result, with the profile on disk untouched by a failed load.

**Plans**: 2/9 plans executed across 5 waves
Plans:
**Wave 1**

- [x] 11-01-PLAN.md — Shared `hotkey` module: chord normalizer, exact matcher, trigger validator, swallow decision (wave 1)
- [x] 11-02-PLAN.md — Frontend capture: punctuation tables, modifier classification, native-convention chord display (wave 1)

**Wave 2** *(blocked on Wave 1 completion)*

- [ ] 11-03-PLAN.md — Schema version, legacy-key retention, total idempotent migration, backup + parse guard (wave 2)
- [ ] 11-04-PLAN.md — Migration UI: TS mirror, dimmed flagged card, badge, one-time notice (wave 2)

**Wave 3** *(blocked on Wave 2 completion)*

- [ ] 11-05-PLAN.md — StateActor enforcement on all four mutation paths, flag clearing, flagged-enable refusal (wave 3)

**Wave 4** *(blocked on Wave 3 completion)*

- [ ] 11-06-PLAN.md — macOS suppression: core-graphics decision, active tap, will-fire snapshot, key-up (wave 4)
- [ ] 11-09-PLAN.md — Folded todos: unambiguous engine indicator, three-state macro cue, Windows permission gate (wave 4)

**Wave 5** *(blocked on Wave 4 completion)*

- [ ] 11-07-PLAN.md — Windows hook parity: scancode normalization, modifier tracking, suppression (wave 5)
- [ ] 11-08-PLAN.md — BIND-09 layout-aware key labels (UCKeyTranslate / ToUnicodeEx) + cached frontend (wave 5)

**UI hint**: yes

### Phase 12: Process Picker Correctness

**Goal**: The process-picker UI component accurately reflects currently-running apps and responds correctly to every click, on both macOS and Windows.
**Depends on**: Nothing (independent of Phase 11 — different files, no shared Intent variants)
**Requirements**: PICK-01, PICK-02, PICK-03, PICK-04, PICK-05
**Success Criteria** (what must be TRUE):

  1. Opening the process picker for the first time in a session shows the app list immediately on both platforms — no stuck "Loading" state, ever.
  2. Clicking anywhere within a row selects that row, regardless of where within the row the click lands, on both platforms.
  3. The picker list always reflects currently-running apps — no stale entries for apps that have quit, no missing entries for apps that just launched — and the user can force a refresh on demand.
  4. A macro's selected target app persists correctly through save, reopening its card, and a full app restart.

**Plans**: TBD
**UI hint**: yes

### Phase 13: Settings, Self-Exclusion & App Behavior

**Goal**: Users can configure app-level behavior — self-exclusion, the emergency-stop combination, start-on-login, tray minimization, and a global macro on/off switch — from a dedicated settings page, and AutoMux can never target or inject into itself regardless of how a target was set.
**Depends on**: Phase 12 (the picker-level self-exclusion filter shares the running-apps enumeration code path Phase 12 reworks; the StateActor-level authoritative gate itself is independent)
**Requirements**: SET-01, SET-02, SET-03, SET-04, SET-05, SET-06, SET-07, SET-08, SET-09
**Success Criteria** (what must be TRUE):

  1. User can open a settings page from the main UI, and every change made there persists across app restarts in storage kept separate from macro profiles.
  2. AutoMux never appears in the process picker's app list, and setting it as a macro's target through any other path (including a hand-edited profile) is rejected; a macro can never inject input into AutoMux itself regardless of how its target was set.
  3. User can configure the emergency-stop key combination from settings, and the emergency stop keeps working at all times — if a configured combination fails to register, it silently falls back to the built-in Cmd/Ctrl+Shift+Q rather than leaving no working emergency stop.
  4. User can disable and re-enable every macro at once from a single global control, configure AutoMux to start automatically on login, and configure it to minimize to the system tray.

**Plans**: TBD
**UI hint**: yes

## Progress

| Phase | Milestone | Plans Complete | Status | Completed |
|-------|-----------|----------------|--------|-----------|
| 1. Reliability & Safety | v1.0 | 4/4 | Complete | 2026-05-16 |
| 2. Cleanup & Credibility | v1.0 | 4/4 | Complete | 2026-05-30 |
| 3. Macro Setup UX | v1.0 | 4/4 | Complete | 2026-05-30 |
| 4. CI Hardening | v1.0 | 2/2 | Complete | 2026-05-30 |
| 5. macOS Permissions & Reliability | v1.2.0 | 2/2 | Complete | 2026-06-02 |
| 6. macOS Tahoe 26 Compatibility | v2.0 | 3/3 | Complete | 2026-06-12 |
| 7. Carry Work — Platform, CI & Safety | v2.0 | 3/3 | Complete | 2026-06-17 |
| 8. Hotkey Reliability & Conflict Safety | v2.0 | 6/6 | Complete | 2026-08-04 |
| 9. Parallel Macro Execution | v2.0 | 11/11 | Complete | 2026-08-04 |
| 10. UI Redesign & Macro Management | v2.0 | 6/6 | Complete | 2026-08-04 |
| 11. Precision Trigger Binding & Safe Migration | v2.1 | 2/9 | In Progress|  |
| 12. Process Picker Correctness | v2.1 | 0/TBD | Not started | - |
| 13. Settings, Self-Exclusion & App Behavior | v2.1 | 0/TBD | Not started | - |

## Backlog

_(empty — Phase 999.1 "Settings page for app customization, including self-exclusion" was promoted into v2.1 Phase 13 on 2026-08-06; its requirements are now SET-01..09.)_
