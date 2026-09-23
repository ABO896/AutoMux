# Requirements: AutoMux v2.1 "Precision Binding & Targeting"

**Defined:** 2026-08-06
**Core Value:** A macro that was set up must fire reliably — platform permissions must be detected correctly and execution must be accurate.

**Milestone goal:** Make macro triggers precise and non-intrusive — bind any key or modifier combination without hijacking normal typing — and make app targeting actually select the app the user clicked.

**Cross-cutting constraint:** Every requirement below must hold on BOTH macOS and Windows. A capability verified on one platform and assumed on the other does not count as satisfied — this milestone exists partly because v2.0's UX-13 was recorded as validated while symbols were unmapped and combinations were broken on Windows.

---

## v2.1 Requirements

### Trigger Binding (BIND)

- [x] **BIND-01**: User can bind a macro trigger to a symbol or punctuation key (`- = [ ] ; ' \ , . / ` + backtick, and the Windows OEM equivalents) on both macOS and Windows
- [x] **BIND-02**: User can bind a macro trigger to a modifier + key combination (e.g. Shift+9, Option+backtick, Ctrl+F) and the full combination is captured, not just the first key pressed
- [x] **BIND-03**: Pressing a modifier key alone during capture does not commit a binding — capture waits for a non-modifier key before committing
- [x] **BIND-04**: A macro trigger requires at least one modifier; a bare single-key trigger is rejected with a clear message explaining why
- [x] **BIND-05**: Modifier matching is exact and identical on macOS and Windows — a binding of Ctrl+F fires on Ctrl+F only, and never on Ctrl+Shift+F
- [x] **BIND-06**: Hotkey conflict detection agrees with runtime matching on both platforms — any two bindings the conflict check permits cannot both fire on the same keypress
- [x] **BIND-07**: The UI displays a bound combination in each platform's native convention (macOS glyph order `⌃⌥⇧⌘` unseparated; Windows plus-joined words) so the user can confirm a combination registered as a combination
- [ ] **BIND-08**: A trigger is persisted as a physical keycode plus a modifier bitmask, never as a resolved character
- [ ] **BIND-09**: Display labels for bound keys resolve against the user's active keyboard layout (macOS `UCKeyTranslate`, Windows `ToUnicodeEx`), so a non-US layout shows the character that key actually produces
- [x] **BIND-10**: When a macro's trigger fires, the triggering keystroke is suppressed and does not reach the focused application
- [x] **BIND-11**: Suppression never applies to the emergency stop, and never prevents a key from reaching applications when the bound macro did not fire

### Binding Migration (MIGR)

- [ ] **MIGR-01**: A saved macro whose trigger is a bare key is preserved on load, disabled, and visibly flagged as needing a new trigger — never deleted, never auto-assigned a modifier, never silently left able to fire
- [ ] **MIGR-02**: User can rebind a flagged macro through the existing key-capture widget and clear the flag
- [x] **MIGR-03**: Profile data carries an explicit schema version, and migration is total and panic-free — a profile that fails to load or migrate leaves existing macros and the saved profile on disk untouched
- [x] **MIGR-04**: Running migration twice produces the same result as running it once

### Process Picker (PICK)

- [ ] **PICK-01**: Opening the process picker for the first time shows the app list immediately — no "Loading" state on first open
- [ ] **PICK-02**: Clicking a row in the process picker selects that row, regardless of where within the row the click lands
- [ ] **PICK-03**: The picker list reflects currently-running applications, with no stale entries for closed apps and no missing entries for running ones
- [ ] **PICK-04**: User can refresh the process list on demand
- [ ] **PICK-05**: A macro's selected target app persists correctly through save, card reopen, and app restart

### App Settings (SET)

- [ ] **SET-01**: User can open an app settings page from the main UI
- [ ] **SET-02**: Settings persist across app restarts, stored separately from macro profiles
- [ ] **SET-03**: AutoMux cannot be selected as a macro's target application — it is absent from the picker list AND rejected if set by any other path
- [ ] **SET-04**: A macro can never inject input into AutoMux itself, regardless of how its target was set
- [ ] **SET-05**: User can configure the emergency-stop key combination
- [ ] **SET-06**: The emergency stop remains functional at all times — a configured combination that fails to register falls back to the built-in Cmd/Ctrl+Shift+Q rather than leaving no working emergency stop
- [ ] **SET-07**: User can disable and re-enable all macros at once from a single global control
- [ ] **SET-08**: User can configure AutoMux to start automatically on login
- [ ] **SET-09**: User can configure AutoMux to minimize to the system tray

---

## Future Requirements

Deferred — tracked, not in this roadmap.

### Trigger Binding

- **BIND-F1**: `Fn` + key bindings — requires moving key capture out of the WebView into native Rust on macOS (`kCGEventFlagMaskSecondaryFn`); unreachable on most Windows laptops where Fn is handled in keyboard firmware and never reaches the OS
- **BIND-F2**: Live re-resolution of displayed binding labels when the OS keyboard layout is switched while AutoMux is running (BIND-09 resolves at render time; live switch-detection is a further step)
- **BIND-F3**: Distinguishing left versus right modifier keys in a binding (documented platform ceiling, not a defect)

### Distribution

- **DIST-01**: Auto-updater — carried forward, still gated on code signing
- **DIST-02**: macOS notarization — carried forward

### UX

- **UX-04**: NamedKey schema migration — prerequisite for UX-05
- **UX-05**: Cross-platform profile portability

---

## Out of Scope

| Feature | Reason |
|---------|--------|
| `Fn` + key bindings | No `KeyboardEvent` access to Fn in the WebView; native-only on macOS, firmware-level and unreachable on most Windows laptops. Tracked as BIND-F1. |
| Digit-key binding work | User-confirmed working 2026-08-06 — already mapped correctly on both platforms. No work needed. |
| Adopting `global-hotkey` / `tauri-plugin-global-shortcut` | Would drop the `LLKHF_INJECTED` injected-event filtering a v2.0 fix specifically added to stop a macro re-triggering itself. Documented fallback only. |
| `rdev`, `device_query`, `tauri-plugin-store`, `confy`, `directories` | Evaluated and rejected — abandoned, wrong shape, or duplicating persistence the project already owns. |
| SolidJS `reconcile()` for picker list diffing | Proven dead end in this codebase — incompatible with its plain-`createSignal` convention; a prior attempt left the picker permanently stuck loading. |
| Closing Phase 6 device-verification debt (scenarios A/C/D, COMPAT-02) | Carried forward from v2.0. Not user-visible; revisit if it resurfaces. |
| Window vibrancy / CSS `backdrop-filter` glass | Descoped in v2.0 — Tauri's WKWebView does not composite `backdrop-filter`. Unchanged. |

---

## Notes on Selected Trade-offs

- **SET-08 / SET-09 add dependencies.** Start-on-login and minimize-to-tray require Tauri plugins, which is the one scope selection that cuts against research's finding that v2.1 needs no new dependencies. Chosen deliberately by the project owner on 2026-08-06 for the convenience value; noted here so the cost is visible at phase planning rather than discovered during it.
- **SET-05 touches safety-critical code.** The emergency stop is currently hardcoded as the first branch of the macOS tap callback and must fire before any configurable hotkey. SET-06 exists to pin that making it configurable must not create a state with no working emergency stop.
- **BIND-09 is new platform-API surface.** `UCKeyTranslate` / `ToUnicodeEx` have no precedent in this codebase; research flagged this as needing its own investigation during phase planning.
- **BIND-10 changes shipped behavior.** Suppression is a policy change rather than new plumbing (both platforms already have the capability), but it alters what reaches other applications — BIND-11 pins the safety boundary.

---

## Traceability

Which phases cover which requirements. Filled during roadmap creation.

| Requirement | Phase | Status |
|-------------|-------|--------|
| BIND-01 | Phase 11 | Complete |
| BIND-02 | Phase 11 | Complete |
| BIND-03 | Phase 11 | Complete |
| BIND-04 | Phase 11 | Complete |
| BIND-05 | Phase 11 | Complete |
| BIND-06 | Phase 11 | Complete |
| BIND-07 | Phase 11 | Complete |
| BIND-08 | Phase 11 | Pending |
| BIND-09 | Phase 11 | Pending |
| BIND-10 | Phase 11 | Complete |
| BIND-11 | Phase 11 | Complete |
| MIGR-01 | Phase 11 | Pending |
| MIGR-02 | Phase 11 | Pending |
| MIGR-03 | Phase 11 | Complete |
| MIGR-04 | Phase 11 | Complete |
| PICK-01 | Phase 12 | Pending |
| PICK-02 | Phase 12 | Pending |
| PICK-03 | Phase 12 | Pending |
| PICK-04 | Phase 12 | Pending |
| PICK-05 | Phase 12 | Pending |
| SET-01 | Phase 13 | Pending |
| SET-02 | Phase 13 | Pending |
| SET-03 | Phase 13 | Pending |
| SET-04 | Phase 13 | Pending |
| SET-05 | Phase 13 | Pending |
| SET-06 | Phase 13 | Pending |
| SET-07 | Phase 13 | Pending |
| SET-08 | Phase 13 | Pending |
| SET-09 | Phase 13 | Pending |
