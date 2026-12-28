# Changelog

All notable changes to this project will be documented in this file.

## [2.2.0] - 2026-12-28

### Added
- In-app updates: AutoMux tells you when a new version is out and installs it with one click. Checking at launch can be switched off. Every update is signed, and refused if the signature does not match.
- Speed as clicks per second or milliseconds, with a slider.
- Stop by itself after a number of times or a length of time.
- Random timing, up to ±50%.
- Double-click.
- Click at a fixed spot instead of at the cursor.
- A live rate and count for each running macro.
- A hotkey that switches AutoMux on and off from any app.
- A menu bar (macOS) or notification area (Windows) icon, and an option to keep running when the window is closed.
- A small window that stays on top.
- Cmd/Ctrl+N for a new macro, Cmd/Ctrl+, for settings.

### Changed
- The shortest repeat interval is 20 ms (50 per second), down from 50 ms.
- New interface: one page instead of a sidebar, macros described in plain words, and a strip under each macro that shows its real rhythm.
- A name is optional when creating a macro.
- macOS 27.3 and later: AutoMux calls the permission by its new name, System & App Protection Override, and tells you what to press there. It no longer counts as allowed when it covers only some apps.
- Hotkeys no longer reach the app in front. On macOS this needs Accessibility to be allowed.
- macOS builds are signed with a fixed certificate, so that later updates can keep the permissions you gave.

### Upgrading
- This version has to be installed by hand, because older ones cannot update themselves. On macOS, allow Accessibility and Input Monitoring once more afterwards.

## [2.1.1] - 2026-12-28

### Fixed
- macOS: "Grant Access" replaces the outdated permission entry left by a previous version, always opens the right page in System Settings, and waits for you instead of going straight back to "Not granted".

## [2.1.0] - 2026-12-28

### Changed
- The shortest repeat interval is 50 ms (20 per second). Saved macros with a shorter one are raised to 50 ms.
- Changes are auto-saved to the profile in use, not always to Default, and that profile is reopened at the next launch.
- After an emergency stop, all macros start switched off.
- Macros never act on AutoMux itself; they wait until another app is in front.
- Hotkeys are ignored while the engine is off, and match their modifiers exactly (Ctrl+F no longer fires on Ctrl+Shift+F).
- Hotkeys must include a modifier. Macros saved with a bare key are switched off until they get a new one.
- Macros scoped to different apps are no longer reported as conflicting.
- Fonts come from the system; the app no longer contacts Google Fonts.

### Fixed
- macOS: Accessibility no longer shows "Granted" when only Input Monitoring is allowed, a state in which macOS silently discards every click and key press.
- macOS: hotkeys and the emergency stop work as soon as Input Monitoring is allowed.
- Windows: opening AutoMux twice brings the running copy forward instead of starting a second one.
- Repeating macros fire evenly, also while AutoMux is minimised or in the background.
- Held keys and buttons are tracked where they are injected and released on emergency stop and on quit.
- Holding a hotkey down no longer toggles its macro repeatedly.
- Editing a macro with several actions no longer discards all but the first.
- "Key Press" macros can no longer be created without choosing a key (they used to press "A").
- Profiles are written atomically, and an unreadable profile is never overwritten without a backup.
- Saving over or deleting a profile now asks first; the profile in use cannot be deleted.
- Key recording stops when its form closes or the window loses focus.
- Open edit forms keep focus while macros run.
- macOS: the hotkey listener restarts itself if the system disables it.
- Windows: injected keys carry scan codes and the extended-key flag; the permissions panel is hidden.

### Added
- Macros with several actions at once, each repeating or held down (for example, hold right click while left-clicking).
- Numpad keys, F13–F20 and, on macOS, forward delete.
- CI that runs the built app on macOS, Windows Server and Windows 11.
- Engine and macro states in words, natural sorting, readable app names, a refresh button in the app picker, keyboard operation throughout, and stronger text contrast.

## [1.2.0] - 2026-06-02

### Added
- **Accessibility Permission State Machine (Phase 5)**: Three-branch permission UI — Granted / Pending / Denied — with a 3-second polling loop that transitions state accurately after the system dialog resolves, preventing the UI from showing "Pending…" indefinitely after a deny.

### Fixed
- **CGEventTap Double-Spawn Race (CR-01)**: Added `TAP_STARTING` in-flight `AtomicBool` guard to `initialize_tap()`, preventing a second CGEventTap thread from being spawned during the reset window between a failed spawn and `TAP_INITIALIZED` clearing.
- **CGEventTap Armed on Permission Grant (RELY-06)**: `check_accessibility` IPC handler now arms the CGEventTap immediately when Accessibility is granted, eliminating the need for an app restart.
- **Profile Name Collision (CR-03)**: Profile names are now sanitized before being stored in `ProfileData`, so two names that resolve to the same filename no longer silently overwrite each other; empty sanitized names are rejected.
- **macOS Detection Regression (WR-02)**: Replaced deprecated `navigator.platform` (returns empty string in some Tauri WebView builds) with `navigator.userAgent` for reliable platform detection; prevents `bind_hotkey` from being silently skipped on macOS.
- **Accessibility UI Stuck on "Pending" (CR-02)**: `accessibilityPending` flag is now cleared unconditionally on any definitive poll response, not only on grant, so the "Grant Access" button reappears immediately after a deny.
- **Post-Unmount State Updates (WR-03)**: `handleRequestAccess` is guarded by a `cancelled` flag set in `onCleanup`, preventing stale state updates after component unmount.
- **cocoa Dependency Removed (BUILD-02)**: Removed the `cocoa` crate to eliminate the deprecated `block v0.1.6` transitive dependency and unblock clean Rust builds.
- **CI Universal Binary Verification**: Release workflow now checks the raw universal binary at `release/automux` instead of the cleaned `.app` bundle path, which is removed by `tauri-action` before the verification step runs.

## [1.1.0] - 2026-05-15

### Added
- **Advanced Triggering (Phase 7)**: Introduced "Latched" triggers, allowing support for both "Pulse" and "Hold" modes for intricate macro handling.
- **Process Detection Parity (Phase 8)**: Deployed system-native, push-based target app detection on macOS using `NSWorkspaceDidActivateApplicationNotification`, mirroring the Windows `SetWinEventHook` mechanism.

### Changed
- **$O(1)$ Hotkeys Lookups**: Extracted the trigger hotkey evaluation hot path into an $O(1)$ HashMap structure, removing mutex locks and reducing latency.
- **Zero Polling Reached**: Completely eliminated interval-based polling routines for application state. Engine stays fully idle at 0% CPU until pushed a context change notification.
- **Memory Safety Polished**: Audited and confirmed safe un-registration of `objc2` pointers preventing any memory leaks on macOS over extended uptimes.
