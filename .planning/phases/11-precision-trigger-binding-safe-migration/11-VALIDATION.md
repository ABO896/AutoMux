---
phase: "11"
slug: precision-trigger-binding-safe-migration
status: draft
nyquist_compliant: false
wave_0_complete: false
created: "2026-09-20"
---

# Phase 11 — Validation Strategy

> Per-phase validation contract for feedback sampling during execution.

---

## Test Infrastructure

| Property | Value |
|----------|-------|
| **Framework** | Rust built-in `#[test]` / `#[tokio::test]`; no frontend test framework |
| **Config file** | none — `workflow.test_command` in `.planning/config.json` |
| **Quick run command** | `cargo test --manifest-path src-tauri/Cargo.toml --lib hotkey` |
| **Full suite command** | `cargo test --manifest-path src-tauri/Cargo.toml --lib && npx tsc --noEmit` |
| **Estimated runtime** | ~30 seconds |

---

## Sampling Rate

- **After every task commit:** Run the quick run command
- **After every plan wave:** Run the full suite command
- **Before `/gsd-verify-work`:** Full suite green plus manual device checklist (macOS and Windows)
- **Max feedback latency:** 30 seconds

---

## Per-Task Verification Map

| Task ID | Plan | Wave | Requirement | Threat Ref | Secure Behavior | Test Type | Automated Command | File Exists | Status |
|---------|------|------|-------------|------------|-----------------|-----------|-------------------|-------------|--------|
| 11-XX-XX | — | — | BIND-04 | — | Bare / modifier-only / junk-mask triggers rejected | unit | `cargo test --manifest-path src-tauri/Cargo.toml --lib hotkey::tests::rejects` | ❌ W0 | ⬜ pending |
| 11-XX-XX | — | — | BIND-05 | — | Exact modifier match; CapsLock/Fn/device bits ignored | unit | `cargo test --manifest-path src-tauri/Cargo.toml --lib hotkey::tests::exact_match` | ❌ W0 | ⬜ pending |
| 11-XX-XX | — | — | BIND-06 | — | Conflict check uses the same normalizer as dispatch | unit | `cargo test --manifest-path src-tauri/Cargo.toml --lib state::tests::conflict_uses_normalizer` | ❌ W0 | ⬜ pending |
| 11-XX-XX | — | — | BIND-08 | — | Keycode + native mask stored; JSON round-trip | unit | `cargo test --manifest-path src-tauri/Cargo.toml --lib persistence` | ⚠ partial | ⬜ pending |
| 11-XX-XX | — | — | BIND-10/11 | — | Emergency stop never swallowed; no swallow unless macro fires | unit | `cargo test --manifest-path src-tauri/Cargo.toml --lib hotkey::tests::swallow` | ❌ W0 | ⬜ pending |
| 11-XX-XX | — | — | D-10/D-11 | — | Repeat swallowed without firing; key-up swallowed after modifier release | unit | `cargo test --manifest-path src-tauri/Cargo.toml --lib hotkey::tests::keyup_repeat` | ❌ W0 | ⬜ pending |
| 11-XX-XX | — | — | D-12 | — | Emergency combo and supersets rejected on both platforms | unit | `cargo test --manifest-path src-tauri/Cargo.toml --lib hotkey::tests::emergency_supersets` | ❌ W0 | ⬜ pending |
| 11-XX-XX | — | — | MIGR-01 | — | Legacy bare key flagged, disabled, `trigger_key=None`; cannot be enabled or toggled | unit | `cargo test --manifest-path src-tauri/Cargo.toml --lib migrate` | ❌ W0 | ⬜ pending |
| 11-XX-XX | — | — | MIGR-03 | — | Failed load leaves file untouched; parse-failure backup guard | unit | `cargo test --manifest-path src-tauri/Cargo.toml --lib persistence::tests` | ⚠ extends | ⬜ pending |
| 11-XX-XX | — | — | MIGR-04 | — | Migration idempotent over table of legacy shapes | unit | `cargo test --manifest-path src-tauri/Cargo.toml --lib migrate_is_idempotent` | ❌ W0 | ⬜ pending |
| 11-XX-XX | — | — | BIND-01/02/03/07 | — | Keymap tables, capture classification, `formatChord` type-check | typecheck | `npx tsc --noEmit` | ✅ | ⬜ pending |

*Status: ⬜ pending · ✅ green · ❌ red · ⚠️ flaky*

---

## Wave 0 Requirements

- [ ] `src-tauri/src/hotkey.rs` with inline `#[cfg(test)]` module — BIND-04/05/06/10/11, D-10..D-12, MIGR-01/04
- [ ] Extend `src-tauri/src/persistence.rs` tests — legacy-JSON load, migrated persisted form, parse-failure guard
- [ ] Extend `src-tauri/src/state/mod.rs` tests — flagged macro cannot be enabled/toggled; validator wired into Bind/SetTrigger/Update/Add intents

---

## Manual-Only Verifications

| Behavior | Requirement | Why Manual | Test Instructions |
|----------|-------------|------------|-------------------|
| Chord matrix: Shift+9, Option/Alt+`, Ctrl+F vs Ctrl+Shift+F | BIND-01/02/03/05 | Real OS input and capture UI; no frontend test runner | Bind each on macOS and Windows; confirm exact-only firing |
| Keystroke suppression into a focused text field | BIND-10/11 | Needs real OS event tap / hook | Fire bound trigger with a text field focused; confirm no character typed. Repeat with engine off and wrong target app (must pass through); emergency stop must fire |
| Layout-resolved display label | BIND-09 | Needs non-US input source on both OSes | Switch to a non-US layout; confirm label matches the physical key's active-layout character |
| Windows OEM VK / scancode normalization | BIND-03/08 | Windows host required; not compilable on macOS dev machine | Verify on a Windows device with non-US layout |

---

## Validation Sign-Off

- [ ] All tasks have `<automated>` verify or Wave 0 dependencies
- [ ] Sampling continuity: no 3 consecutive tasks without automated verify
- [ ] Wave 0 covers all MISSING references
- [ ] No watch-mode flags
- [ ] Feedback latency < 30s
- [ ] `nyquist_compliant: true` set in frontmatter

**Approval:** pending
