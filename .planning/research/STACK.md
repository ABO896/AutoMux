# Stack Research

**Domain:** Precision keyboard-trigger binding + app-settings persistence for a Tauri 2 + Rust + SolidJS desktop macro tool (AutoMux v2.1)
**Researched:** 2026-08-06
**Confidence:** HIGH (all version numbers pulled directly from the crates.io / npm registry JSON APIs and cross-checked against Apple's HIToolbox `Events.h`, Microsoft's official Win32 Virtual-Key Codes reference, and the `tauri-plugin-global-shortcut` docs.rs `Code`/`Modifiers` enum pages — not training-data recall)

## Headline Answer

**No new dependency is required to ship v2.1.** All four capabilities (symbol keys, modifier combos, modifier-required enforcement, settings persistence) are achievable by fixing and extending code the project already owns (`keymap.ts`, the Rust hotkey observer/registry, `ProfileManager`). One dependency (`tauri-plugin-global-shortcut` / `global-hotkey`) is a legitimate **future** escape valve if hand-fixing the combo-detection logic proves insufficient, but adopting it now would replace hardened, purpose-built machinery with a general-purpose one that is missing a safety property AutoMux specifically needs (see part (b) below). Recommendation: fix in place this milestone; keep the swap in your back pocket only if the same class of bug resurfaces after the targeted fix.

## Recommended Stack

### Core Technologies (no additions — extend existing)

| Technology | Version | Purpose | Why Recommended |
|------------|---------|---------|-----------------|
| `src/keymap.ts` (existing, hand-maintained) | n/a | `KeyboardEvent.code` → CGKeyCode/VK forward map + reverse display map | No maintained library exists for this exact mapping (see Alternatives Considered). Extend the existing forward map with the 11 missing punctuation entries; the reverse display map already has correct values — see Installation section for exact entries to add. |
| Existing Rust hotkey observer (`platform/macos/observer.rs`, `platform/windows/mod.rs`) + `HOTKEY_BINDINGS` registry | n/a | Global key observation, trigger matching, injected-event filtering | Already hardened over 3 rounds of bug-fixing in Phase 8/9 (dual-registry double-dispatch, stuck-input bypass, rebind rollback). The Windows "premature-commit" defect and macOS symbol gap are logic/data bugs in this code, not missing capabilities requiring a new crate. |
| `ProfileManager` pattern (`persistence.rs`) + `tokio::fs` + `serde_json` (all already dependencies) | already pinned in `Cargo.toml` | New `AppSettings` JSON persistence for the settings page | `ProfileManager::from_app_handle` already resolves the correct per-OS app-data directory via Tauri's own `app_handle.path().app_data_dir()` — add a sibling `SettingsManager` (or a method on `ProfileManager`) following the identical async-JSON-file pattern. Zero new dependencies. |

### Supporting Libraries — evaluated, not recommended for this milestone

| Library | Version (verified) | Purpose | Verdict |
|---------|---------|---------|-------------|
| `global-hotkey` (crates.io, tauri-apps) | **0.8.0** — published 2026-05-01, 26 versions since 2023-01, actively maintained | OS-native global hotkey registration (Carbon `RegisterEventHotKey` on macOS, `RegisterHotKey`/`WM_HOTKEY` on Windows) | Not this milestone. See part (b) analysis — would duplicate and structurally weaken machinery you already hardened. Keep as a documented fallback option. |
| `tauri-plugin-global-shortcut` (crates.io + npm `@tauri-apps/plugin-global-shortcut`) | **2.3.2** — both published 2026-05-28, official Tauri 2 plugin, wraps `global-hotkey` | JS+Rust API over `global-hotkey` for Tauri apps | Same verdict as above. Its `Code` enum is a genuinely nice reference (see part (a) note) even if you don't adopt the crate. |
| `tauri-plugin-store` (crates.io + npm) | **2.4.4** — both published 2026-07-18, official, actively maintained | JS-driven persistent key-value JSON store | Not recommended. AutoMux already has a working Rust-owned JSON persistence layer (`ProfileManager`); adding this plugin means running two different persistence philosophies (JS-triggered plugin store vs. Rust-actor-owned file writes) side by side for no capability gain. |
| `confy` (crates.io) | **2.0.0** — published 2025-10-27 | Struct-based zero-boilerplate config load/save | Not recommended. Same reasoning as `tauri-plugin-store` — a second persistence philosophy. Also pulls in `directories` transitively, which is itself redundant (see below). |
| `directories` (crates.io) | **6.0.0** — published 2025-01-12 | OS-correct config/cache/data directory resolution | Redundant. Tauri 2's own `tauri::Manager::path()` (`app_handle.path().app_data_dir()` / `.app_config_dir()`) already solves this, and `ProfileManager` already uses it. |
| `rdev` (crates.io) | **0.5.3** — published 2023-06-26 (~3 years stale) | Cross-platform global key/mouse listen+send | Do not use — see "What NOT to Use." |
| `device_query` (crates.io) | **4.0.1** — published 2025-07-21 | Polling-based on-demand keyboard/mouse state query | Wrong shape for this problem (poll, not event/registration-based); not evaluated further. |
| `keyboard-types` (crates.io, rust-windowing) | **0.8.3** — published 2025-10-02 (note: `global-hotkey` 0.8.0 itself pins `keyboard-types = "0.7"`, one minor behind current) | Defines a `Code`/`Modifiers` enum mirroring the W3C UI Events spec | Not recommended standalone. It gives you the *enum*, not the CGKeyCode/VK *conversion tables* — those live privately inside `global-hotkey`'s platform_impl modules and aren't exported as a reusable library. Depending on it alone buys you nothing you don't already have via `e.code` strings in TypeScript. |

## Detailed Findings by Question

### (a) Keycode tables — hand-maintain, no library exists

Searched npm for a maintained `KeyboardEvent.code` ↔ CGKeyCode/VK table:
- `keycode` / `keycode-js` — last published 5–6 years ago, and they map the legacy numeric `KeyboardEvent.keyCode`, not `event.code`; they don't cover CGKeyCode or VK at all.
- `native-keymap` (Microsoft/VS Code's package) — actively maintained (v3.3.9, published 2026-01-13), but it's a **native Node addon** that reports the *current OS keyboard layout's* character mapping (for IME/layout-aware shortcuts). It requires compiled native bindings — not usable inside a Tauri WebView's browser JS runtime — and it doesn't solve "give me CGKeyCode/VK for this `code` string" anyway.
- No crate on crates.io exports the macOS/Windows conversion tables as a public API either — they live as private `match` arms inside `global-hotkey`'s `platform_impl/macos` and `platform_impl/windows` modules.

**Verdict: hand-maintained table is the state of the art.** This is exactly what `keymap.ts` already does — the gap is coverage, not approach. Generate the missing entries from these three primary sources (all verified live this session):

**macOS (Apple `HIToolbox/Events.h`, verified against the `phracker/MacOSX-SDKs` mirror):**
```
kVK_ANSI_Equal        = 0x18 (24)   →  code: "Equal"
kVK_ANSI_Minus        = 0x1B (27)   →  code: "Minus"
kVK_ANSI_RightBracket = 0x1E (30)   →  code: "BracketRight"
kVK_ANSI_LeftBracket  = 0x21 (33)   →  code: "BracketLeft"
kVK_ANSI_Quote        = 0x27 (39)   →  code: "Quote"
kVK_ANSI_Semicolon    = 0x29 (41)   →  code: "Semicolon"
kVK_ANSI_Backslash    = 0x2A (42)   →  code: "Backslash"
kVK_ANSI_Comma        = 0x2B (43)   →  code: "Comma"
kVK_ANSI_Slash        = 0x2C (44)   →  code: "Slash"
kVK_ANSI_Period       = 0x2F (47)   →  code: "Period"
kVK_ANSI_Grave        = 0x32 (50)   →  code: "Backquote"
```
Note: `CGKEYCODE_TO_NAME` in the current `keymap.ts` **already contains the correct decimal values** for all 11 of these (24, 27, 30, 33, 39, 41, 42, 43, 44, 47, 50) — they were verified byte-for-byte against the header above. Only the **forward** `DOM_KEYCODE_TO_CGKEYCODE` map is missing these keys. This is a low-risk, data-only fix: copy the already-correct reverse-map values into the forward map under the matching `code` string.

**Windows (Microsoft `Winuser.h`, verified against the current Microsoft Learn reference, updated 2025-10-17):**
```
VK_OEM_1     = 0xBA  →  code: "Semicolon"     (US: ; :)
VK_OEM_PLUS  = 0xBB  →  code: "Equal"         (= +)
VK_OEM_COMMA = 0xBC  →  code: "Comma"         (, <)
VK_OEM_MINUS = 0xBD  →  code: "Minus"         (- _)
VK_OEM_PERIOD= 0xBE  →  code: "Period"        (. >)
VK_OEM_2     = 0xBF  →  code: "Slash"         (US: / ?)
VK_OEM_3     = 0xC0  →  code: "Backquote"     (US: ` ~)
VK_OEM_4     = 0xDB  →  code: "BracketLeft"   (US: [ {)
VK_OEM_5     = 0xDC  →  code: "Backslash"     (US: \ |)
VK_OEM_6     = 0xDD  →  code: "BracketRight"  (US: ] })
VK_OEM_7     = 0xDE  →  code: "Quote"         (US: ' ")
```
These have **zero entries** in `DOM_KEYCODE_TO_VK` and `VK_TO_NAME` today — this is a real gap, not just a forward/reverse asymmetry like macOS. Note Microsoft's own caveat: `VK_OEM_*` constants are **US-ANSI-layout-specific**; on non-US keyboards the physical key at that VK code can differ. This is a pre-existing constraint of the whole approach (the current table already assumes US ANSI QWERTY) — worth a one-line note in the phase plan, not a blocker.

**Authoritative spec for the `code` strings themselves:** W3C UI Events `KeyboardEvent.code` Values spec. Independently cross-verified via `tauri-plugin-global-shortcut`'s `Code` enum (docs.rs), which contains exactly this set: `Backquote`, `Backslash`, `BracketLeft`, `BracketRight`, `Comma`, `Equal`, `IntlBackslash`, `Minus`, `Period`, `Quote`, `Semicolon`, `Slash` — i.e. your target `code` strings are already the industry-standard ones; no naming ambiguity to resolve.

### (b) Native key capture — do not move capture out of the WebView; do not adopt `global-hotkey` this milestone

**Is the WebView swallowing symbol keys?** No evidence found that it is. `KeyboardEvent.code` reliably reports OEM/punctuation physical keys in both WKWebView (macOS) and WebView2 (Windows) — the gap traced above is entirely in the `code → native keycode` *translation table*, not in what the DOM delivers. `e.shiftKey`/`e.ctrlKey`/`e.altKey`/`e.metaKey` are also reliable for modifier state during capture. So there's no technical justification this milestone to move capture into native Rust — the excluded `Fn` key is correctly scoped out for the reason already stated in `PROJECT.md` (no DOM access to `Fn`, and it's firmware-level on most Windows laptops), and that's the *only* case where native capture would actually buy something.

**Rust crates surveyed for global shortcut registration / key capture:**

| Crate | Version | Last published | Maintenance | Symbols + combos, both OS? | Coexists with existing CGEventTap/WH_KEYBOARD_LL? |
|-------|---------|-----------------|-------------|------------------------------|----------------------------------------------------|
| `global-hotkey` (tauri-apps) | 0.8.0 | 2026-05-01 | Active — official Tauri org crate, 26 releases since 2023 | Yes — `Code`/`Modifiers` enums cover the full W3C set; only `ALT`/`SHIFT`/`CONTROL`/`SUPER` are usable as *registration* modifiers (matches OS hotkey-registration constraints on both platforms, which is a sane fit for "require a modifier") | Technically yes (separate registration mechanism), but see risk below |
| `tauri-plugin-global-shortcut` | 2.3.2 | 2026-05-28 | Active — official, JS+Rust wrapper over `global-hotkey` | Same as above | Same as above |
| `rdev` | 0.5.3 | 2023-06-26 | Stale (~3 years, no releases since). Community fork `rdevin` exists specifically because of this lapse. | Partial — cross-platform listen/send, but abandoned upstream | N/A — not recommended regardless |
| `device_query` | 4.0.1 | 2025-07-21 | Reasonably maintained but wrong shape — polling API, not event/registration-based | N/A | N/A — doesn't fit the trigger-registration use case |

**Why NOT to swap the trigger engine to `global-hotkey` this milestone**, even though it is well-maintained and would look like the "correct" cross-platform answer on paper:

1. **It uses a fundamentally different, OS-native mechanism** — Carbon `RegisterEventHotKey`/`InstallEventHandler` on macOS (confirmed by reading `global-hotkey`'s `src/platform_impl/macos/mod.rs` from the `tauri-apps/global-hotkey` repo) and `RegisterHotKey`/`WM_HOTKEY` on a hidden window on Windows (confirmed from `src/platform_impl/windows/mod.rs`). These structurally *cannot* "premature-commit" on a partial combo the way a raw low-level-hook keydown stream can, because the OS atomically matches the full registered combo before ever notifying the app. This is architecturally the *right* fix for the Windows premature-commit defect in principle.
2. **But it loses a safety property the codebase already fought for.** AutoMux's Windows architecture doc explicitly notes `WH_KEYBOARD_LL global keyboard hook with injected-event filtering` — i.e., the low-level hook inspects `LLKHF_INJECTED` to tell AutoMux's own `SendInput`-injected keystrokes apart from real user keystrokes, preventing a macro's own injected trigger-key press from re-firing itself. `RegisterHotKey`/`WM_HOTKEY` and Carbon's `RegisterEventHotKey` have **no equivalent "this was synthetic" flag** — they fire uniformly for both user-typed and programmatically-injected input. Swapping the trigger-detection engine to `global-hotkey` risks reintroducing a self-triggering feedback loop class of bug that this exact codebase already solved via the low-level hook path (see the "single consolidated HOTKEY_BINDINGS registry" and emergency-stop-deadlock fixes in `PROJECT.md`'s Key Decisions). This is a materially higher-risk swap than the milestone's stated scope of "fix trigger binding," not a drop-in.
3. **It would duplicate, not simplify, machinery you've already hardened three times** (dual-registry double-dispatch, stuck-input `HoldRelease` bypass, hotkey-rebind rollback — all closed in Phase 8/9). The actual v2.1 defects (symbol gap, Windows premature-commit, no modifier-required enforcement) are each independently fixable as targeted patches to the existing observer/registry code, with no architecture change.

**Recommendation:** Fix the existing WH_KEYBOARD_LL/CGEventTap-based combo-detection logic directly (the premature-commit bug is very likely a "fires on first non-modifier keydown without checking currently-held modifier state" bug in the Rust observer or the frontend `KeyCaptureField`, not a missing capability). Use `tauri-plugin-global-shortcut`'s `Code` enum purely as a **naming reference** to confirm your `code` strings match the industry-standard set (they do — see part (a)). If, after the targeted fix, Windows combo detection is still unreliable, `global-hotkey`/`tauri-plugin-global-shortcut` is the documented fallback — but budget it as its own phase with an explicit injected-event-feedback-loop test, not a quick swap.

### (c) Settings persistence — reuse `ProfileManager`'s pattern, no new dependency

`ProfileManager` (`persistence.rs`) already does exactly what an app-settings page needs: resolves the correct per-OS data directory via `app_handle.path().app_data_dir()` (Tauri 2's built-in path resolver — not the `directories` crate, and not needed), creates a subdirectory synchronously at startup, and does async `tokio::fs` + `serde_json` read/write with sanitized filenames. The **same pattern**, not a new plugin, is the right shape for app-level settings:

- Add an `AppSettings` struct (`Serialize`/`Deserialize`, `#[serde(default)]` fields for forward compatibility) with the first field being `exclude_self_from_targeting: bool` (or similar) for the self-exclusion requirement.
- Add a `settings.json` file (sibling to the `profiles/` directory, e.g. `app_data_dir().join("settings.json")`) and a small `SettingsManager` (or a couple of methods bolted onto `ProfileManager` if you'd rather not introduce a second struct) following the identical `from_app_handle` → `load`/`save` async pattern already proven in `persistence.rs`.
- Wire it into the IPC layer the same way existing profile commands are wired (`snake_case` command, `Intent`-mediated if settings need to affect `StateActor` behavior — e.g. self-exclusion needs to be checked wherever target-app selection happens, which is `StateActor`-owned logic, so this likely *does* want an `Intent` variant rather than being purely a settings-page-local concern).

**Do not add** `tauri-plugin-store` (duplicate persistence philosophy — JS-driven plugin store vs. your existing Rust-actor-owned files), `confy` (same problem, plus pulls in `directories` transitively), or `directories` standalone (Tauri's own path resolver already covers this and `ProfileManager` already uses it).

## Installation

No `npm install` or `cargo add` needed for this milestone's stack. All work is additive code in existing modules:

```bash
# No new frontend dependencies.
# No new Rust dependencies (tokio, serde, serde_json, uuid already present in Cargo.toml).

# If — and only if — a future phase decides the Windows combo-detection
# bug requires the OS-native fallback, this is the exact pin to use:
# cargo add global-hotkey@0.8.0
# cargo add tauri-plugin-global-shortcut@2.3.2
# npm install @tauri-apps/plugin-global-shortcut@2.3.2
```

## Alternatives Considered

| Category | Recommended | Alternative | Why Not (this milestone) |
|----------|-------------|-------------|---------|
| Symbol/combo keycode mapping | Extend hand-maintained `keymap.ts` | `keycode`/`keycode-js` (npm) | 5–6 years stale; map legacy `keyCode` numbers, not `code` strings; no CGKeyCode/VK output at all |
| Symbol/combo keycode mapping | Extend hand-maintained `keymap.ts` | `native-keymap` (npm, VS Code's package) | Actively maintained but solves a different problem (live OS layout introspection via native Node binding); can't run in a Tauri WebView JS context |
| Trigger detection engine | Fix existing CGEventTap/WH_KEYBOARD_LL + registry | `global-hotkey` / `tauri-plugin-global-shortcut` | Loses injected-event filtering (`LLKHF_INJECTED` equivalent) that prevents macro-triggered self-firing; replaces hardened code with unhardened-for-this-codebase code; scope mismatch for a "fix binding" milestone |
| Settings persistence | Extend `ProfileManager` pattern | `tauri-plugin-store` | Second, JS-driven persistence philosophy alongside the existing Rust-actor-owned one; no capability `ProfileManager`'s pattern lacks |
| Settings persistence | Extend `ProfileManager` pattern | `confy` | Same duplication problem; also drags in `directories` |
| Settings path resolution | `app_handle.path().app_data_dir()` (already used) | `directories` crate | Tauri 2 already solves this natively; `ProfileManager` already uses it |

## What NOT to Use

| Avoid | Why | Use Instead |
|-------|-----|--------------|
| `rdev` | Last published 2023-06-26 (~3 years stale as of this research); community already forked it (`rdevin`) specifically to route around the maintenance lapse. Also would duplicate global-hotkey/CGEventTap functionality you already own. | Nothing — not needed for this milestone. If OS-native hotkey registration is ever adopted, use `global-hotkey` (actively maintained, official Tauri org crate), not `rdev`. |
| `device_query` | Polling-based ("query on demand"), wrong shape for event-driven trigger detection; would sit awkwardly next to the existing hook/tap-based observer architecture. | Existing CGEventTap/WH_KEYBOARD_LL observer |
| `tauri-plugin-store` | Duplicates `ProfileManager`'s existing, working Rust-owned JSON persistence with a second, JS-driven one; no reliability or capability gain for a single boolean-flag settings page | Extend `ProfileManager`'s pattern |
| `confy` | Same duplication problem as `tauri-plugin-store`; also transitively pulls in `directories`, itself redundant | Extend `ProfileManager`'s pattern |
| `directories` crate | Tauri 2's `Manager::path()` already resolves per-OS app-data/config dirs; `ProfileManager` already demonstrates this working correctly in production | `app_handle.path().app_data_dir()` / `.app_config_dir()` |
| `keyboard-types` crate standalone | Gives you the `Code`/`Modifiers` *enum* but not the CGKeyCode/VK *conversion tables* (those are private inside `global-hotkey`'s platform impls) — adds a dependency for zero net capability over what `event.code` strings in TypeScript already give you | Keep using `event.code` strings directly; reference `tauri-plugin-global-shortcut`'s public `Code` enum docs (no dependency needed) purely to confirm naming |
| `global-hotkey` / `tauri-plugin-global-shortcut` (**for this milestone specifically**) | Would silently drop the injected-event-filtering safety property (`LLKHF_INJECTED`-style check) the existing WH_KEYBOARD_LL hook provides, risking a macro-triggers-itself feedback loop class of bug; scope mismatch for a targeted-bugfix milestone | Fix the existing observer/registry combo-detection logic; keep this crate as a documented fallback if the targeted fix doesn't hold |

## Stack Patterns by Variant

**If the targeted fix to the existing WH_KEYBOARD_LL combo-detection logic does not fully resolve the Windows premature-commit defect after a real fix attempt:**
- Escalate to `global-hotkey` 0.8.0 / `tauri-plugin-global-shortcut` 2.3.2 as its own phase (not folded into this one)
- Explicitly design and test for the injected-event feedback-loop risk called out above before shipping
- This would let the existing WH_KEYBOARD_LL hook drop back to pure input-injection-adjacent duties (or be retired) while `global-hotkey` owns trigger registration — a bigger, deliberate architecture change, not a quick add

**If a future milestone needs non-US keyboard layout support for OEM keys:**
- The `VK_OEM_*` / `kVK_ANSI_*` physical-position mapping used here is US-ANSI-specific by definition (both vendors document this)
- At that point, revisit `native-keymap`-style live layout introspection — but that's out of scope for v2.1's stated goals

## Version Compatibility

| Package A | Compatible With | Notes |
|-----------|------------------|-------|
| `global-hotkey@0.8.0` | `tauri@2` (workspace uses Tauri 2 throughout) | MSRV raised to 1.71 as of the objc2 0.6 update in this crate — compatible with the project's existing `objc2 = "0.6.4"` pin in `Cargo.toml`, so no toolchain conflict if adopted later |
| `global-hotkey@0.8.0` | `keyboard-types@0.7` (its own pin) | Note: crates.io's current `keyboard-types` release is 0.8.3; `global-hotkey` 0.8.0 is one minor behind. Not a blocker (semver-compatible `Code`/`Modifiers` surface), just worth knowing if you ever cross-reference the enum against the latest `keyboard-types` docs directly instead of `tauri-plugin-global-shortcut`'s re-export. |
| `tauri-plugin-global-shortcut@2.3.2` (Rust) | `@tauri-apps/plugin-global-shortcut@2.3.2` (npm) | Versions are in lockstep (both published 2026-05-28) — standard for official Tauri plugins, matches the existing `@tauri-apps/plugin-opener` pairing already in this project's `package.json`/`Cargo.toml` |

## Sources

- `https://crates.io/api/v1/crates/<name>` JSON API — direct registry data for `global-hotkey`, `tauri-plugin-global-shortcut`, `device_query`, `rdev`, `tauri-plugin-store`, `confy`, `directories`, `keyboard-types` (version, publish date, repository) — fetched live this session, HIGH confidence (primary source)
- `https://registry.npmjs.org/<name>` JSON API — `@tauri-apps/plugin-global-shortcut`, `@tauri-apps/plugin-store`, `native-keymap`, `keycode`, `w3c-keyname` version/publish-date confirmation — HIGH confidence (primary source)
- `https://docs.rs/tauri-plugin-global-shortcut/latest/tauri_plugin_global_shortcut/enum.Code.html` and `enum.Modifiers.html` (docs.rs, live-rendered) — confirmed `Code` enum values and supported registration modifiers — HIGH confidence (primary source)
- `https://raw.githubusercontent.com/tauri-apps/global-hotkey/dev/src/platform_impl/{macos,windows}/mod.rs` (GitHub raw source, via GitHub Contents API) — confirmed macOS uses Carbon `RegisterEventHotKey`/`InstallEventHandler` + a separate `CGEventTapCreate` for `SystemDefined` events, and Windows uses `RegisterHotKey`/`WM_HOTKEY` on a hidden window — HIGH confidence (primary source, current `dev` branch)
- `https://raw.githubusercontent.com/phracker/MacOSX-SDKs/master/.../HIToolbox.framework/.../Events.h` — verified `kVK_ANSI_*` hex values for all 11 missing macOS symbol keys — HIGH confidence (primary source mirror of Apple SDK header)
- `https://learn.microsoft.com/en-us/windows/win32/inputdev/virtual-key-codes` (Microsoft Learn, `Winuser.h` reference, page dated 2025-10-17) — verified all `VK_OEM_*` hex values — HIGH confidence (primary/official source)
- WebSearch queries on `rdev`, `global-hotkey`, `tauri-plugin-global-shortcut`, `device_query` maintenance status — MEDIUM confidence, used only to identify candidates before verifying each against the registry APIs above

---
*Stack research for: AutoMux v2.1 "Precision Binding & Targeting"*
*Researched: 2026-08-06*
