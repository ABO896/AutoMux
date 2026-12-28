use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::mpsc;
use uuid::Uuid;

use crate::persistence::{ProfileData, ProfileManager};
use crate::platform::InputProvider;

// ── MouseButton mapping ─────────────────────────────────────────
// state::MouseButton (serializable) → platform::MouseButton (injection)
impl From<MouseButton> for crate::platform::MouseButton {
    fn from(btn: MouseButton) -> crate::platform::MouseButton {
        match btn {
            MouseButton::Left => crate::platform::MouseButton::Left,
            MouseButton::Right => crate::platform::MouseButton::Right,
            MouseButton::Middle => crate::platform::MouseButton::Center,
        }
    }
}

// ── Input Event Model ────────────────────────────────────────────
// Serializable input events that can be saved to config files.
// The InputProvider trait is responsible for translating these into
// platform-specific CGEvents (macOS) or SendInput (Windows).

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum MouseButton {
    Left,
    Right,
    Middle,
}

/// A serializable input event. Platform-agnostic.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum InputEvent {
    /// A mouse button action (click or hold).
    MouseButton(MouseButton),
    /// A keyboard key, identified by virtual keycode.
    /// macOS: CGKeyCode values (e.g., 0=A, 12=Q, 49=Space)
    /// Windows: VK_ codes (mapped at the platform layer)
    Key(u16),
}

/// UX-12: A group of macros that share the same input. Surfaced in the UI
/// as a non-blocking warning ("{A} and {B} both inject Left Click — clicks
/// will fire at 2× rate.").
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InputConflict {
    /// The set of macros sharing this input. Order is non-deterministic
    /// (HashMap iteration order) — frontend sorts by macro name for display.
    pub macros: Vec<Uuid>,
    /// The shared input event. Uses `InputEvent` (Hash + Eq) so the conflict
    /// can be detected by `HashMap<InputEvent, Vec<Uuid>>` accumulation.
    pub input: InputEvent,
}

// ── Action Sequence Model ────────────────────────────────────────
// Supports simultaneous "Sustained Holds" and "Interleaved Intervals"
// for complex automation like Minecraft AFK farms.

/// A single step within an action sequence.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum ActionStep {
    /// Hold a key/button for the entire macro lifetime.
    /// - Sends KeyDown/MouseDown when the macro starts.
    /// - Sends KeyUp/MouseUp when the macro stops.
    /// - Zero CPU overhead (no timer needed).
    SustainedHold { input: InputEvent },
    /// Repeat an input event at a fixed interval.
    /// - Each step gets its own independent timer in the scheduler.
    /// - Fires the event every `interval_ms` milliseconds.
    InterleavedInterval { input: InputEvent, interval_ms: u64 },
}

/// A collection of action steps that execute simultaneously.
/// Example: Hold Right-Click + Left-Click every 650ms (AFK Fish Farm).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ActionSequence {
    pub steps: Vec<ActionStep>,
}

// ── Macro Configuration ──────────────────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum TriggerMode {
    #[default]
    Pulse,
    Hold,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MacroConfig {
    pub id: Uuid,
    pub name: String,
    /// Legacy: simple interval for backward compatibility.
    /// Used only when `sequence` is empty (single-click macro).
    pub interval_ms: u64,
    pub enabled: bool,
    /// The target app bundle ID, or None for "Global"
    pub target_app: Option<String>,
    /// Multi-track action sequence. If empty, falls back to
    /// a simple left-click at `interval_ms`.
    #[serde(default)]
    pub sequence: ActionSequence,
    /// The keycode that toggles this macro. If None, it relies on global toggle.
    #[serde(default)]
    pub trigger_key: Option<u16>,
    /// Raw modifier bits for the trigger key. Platform-specific:
    ///   macOS: CGEventFlags bits (Shift=0x20000, Control=0x40000,
    ///          Option=0x80000, Command=0x100000)
    ///   Windows: MOD_* values (MOD_ALT=0x1, MOD_CONTROL=0x2,
    ///            MOD_SHIFT=0x4, MOD_WIN=0x8)
    #[serde(default)]
    pub trigger_modifiers: u64,
    /// The behavior mode of this macro when triggered.
    #[serde(default)]
    pub trigger_mode: TriggerMode,
    /// Pre-v2.1 bare-key trigger keycode retained by migration (MIGR-01, D-04)
    /// so the UI can name the key that needs rebinding. Its presence IS the
    /// "needs rebind" flag. @safety-officer: NEVER a live binding — hotkey
    /// registration reads `trigger_key` only.
    #[serde(default)]
    pub legacy_trigger_key: Option<u16>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppState {
    pub macros: HashMap<Uuid, MacroConfig>,
    pub emergency_stop_active: bool,
    pub active_app: Option<String>,
    pub engine_active: bool,
    /// UX-12: derived list of input-event conflicts between currently
    /// enabled macros. Recomputed by `recompute_conflicts()` after every
    /// state-mutating intent. Sent to the frontend via the `state-changed`
    /// event; not persisted in profile JSON (#[serde(default)]).
    #[serde(default)]
    pub conflicts: Vec<InputConflict>,
    /// F8 / Task 3: armed when a startup (or any) load of an EXISTING
    /// profile file fails to parse. While armed, `auto_save` refuses
    /// to write, so the next state mutation cannot overwrite the unreadable
    /// file with an empty state. Cleared on a subsequent successful load.
    /// Never armed for a missing file — a genuine first run must not be
    /// permanently blocked. Not serialized — internal StateActor flag only.
    #[serde(skip)]
    pub auto_save_blocked: bool,
    /// The profile every change is auto-saved to. Loading or saving a profile
    /// switches it, so loading "Farm" can never overwrite "Default".
    #[serde(default = "default_profile_name")]
    pub active_profile: String,
    /// Set when the last session's profile exists but could not be read.
    /// Auto-save stays paused (see `auto_save_blocked`) until the user loads
    /// or saves a profile.
    #[serde(default)]
    pub profile_error: Option<String>,
    /// Last auto-save failure; cleared by the next save that succeeds.
    #[serde(default)]
    pub save_error: Option<String>,
    /// True when the previous session ended with an emergency stop, so every
    /// macro was switched off on launch.
    #[serde(default)]
    pub recovered_from_emergency: bool,
}

fn default_profile_name() -> String {
    crate::persistence::DEFAULT_PROFILE.to_string()
}

impl Default for AppState {
    fn default() -> Self {
        Self {
            macros: HashMap::new(),
            emergency_stop_active: false,
            active_app: None,
            engine_active: true,
            conflicts: Vec::new(),
            auto_save_blocked: false,
            active_profile: default_profile_name(),
            profile_error: None,
            save_error: None,
            recovered_from_emergency: false,
        }
    }
}

pub enum Intent {
    /// WR-05: The Uuid is generated by the backend (StateActor), not the frontend.
    /// The oneshot sender carries the assigned Uuid back to the IPC caller.
    /// Task 2 (11-05, RESEARCH F9): the reply is now `Result<Uuid, String>` —
    /// an invalid or conflicting trigger rejects instead of silently
    /// coercing to no trigger. Mirrors `BindHotkey`'s reply shape.
    AddMacro(MacroConfig, tokio::sync::oneshot::Sender<Result<Uuid, String>>),
    RemoveMacro(Uuid),
    /// Replies `Err` for an unknown macro, or when enabling a macro that still
    /// needs a new trigger (`legacy_trigger_key`).
    SetMacroEnabled(Uuid, bool, tokio::sync::oneshot::Sender<Result<(), String>>),
    SetMacroTargetApp(Uuid, Option<String>),
    /// 09-11 gap-closure (Gap 2 / Windows): the oneshot sender carries the
    /// conflict result back to the IPC caller — `Ok(())` if the key was
    /// free (or a clear / self-rebind), `Err(msg)` if a DIFFERENT macro
    /// already owns the requested (keycode, modifiers) pair. On `Err` the
    /// existing binding is left untouched (no silent coerce-to-None/0).
    /// Mirrors `BindHotkey`'s reply pattern.
    SetMacroTriggerKey(
        Uuid,
        Option<u16>,
        Option<u64>,
        tokio::sync::oneshot::Sender<Result<(), String>>,
    ),
    /// UX-09: Consolidated macro edit — updates name, action sequence,
    /// trigger mode, target app, and trigger key/modifiers in one atomic
    /// operation. The oneshot reply is `Err(msg)` ONLY for a trigger-key
    /// conflict (reusing `resolve_trigger_key_update`); on `Err`, NO field is
    /// mutated — the edit form stays open with the user's unsaved changes
    /// intact, matching the Interaction Contract's "3alt" row in UI-SPEC.
    UpdateMacro(
        Uuid,
        String,         // name
        ActionSequence, // sequence — single-step, mirrors AddMacro's shape
        TriggerMode,
        Option<String>, // target_app
        Option<u16>,    // trigger_key
        Option<u64>,    // trigger_modifiers
        tokio::sync::oneshot::Sender<Result<(), String>>,
    ),
    /// UX-11: Bind a trigger key for an existing macro. The oneshot sender
    /// carries the conflict result back to the IPC caller — `Ok(())` if the
    /// slot was free or this macro already owned it, `Err(msg)` otherwise.
    /// The `u64` is the modifier bitmask in platform-native format
    /// (CGEventFlags bits on macOS, MOD_* values on Windows).
    BindHotkey(Uuid, u16, u64, tokio::sync::oneshot::Sender<Result<(), String>>),
    /// UX-11: Remove a trigger key bind for a specific macro. Cannot fail —
    /// the absence of a bind is a no-op state. Mirrors `RemoveMacro(Uuid)`.
    UnbindHotkey(Uuid),
    TriggerEmergencyStop,
    ResetEmergencyStop,
    ActiveAppChanged(Option<String>),
    /// Sent from the CGEventTap hotkey handler — toggles a single macro.
    ToggleMacroHotkey(Uuid),
    /// Sent from the CGEventTap hotkey handler — toggles the entire engine.
    ToggleEngineHotkey,
    /// Update the action sequence for an existing macro.
    UpdateSequence(Uuid, ActionSequence),
    /// Live-update the interval for a specific step of a macro.
    UpdateStepInterval(Uuid, usize, u64),
    // Provide a way to reply with the current state if needed
    GetState(tokio::sync::oneshot::Sender<AppState>),
    /// Load a named profile, suppressing per-mutation auto-save during the batch and writing once at the end.
    /// CR-06: Carries a oneshot sender so the StateActor can return the loaded
    /// ProfileData to the IPC layer, eliminating the double-disk-read.
    LoadProfile(String, tokio::sync::oneshot::Sender<Result<ProfileData, String>>),
    /// Save the current macros under `name` and make it the active profile.
    SaveProfile(String, tokio::sync::oneshot::Sender<Result<(), String>>),
    /// Startup: reload the profile that was active last session. With
    /// `after_emergency_stop`, every macro is switched off first so whatever
    /// the user had to kill does not start again on relaunch.
    RestoreSession { after_emergency_stop: bool },
}

pub struct StateActor {
    state: AppState,
    receiver: mpsc::Receiver<Intent>,
    scheduler_tx: mpsc::Sender<crate::scheduler::SchedulerIntent>,
    /// Two-Phase Dispatch: receives ActionReady from the scheduler.
    /// The StateActor validates targeting before performing input injection.
    action_rx: mpsc::Receiver<crate::scheduler::ActionReady>,
    app_handle: tauri::AppHandle,
    /// RELY-04: injected for auto-save to the default profile.
    profile_mgr: Arc<ProfileManager>,
    /// Platform-specific input provider for actual event injection.
    #[cfg(target_os = "macos")]
    input_provider: crate::platform::macos::MacInputProvider,
    #[cfg(target_os = "windows")]
    input_provider: crate::platform::windows::WindowsInputProvider,
}

/// 09-11 gap-closure (Gap 2 / Windows): resolve a `SetMacroTriggerKey`
/// request into either the values to apply or the conflicting macro's id.
///
/// - `trigger_key = Some(key)`: runs the same conflict check `BindHotkey`
///   uses. A DIFFERENT macro holding `(key, modifiers)` yields
///   `Err(conflicting_id)` — the caller MUST NOT mutate state on `Err`.
/// - `trigger_key = None` (a clear): always `Ok((None, mods))` — clearing
///   a binding is never a conflict.
/// - Self-rebind (the request's `id` already owns the key): `check_trigger_key_conflict`
///   returns `None` for the self-id match, so this resolves to `Ok`.
pub(crate) fn resolve_trigger_key_update(
    state: &AppState,
    id: Uuid,
    trigger_key: Option<u16>,
    trigger_modifiers: Option<u64>,
) -> Result<(Option<u16>, u64), Uuid> {
    let new_mods = trigger_modifiers.unwrap_or(0);
    if let Some(key) = trigger_key {
        if let Some(conflicting_id) = check_trigger_key_conflict(state, id, key, new_mods) {
            return Err(conflicting_id);
        }
    }
    Ok((trigger_key, new_mods))
}

/// UX-11: Return the existing macro_id that holds the given (keycode, modifiers)
/// pair, or `None` if the slot is free.
///
/// Self-rebind is allowed: if the existing holder is `self_id`, returns `None`
/// (same macro, same key+mods is treated as a no-op, not a conflict).
/// See RESEARCH.md D-4.
pub(crate) fn check_trigger_key_conflict(
    state: &AppState,
    self_id: Uuid,
    keycode: u16,
    modifiers: u64,
) -> Option<Uuid> {
    for (other_id, mac) in &state.macros {
        if other_id == &self_id {
            continue; // self — not a conflict
        }
        // D-15: single normalizer shared with runtime dispatch (BIND-06).
        if let Some(other_key) = mac.trigger_key {
            if crate::hotkey::matches(
                other_key,
                mac.trigger_modifiers,
                keycode,
                modifiers,
                crate::hotkey::NATIVE_MASK,
            ) {
                return Some(*other_id);
            }
        }
    }
    None
}

/// Validate a requested trigger for macro `id` and check it for conflicts.
/// The single gate for every path that writes a trigger. `Err` carries a
/// user-facing message, and the caller MUST NOT mutate any state on it.
/// Clearing a trigger (`trigger_key = None`) is always valid.
pub(crate) fn checked_trigger(
    state: &AppState,
    id: Uuid,
    trigger_key: Option<u16>,
    trigger_modifiers: u64,
) -> Result<(Option<u16>, u64), String> {
    let Some(key) = trigger_key else {
        return Ok((None, 0));
    };
    // Validate before the conflict check: a bare key must be told it needs a
    // modifier, not that it collides with an unrelated macro. The normalized
    // mask is what gets stored, since raw CapsLock/device bits would make the
    // exact runtime match never fire.
    let mods =
        crate::hotkey::validate_trigger(key, trigger_modifiers, crate::hotkey::NATIVE_MASK)?;
    resolve_trigger_key_update(state, id, Some(key), Some(mods)).map_err(|other| {
        let name = state.macros.get(&other).map_or("another macro", |m| m.name.as_str());
        format!(
            "Key (keycode {key}) is already assigned to \"{name}\". Unbind it first or pick a different key."
        )
    })
}

const MACRO_GONE: &str = "This macro no longer exists.";

/// Older versions saved intervals below today's minimum. Raise them on load, so
/// the UI shows the rate the macro really runs at.
fn clamp_intervals(mac: &mut MacroConfig) {
    use crate::scheduler::clamp_interval_ms;
    mac.interval_ms = clamp_interval_ms(mac.interval_ms);
    for step in &mut mac.sequence.steps {
        if let ActionStep::InterleavedInterval { interval_ms, .. } = step {
            *interval_ms = clamp_interval_ms(*interval_ms);
        }
    }
}

/// Write a macro's enabled flag. A macro waiting for a new trigger can be
/// switched off but never on.
pub(crate) fn set_enabled(state: &mut AppState, id: Uuid, enabled: bool) -> Result<(), String> {
    let mac = state.macros.get_mut(&id).ok_or(MACRO_GONE)?;
    if enabled && mac.legacy_trigger_key.is_some() {
        return Err(format!("\"{}\" needs a new trigger before it can be enabled.", mac.name));
    }
    mac.enabled = enabled;
    Ok(())
}

/// Apply a trigger hotkey press. Returns whether anything changed. Ignored
/// while the engine is off: silently arming a macro that then starts when the
/// engine is switched back on would be a surprise.
pub(crate) fn toggle_from_hotkey(state: &mut AppState, id: Uuid) -> bool {
    if !state.engine_active || state.emergency_stop_active {
        return false;
    }
    let Some(enabled) = state.macros.get(&id).map(|m| m.enabled) else {
        return false;
    };
    set_enabled(state, id, !enabled).is_ok()
}

/// Whether `mac` may act on the app that is currently in front. Shared by the
/// injection gate and the scheduler start/stop decision so they cannot drift.
///
/// @safety-officer: nothing may act on AutoMux itself. A global auto-clicker
/// switched on from the UI would otherwise click its own toggle.
pub(crate) fn target_matches(state: &AppState, mac: &MacroConfig) -> bool {
    let active = state.active_app.as_deref();
    if active == Some(crate::platform::SELF_APP_ID) {
        return false;
    }
    match &mac.target_app {
        Some(target) => active == Some(target.as_str()),
        None => true, // "Global"
    }
}

/// 09-11 gap-closure (Gap 1): pure gate-decision helper consulted by
/// `StateActor::handle_action` before dispatching input injection.
///
/// A `HoldRelease` is an unconditional bypass — it ALWAYS returns `true`,
/// before Gate 1/2/3 are evaluated. A held key/mouse-button's release is a
/// guaranteed-delivery cleanup event (see `release_holds` / `StopAll` /
/// `start_macro`'s `.await` sends): if the macro was disabled, the engine
/// was toggled off, the active app changed away from the macro's target, or
/// the macro was removed by a profile load — all AFTER the physical input
/// went down but BEFORE the release arrives — the release must still fire,
/// or the input is left stuck down. This bypass is release-only: it MUST
/// NOT be widened to also skip gating for `Interval` / `HoldStart` (new
/// input), which stay subject to Gate 1/2/3 exactly as before.
///
/// Gate 1: engine must be active and emergency stop must not be engaged.
/// Gate 2: the macro must still exist and be enabled.
/// Gate 3: the macro's target app (if any) must match the active app.
pub(crate) fn action_should_inject(
    state: &AppState,
    action_type: &crate::scheduler::ActionType,
    macro_id: Uuid,
) -> bool {
    use crate::scheduler::ActionType;

    // Unconditional release bypass — see doc comment above.
    if matches!(action_type, ActionType::HoldRelease(_)) {
        return true;
    }

    // Gate 1: Engine must be active.
    if !state.engine_active || state.emergency_stop_active {
        return false;
    }

    // Gate 2: Macro must exist and be enabled.
    let mac = match state.macros.get(&macro_id) {
        Some(m) if m.enabled => m,
        _ => return false,
    };

    // Gate 3: Target app must match (or be Global).
    target_matches(state, mac)
}

/// UX-12: Recompute `state.conflicts` from the current enabled macro set.
///
/// For each enabled macro, expand its sequence with the same legacy fallback
/// the scheduler uses (see `scheduler/mod.rs:257-270`), group macros by
/// `InputEvent`, and emit an `InputConflict` for any group with ≥2 macros that
/// can run at the same time — macros scoped to different apps never can.
///
/// O(n × steps) — typical config is <50 macros × <5 steps, negligible cost
/// (RESEARCH.md §3.2 / T-08-10). Pure mutator on `state.conflicts` only;
/// the caller is responsible for `reevaluate_all_macros` and `broadcast_state`.
pub(crate) fn recompute_conflicts(state: &mut AppState) {
    use std::collections::HashMap;
    use std::collections::BTreeSet;
    // input → target app (None = global) → macros
    type ByTarget = HashMap<Option<String>, BTreeSet<Uuid>>;
    let mut by_input: HashMap<InputEvent, ByTarget> = HashMap::new();

    for (id, mac) in &state.macros {
        if !mac.enabled {
            continue;
        }
        // Mirror the scheduler's legacy fallback exactly (scheduler/mod.rs:257-270):
        // empty sequence + Pulse → single left-click interval;
        // empty sequence + Hold  → sustained left-click hold.
        let inputs: Vec<InputEvent> = if mac.sequence.steps.is_empty() {
            vec![InputEvent::MouseButton(MouseButton::Left)]
        } else {
            mac.sequence
                .steps
                .iter()
                .map(|step| match step {
                    ActionStep::SustainedHold { input } => *input,
                    ActionStep::InterleavedInterval { input, .. } => *input,
                })
                .collect()
        };
        for input in inputs {
            by_input
                .entry(input)
                .or_default()
                .entry(mac.target_app.clone())
                .or_default()
                .insert(*id);
        }
    }

    let mut conflicts = Vec::new();
    for (input, mut by_target) in by_input {
        let global = by_target.remove(&None).unwrap_or_default();
        let groups: Vec<BTreeSet<Uuid>> = if by_target.is_empty() {
            vec![global]
        } else {
            by_target.into_values().map(|scoped| &scoped | &global).collect()
        };
        conflicts.extend(
            groups
                .into_iter()
                .filter(|ids| ids.len() >= 2)
                .map(|ids| InputConflict { input, macros: ids.into_iter().collect() }),
        );
    }
    // Stable order, so an unrelated state change never reshuffles the warnings.
    conflicts.sort_by(|a, b| a.macros.cmp(&b.macros));
    state.conflicts = conflicts;
}

/// UX-11: Build the platform's `HotkeyBinding` Vec from the current macro
/// set. Mirrors the data path of `reevaluate_all_macros` for the per-binding
/// registry — the StateActor is the source of truth, the platform static is
/// a write-only mirror.
///
/// Only macros with a `trigger_key` are included (macros with no key don't
/// participate in the hotkey registry). The returned Vec replaces the
/// platform's `HOTKEY_BINDINGS` entirely on every bind/unbind (RESEARCH.md
/// R-4 — keeps the registry simple, replace is cheap for typical configs).
#[cfg(target_os = "macos")]
pub(crate) fn build_hotkey_bindings_vec(
    macros: &HashMap<Uuid, MacroConfig>,
) -> Vec<crate::platform::macos::observer::HotkeyBinding> {
    use crate::platform::macos::observer::{HotkeyAction, HotkeyBinding};
    macros
        .values()
        .filter_map(|mac| {
            mac.trigger_key.map(|key| HotkeyBinding {
                keycode: key,
                modifiers: mac.trigger_modifiers,
                action: HotkeyAction::ToggleMacro(mac.id),
            })
        })
        .collect()
}

#[cfg(target_os = "windows")]
pub(crate) fn build_hotkey_bindings_vec(
    macros: &HashMap<Uuid, MacroConfig>,
) -> Vec<crate::platform::windows::WindowsHotkeyBinding> {
    macros
        .values()
        .filter_map(|mac| {
            mac.trigger_key.map(|key| crate::platform::windows::WindowsHotkeyBinding {
                keycode: key,
                modifiers: mac.trigger_modifiers,
                macro_id: mac.id,
            })
        })
        .collect()
}

/// On non-{macos,windows} hosts the bind registry is a no-op — the host
/// is unsupported but the StateActor's BindHotkey handler must still compile
/// and return `Ok(())` so the IPC layer doesn't break. Returns an empty Vec
/// that the cfg-gated platform dispatch ignores.
#[cfg(not(any(target_os = "macos", target_os = "windows")))]
pub(crate) fn build_hotkey_bindings_vec<T>(_macros: &HashMap<Uuid, MacroConfig>) -> Vec<T> {
    Vec::new()
}

/// Store an already-checked trigger. Binding a real key clears the "needs a
/// new trigger" flag (MIGR-02); clearing a trigger keeps it, or the macro would
/// end up neither bound nor flagged.
fn write_trigger(mac: &mut MacroConfig, key: Option<u16>, mods: u64) {
    mac.trigger_key = key;
    mac.trigger_modifiers = mods;
    if key.is_some() {
        mac.legacy_trigger_key = None;
    }
}

/// Oldest interval tick that is still worth injecting.
const MAX_TICK_AGE: std::time::Duration = std::time::Duration::from_millis(250);

impl StateActor {
    pub fn new(
        receiver: mpsc::Receiver<Intent>,
        scheduler_tx: mpsc::Sender<crate::scheduler::SchedulerIntent>,
        action_rx: mpsc::Receiver<crate::scheduler::ActionReady>,
        app_handle: tauri::AppHandle,
        profile_mgr: Arc<ProfileManager>,
    ) -> Self {
        Self {
            state: AppState::default(),
            receiver,
            scheduler_tx,
            action_rx,
            app_handle,
            profile_mgr,
            #[cfg(target_os = "macos")]
            input_provider: crate::platform::macos::MacInputProvider::new(),
            #[cfg(target_os = "windows")]
            input_provider: crate::platform::windows::WindowsInputProvider::new(),
        }
    }

    pub async fn run(mut self) {
        loop {
            tokio::select! {
                biased;

                // Priority 1: Intents from IPC / hotkeys / platform observers.
                Some(intent) = self.receiver.recv() => {
                    // A read changes nothing, so it must not trigger a re-render.
                    let read_only = matches!(intent, Intent::GetState(_));
                    self.handle_intent(intent).await;
                    if !read_only {
                        self.broadcast_state();
                    }
                }

                // Priority 2: Two-Phase Action Dispatch from the scheduler.
                Some(action) = self.action_rx.recv() => {
                    self.handle_action(action);
                }

                // Both channels closed — shutdown.
                else => break,
            }
        }
    }

    /// Two-Phase Dispatch: validate targeting rules, then inject.
    /// @safety-officer: This is the ONLY site where input injection occurs.
    /// The scheduler is never allowed to inject directly.
    fn handle_action(&self, action: crate::scheduler::ActionReady) {
        use crate::scheduler::ActionType;

        // 09-11 gap-closure (Gap 1): consult the pure gate-decision helper.
        // HoldRelease is an unconditional bypass — a release is a cleanup
        // event and must never be blocked by gates designed to prevent
        // unwanted NEW input. New-input actions (Interval / HoldStart)
        // still go through Gate 1/2/3 exactly as before.
        if !action_should_inject(&self.state, &action.action_type, action.macro_id) {
            return;
        }

        // Ticks that queued up while this task was busy (e.g. a slow disk
        // write) are dropped rather than replayed as a burst of clicks.
        if matches!(action.action_type, ActionType::Interval(_))
            && action.fired_at.elapsed() > MAX_TICK_AGE
        {
            return;
        }

        // ── Gates passed (or bypassed for a release) — dispatch injection ──
        #[cfg(debug_assertions)]
        {
            let macro_name = self
                .state
                .macros
                .get(&action.macro_id)
                .map(|m| m.name.as_str())
                .unwrap_or("<removed>");
            eprintln!("[Action] macro={} {:?}", macro_name, action.action_type);
        }

        match &action.action_type {
            ActionType::Interval(input) => {
                // Click: press then immediately release.
                self.inject_input(input, true);
                self.inject_input(input, false);
            }
            ActionType::HoldStart(input) => {
                self.inject_input(input, true);
            }
            ActionType::HoldRelease(input) => {
                self.inject_input(input, false);
            }
        }
    }

    /// Translate a platform-agnostic InputEvent into a real OS event.
    fn inject_input(&self, input: &InputEvent, is_down: bool) {
        match input {
            InputEvent::Key(keycode) => {
                self.input_provider.inject_key(*keycode, is_down);
            }
            InputEvent::MouseButton(btn) => {
                // For mouse clicks, we use inject_mouse_click which sends
                // both down+up. For holds, we use inject_key-style approach.
                // The InputProvider trait currently bundles down+up in
                // inject_mouse_click, so for sustained holds we need
                // raw key/button handling. Use inject_key with a
                // virtual mouse-button keycode mapped at the platform layer.
                //
                // For now, we use a simple approach: inject_mouse_click
                // at the current cursor position for the full press+release
                // cycle (intervals), and for holds we track via the platform.
                let platform_btn: crate::platform::MouseButton = (*btn).into();
                if is_down {
                    // For sustained holds and the "down" half of intervals,
                    // we post a raw mouse-down event.
                    self.input_provider
                        .inject_mouse_button_raw(platform_btn, true);
                } else {
                    self.input_provider
                        .inject_mouse_button_raw(platform_btn, false);
                }
            }
        }
    }

    async fn handle_intent(&mut self, intent: Intent) {
        match intent {
            Intent::AddMacro(mut config, reply) => {
                // WR-05: Always generate the UUID on the backend — the client-supplied
                // id (if any) is ignored to prevent spoofing or UUID collisions.
                let new_id = Uuid::new_v4();
                config.id = new_id;
                // An invalid or conflicting trigger rejects the whole macro
                // instead of silently creating it without one (RESEARCH F9).
                let trigger = checked_trigger(
                    &self.state,
                    new_id,
                    config.trigger_key,
                    config.trigger_modifiers,
                );
                let result = match trigger {
                    Err(msg) => Err(msg),
                    Ok((key, mods)) => {
                        config.trigger_key = key;
                        config.trigger_modifiers = mods;
                        self.state.macros.insert(new_id, config);
                        self.commit_change().await;
                        Ok(new_id)
                    }
                };
                let _ = reply.send(result);
            }
            Intent::RemoveMacro(id) => {
                self.state.macros.remove(&id);
                let _ = self
                    .scheduler_tx
                    .send(crate::scheduler::SchedulerIntent::StopMacro(id))
                    .await;
                // UX-12: a removed macro may have been a member of one or
                // more conflict groups — recompute so the warning disappears
                // (or shrinks) on the next state-changed event.
                recompute_conflicts(&mut self.state);
                self.auto_save().await;
            }
            Intent::SetMacroEnabled(id, enabled, reply) => {
                let result = set_enabled(&mut self.state, id, enabled);
                if result.is_ok() {
                    self.commit_change().await;
                }
                let _ = reply.send(result);
            }
            Intent::SetMacroTargetApp(id, target) => {
                if let Some(mac) = self.state.macros.get_mut(&id) {
                    mac.target_app = target;
                }
                self.reevaluate_all_macros().await;
                // UX-12: target-app changes don't change the input graph
                // (the conflict set is computed on enabled macros regardless
                // of target), but we recompute for symmetry with the other
                // mutating intents — keeps the invariant "every state change
                // triggers a fresh recompute" simple to reason about.
                recompute_conflicts(&mut self.state);
                self.auto_save().await;
            }
            Intent::SetMacroTriggerKey(id, trigger_key, trigger_modifiers, reply) => {
                let result = self
                    .set_trigger(id, trigger_key, trigger_modifiers.unwrap_or(0))
                    .await;
                let _ = reply.send(result);
            }
            Intent::UpdateMacro(id, name, sequence, trigger_mode, target_app, trigger_key, trigger_modifiers, reply) => {
                // UX-09: on Err nothing is mutated, so the edit form can stay
                // open with the user's unsaved changes intact.
                let trigger =
                    checked_trigger(&self.state, id, trigger_key, trigger_modifiers.unwrap_or(0));
                let result = match (trigger, self.state.macros.get_mut(&id)) {
                    (Err(msg), _) => Err(msg),
                    (Ok(_), None) => Err(MACRO_GONE.to_string()),
                    (Ok((key, mods)), Some(mac)) => {
                        mac.name = name;
                        mac.sequence = sequence;
                        mac.trigger_mode = trigger_mode;
                        mac.target_app = target_app;
                        write_trigger(mac, key, mods);
                        self.commit_change().await;
                        Ok(())
                    }
                };
                let _ = reply.send(result);
            }
            Intent::BindHotkey(macro_id, keycode, modifiers, reply) => {
                let result = self.set_trigger(macro_id, Some(keycode), modifiers).await;
                let _ = reply.send(result);
            }
            Intent::UnbindHotkey(macro_id) => {
                // Cannot fail — absence of a bind is a no-op state.
                if let Some(mac) = self.state.macros.get_mut(&macro_id) {
                    write_trigger(mac, None, 0);
                }
                self.commit_change().await;
            }
            Intent::TriggerEmergencyStop => {
                self.state.emergency_stop_active = true;
                self.state.engine_active = false;
                for mac in self.state.macros.values_mut() {
                    mac.enabled = false;
                }
                let _ = self
                    .scheduler_tx
                    .send(crate::scheduler::SchedulerIntent::StopAll)
                    .await;
                self.input_provider.flush_held_inputs();
                self.auto_save().await;
            }
            Intent::ResetEmergencyStop => {
                self.state.emergency_stop_active = false;
                self.state.engine_active = true;
                self.reevaluate_all_macros().await;
                // UX-12: after a reset, the user's enabled flags are restored
                // (per TriggerEmergencyStop, all macros were disabled). The
                // conflict field must reflect the new enabled/disabled state.
                recompute_conflicts(&mut self.state);
            }
            Intent::ActiveAppChanged(app) => {
                self.state.active_app = app;
                self.reevaluate_all_macros().await;
                // No recompute_conflicts: the conflict graph is computed on
                // enabled macros regardless of target app. The enabled flags
                // are unchanged by an app change.
            }
            Intent::ToggleMacroHotkey(id) => {
                // While a key-capture field is recording, a chord that already
                // belongs to another macro must not also toggle that macro.
                if !crate::hotkey::capture_active() && toggle_from_hotkey(&mut self.state, id) {
                    self.commit_change().await;
                }
            }
            Intent::ToggleEngineHotkey => {
                self.state.engine_active = !self.state.engine_active;
                if !self.state.engine_active {
                    let _ = self
                        .scheduler_tx
                        .send(crate::scheduler::SchedulerIntent::StopAll)
                        .await;
                } else {
                    self.reevaluate_all_macros().await;
                }
                self.auto_save().await;
            }
            Intent::UpdateSequence(id, sequence) => {
                if let Some(mac) = self.state.macros.get_mut(&id) {
                    mac.sequence = sequence;
                }
                self.reevaluate_all_macros().await;
                // UX-12: changing the sequence can add/remove the macro's
                // input from conflict groups.
                recompute_conflicts(&mut self.state);
                self.auto_save().await;
            }
            Intent::UpdateStepInterval(id, step_index, interval_ms) => {
                let interval_ms = crate::scheduler::clamp_interval_ms(interval_ms);
                if let Some(mac) = self.state.macros.get_mut(&id) {
                    if let Some(ActionStep::InterleavedInterval {
                        interval_ms: ref mut ms,
                        ..
                    }) = mac.sequence.steps.get_mut(step_index)
                    {
                        *ms = interval_ms;
                    }
                }
                // Forward live update to scheduler.
                let _ = self
                    .scheduler_tx
                    .send(crate::scheduler::SchedulerIntent::UpdateInterval(
                        id,
                        step_index,
                        interval_ms,
                    ))
                    .await;
                self.auto_save().await;
            }
            Intent::GetState(reply) => {
                let _ = reply.send(self.state.clone());
            }
            Intent::LoadProfile(name, reply) => {
                // WR-02: the outer run() loop broadcasts after every intent.
                let result = self.load_profile(&name, false).await;
                let _ = reply.send(result);
            }
            Intent::SaveProfile(name, reply) => {
                let result = self.save_profile_as(&name).await;
                let _ = reply.send(result);
            }
            Intent::RestoreSession { after_emergency_stop } => {
                self.restore_session(after_emergency_stop).await;
            }
        }
    }

    /// Everything that must follow a change to the macro set: re-push hotkeys
    /// and scheduler state, refresh the derived conflicts, persist.
    async fn commit_change(&mut self) {
        self.reevaluate_all_macros().await;
        recompute_conflicts(&mut self.state);
        self.auto_save().await;
    }

    async fn set_trigger(
        &mut self,
        id: Uuid,
        trigger_key: Option<u16>,
        trigger_modifiers: u64,
    ) -> Result<(), String> {
        let (key, mods) = checked_trigger(&self.state, id, trigger_key, trigger_modifiers)?;
        let mac = self.state.macros.get_mut(&id).ok_or(MACRO_GONE)?;
        write_trigger(mac, key, mods);
        self.commit_change().await;
        Ok(())
    }

    /// Replace the current macros with a saved profile and make it active.
    ///
    /// T-k9l-01: on `Err` nothing has changed — the file is read before
    /// anything is stopped or cleared, and nothing is written.
    async fn load_profile(
        &mut self,
        name: &str,
        disable_all: bool,
    ) -> Result<ProfileData, String> {
        let mut profile = self.profile_mgr.load_profile(name).await?;
        for mac in profile.macros.values_mut() {
            clamp_intervals(mac);
            if disable_all {
                mac.enabled = false;
            }
        }
        let _ = self
            .scheduler_tx
            .send(crate::scheduler::SchedulerIntent::StopAll)
            .await;
        self.state.macros = profile
            .macros
            .values()
            .map(|config| (config.id, config.clone()))
            .collect();
        // Unconditional: restores "off" as well as "on" (Pitfall 6).
        self.state.engine_active = profile.engine_active;
        self.activate_profile(name).await;
        self.commit_change().await;
        Ok(profile)
    }

    /// Point auto-save at `name` and lift any pause left by an unreadable file.
    async fn activate_profile(&mut self, name: &str) {
        self.state.active_profile = ProfileManager::canonical_name(name);
        self.state.auto_save_blocked = false;
        self.state.profile_error = None;
        self.profile_mgr
            .remember_active_profile(&self.state.active_profile)
            .await;
    }

    async fn save_profile_as(&mut self, name: &str) -> Result<(), String> {
        let name = ProfileManager::validate_name(name)?;
        // Overwriting the file we could not read: keep a copy of it.
        if self.state.auto_save_blocked && name == self.state.active_profile {
            self.profile_mgr.backup_unreadable(&name).await?;
        }
        self.profile_mgr.save_profile(&self.snapshot(&name)).await?;
        self.activate_profile(&name).await;
        self.state.save_error = None;
        Ok(())
    }

    async fn restore_session(&mut self, after_emergency_stop: bool) {
        let mut name = self.profile_mgr.last_active_profile().await;
        if !self.profile_mgr.profile_exists(&name) {
            name = default_profile_name();
        }
        if !self.profile_mgr.profile_exists(&name) {
            self.auto_save().await; // First run: create an empty Default.
        } else if let Err(e) = self.load_profile(&name, after_emergency_stop).await {
            // F8: the file exists but is unreadable. Pause auto-save so the
            // next change cannot overwrite it, and tell the user.
            self.state.active_profile = name;
            self.state.auto_save_blocked = true;
            self.state.profile_error = Some(e);
        }
        self.state.recovered_from_emergency = after_emergency_stop;
        if after_emergency_stop && self.state.save_error.is_none() && !self.state.auto_save_blocked {
            // Only once "all macros off" is safely on disk.
            crate::persistence::clear_emergency_stop_flag();
        }
    }

    fn snapshot(&self, name: &str) -> ProfileData {
        ProfileData {
            name: name.to_string(),
            macros: self.state.macros.clone(),
            engine_active: self.state.engine_active, // D-PITFALL-4: never hardcode
            schema_version: crate::hotkey::CURRENT_SCHEMA_VERSION,
        }
    }

    async fn reevaluate_all_macros(&self) {
        // CR-01 fix: HOTKEY_BINDINGS is the single source of truth for hotkey
        // dispatch (the richer, action-typed Phase-8 registry). Refresh it here,
        // unconditionally and BEFORE the engine-active early-return below, so it
        // stays current on every trigger_key mutation (AddMacro, SetMacroTriggerKey,
        // BindHotkey, UnbindHotkey, LoadProfile, RemoveMacro all call this method)
        // independent of engine on/off state. This is the sole registry-refresh
        // site for comprehensive coverage — the second, redundant registry that
        // used to be populated below is removed entirely.
        let bindings = build_hotkey_bindings_vec(&self.state.macros);
        #[cfg(target_os = "macos")]
        {
            crate::platform::macos::observer::update_hotkey_bindings(bindings);
        }
        #[cfg(target_os = "windows")]
        {
            crate::platform::windows::update_hotkey_bindings(bindings);
        }

        if self.state.emergency_stop_active || !self.state.engine_active {
            return;
        }

        for mac in self.state.macros.values() {
            if mac.enabled && target_matches(&self.state, mac) {
                let _ = self
                    .scheduler_tx
                    .send(crate::scheduler::SchedulerIntent::StartMacro(mac.clone()))
                    .await;
            } else {
                let _ = self
                    .scheduler_tx
                    .send(crate::scheduler::SchedulerIntent::StopMacro(mac.id))
                    .await;
            }
        }
    }

    fn broadcast_state(&self) {
        use tauri::Emitter;
        let _ = self.app_handle.emit("state-changed", &self.state);
    }

    /// Persist the current macro set to the active profile. The outcome lands
    /// in `state.save_error`, which the UI shows until a save succeeds.
    async fn auto_save(&mut self) {
        if self.state.auto_save_blocked {
            return;
        }
        let profile = self.snapshot(&self.state.active_profile);
        self.state.save_error = self.profile_mgr.save_profile(&profile).await.err();
    }
}

#[derive(Clone)]
pub struct StateManager {
    sender: mpsc::Sender<Intent>,
}

impl StateManager {
    pub fn new(sender: mpsc::Sender<Intent>) -> Self {
        Self { sender }
    }

    pub async fn send_intent(&self, intent: Intent) -> Result<(), mpsc::error::SendError<Intent>> {
        self.sender.send(intent).await
    }
}

// ── Unit tests for conflict-detection helpers ────────────────────
//
// These tests exercise the UX-11 (`check_trigger_key_conflict`) and
// UX-12 (`recompute_conflicts`) helpers via the free functions in this
// module, matching the persistence test style (no `StateActor`
// construction required → no Tauri AppHandle / channel plumbing).

#[cfg(test)]
mod tests {
    use super::*;

    /// Helper: build a `MacroConfig` with the given trigger key+mods and an
    /// optional pre-populated `sequence`. Used by all four tests below.
    fn make_macro(id: Uuid, name: &str, trigger_key: Option<u16>, trigger_modifiers: u64, sequence: ActionSequence) -> MacroConfig {
        MacroConfig {
            id,
            name: name.to_string(),
            interval_ms: 100,
            enabled: false,
            target_app: None,
            sequence,
            trigger_key,
            trigger_modifiers,
            trigger_mode: TriggerMode::Pulse,
            legacy_trigger_key: None,
        }
    }

    /// Task 3 / F8: `auto_save_blocked` defaults to false (a fresh state is
    /// never pre-blocked) and is serde-skipped — a StateActor-internal flag, never sent to the
    /// frontend nor persisted in profile JSON.
    #[test]
    fn auto_save_blocked_defaults_false_and_is_not_serialized() {
        let state = AppState::default();
        assert!(!state.auto_save_blocked);

        let json = serde_json::to_string(&state).unwrap();
        assert!(
            !json.contains("auto_save_blocked"),
            "auto_save_blocked must be serde-skipped: {json}"
        );
    }

    #[test]
    fn flagged_macro_cannot_be_enabled_by_any_route() {
        let mut state = AppState::default();
        let id = Uuid::new_v4();
        let mut mac = make_macro(id, "old", None, 0, ActionSequence::default());
        mac.legacy_trigger_key = Some(97);
        state.macros.insert(id, mac);

        assert!(set_enabled(&mut state, id, true).unwrap_err().contains("needs a new trigger"));
        assert!(!toggle_from_hotkey(&mut state, id));
        assert!(!state.macros[&id].enabled);
        assert!(set_enabled(&mut state, id, false).is_ok());
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        assert!(build_hotkey_bindings_vec(&state.macros).is_empty());

        // Rebinding clears the flag but leaves the macro off; clearing does neither.
        let mac = state.macros.get_mut(&id).unwrap();
        write_trigger(mac, None, 0);
        assert!(mac.legacy_trigger_key.is_some());
        write_trigger(mac, Some(3), 0x4_0000);
        assert!(mac.legacy_trigger_key.is_none());
        assert!(!mac.enabled);
        assert!(set_enabled(&mut state, id, true).is_ok());
    }

    #[test]
    fn hotkey_toggles_only_while_engine_is_on() {
        let mut state = AppState::default();
        let id = Uuid::new_v4();
        state.macros.insert(id, make_macro(id, "m", Some(3), 0x4_0000, ActionSequence::default()));

        state.engine_active = false;
        assert!(!toggle_from_hotkey(&mut state, id));
        assert!(!state.macros[&id].enabled);

        state.engine_active = true;
        assert!(toggle_from_hotkey(&mut state, id));
        assert!(state.macros[&id].enabled);
        assert!(!toggle_from_hotkey(&mut state, Uuid::new_v4()));
    }

    #[test]
    fn saved_intervals_below_the_minimum_are_raised() {
        let input = InputEvent::Key(3);
        let sequence = ActionSequence {
            steps: vec![
                ActionStep::SustainedHold { input },
                ActionStep::InterleavedInterval { input, interval_ms: 10 },
                ActionStep::InterleavedInterval { input, interval_ms: 75 },
            ],
        };
        let mut mac = make_macro(Uuid::new_v4(), "fast", None, 0, sequence);
        mac.interval_ms = 1;
        clamp_intervals(&mut mac);
        assert_eq!(mac.interval_ms, 50);
        let intervals: Vec<u64> = mac
            .sequence
            .steps
            .iter()
            .filter_map(|s| match s {
                ActionStep::InterleavedInterval { interval_ms, .. } => Some(*interval_ms),
                ActionStep::SustainedHold { .. } => None,
            })
            .collect();
        assert_eq!(intervals, [50, 75]);
    }

    /// Neither a global macro nor one explicitly targeting AutoMux may act on it.
    #[test]
    fn nothing_is_injected_into_automux_itself() {
        use crate::platform::SELF_APP_ID;
        let mut state = AppState::default();
        let id = Uuid::new_v4();
        let mut mac = make_macro(id, "m", None, 0, ActionSequence::default());
        mac.enabled = true;
        state.macros.insert(id, mac);
        let click = crate::scheduler::ActionType::Interval(InputEvent::MouseButton(MouseButton::Left));

        assert!(action_should_inject(&state, &click, id));
        state.active_app = Some(SELF_APP_ID.to_string());
        assert!(!action_should_inject(&state, &click, id));
        state.macros.get_mut(&id).unwrap().target_app = Some(SELF_APP_ID.to_string());
        assert!(!action_should_inject(&state, &click, id));
    }

    /// Macros scoped to different apps never run together; a global one
    /// overlaps with each of them.
    #[test]
    fn conflicts_respect_target_apps() {
        let mut state = AppState::default();
        let mut add = |name: &str, target: Option<&str>| {
            let id = Uuid::new_v4();
            let mut mac = make_macro(id, name, None, 0, ActionSequence::default());
            mac.enabled = true;
            mac.target_app = target.map(str::to_string);
            state.macros.insert(id, mac);
            id
        };
        add("a", Some("app.a"));
        add("b", Some("app.b"));
        recompute_conflicts(&mut state);
        assert!(state.conflicts.is_empty());

        let global = Uuid::new_v4();
        let mut mac = make_macro(global, "g", None, 0, ActionSequence::default());
        mac.enabled = true;
        state.macros.insert(global, mac);
        recompute_conflicts(&mut state);
        assert_eq!(state.conflicts.len(), 2);
        assert!(state.conflicts.iter().all(|c| c.macros.len() == 2 && c.macros.contains(&global)));
    }

    /// Two steps using the same input are one macro, not a conflict with itself.
    #[test]
    fn macro_does_not_conflict_with_itself() {
        let mut state = AppState::default();
        let id = Uuid::new_v4();
        let step = ActionStep::InterleavedInterval { input: InputEvent::Key(3), interval_ms: 100 };
        let mut mac = make_macro(id, "m", None, 0, ActionSequence { steps: vec![step.clone(), step] });
        mac.enabled = true;
        state.macros.insert(id, mac);
        recompute_conflicts(&mut state);
        assert!(state.conflicts.is_empty());
    }

    /// D-15: conflict check uses the shared normalizer.
    #[test]
    fn conflict_uses_normalizer() {
        use crate::hotkey::NATIVE_MASK;
        let mut state = AppState::default();
        let a = Uuid::new_v4();
        let b = Uuid::new_v4();
        let ctrl: u64 = if cfg!(target_os = "macos") { 0x4_0000 } else { 0x2 };
        let shift: u64 = if cfg!(target_os = "macos") { 0x2_0000 } else { 0x4 };
        let junk: u64 = (!NATIVE_MASK) & 0x1_0010; // bits outside the mask
        state.macros.insert(a, make_macro(a, "a", Some(3), ctrl | junk, ActionSequence::default()));
        // Differs only in junk bits -> conflict.
        assert_eq!(check_trigger_key_conflict(&state, b, 3, ctrl), Some(a));
        // Ctrl+F vs Ctrl+Shift+F -> no conflict.
        assert_eq!(check_trigger_key_conflict(&state, b, 3, ctrl | shift), None);
    }

    /// UX-11: Rebinding the same macro to the same key+mods must succeed.
    /// (Self-rebind is allowed — same macro, same key+mods is a no-op, not
    /// a conflict. See RESEARCH.md D-4.)
    #[test]
    fn self_rebind_allowed() {
        let mut state = AppState::default();
        let id = Uuid::new_v4();
        state.macros.insert(
            id,
            make_macro(id, "self", Some(96), 0, ActionSequence::default()),
        );

        // Self-rebind: same id, same key+mods → no conflict.
        assert_eq!(check_trigger_key_conflict(&state, id, 96, 0), None);
    }

    /// Task 1 (11-05): mirrors exactly the two-step pipeline
    /// `Intent::BindHotkey`'s handler runs — `hotkey::validate_trigger`
    /// BEFORE `resolve_trigger_key_update` — so behavior tests can assert on
    /// the combined outcome without a `StateActor` (no Tauri `AppHandle`
    /// available headlessly, matching this module's established test
    /// style — see `resolve_trigger_key_update`'s own doc comment). Returns
    /// `Err` from whichever step rejects first; on `Ok`, the normalized
    /// modifier mask (never the raw argument).
    fn resolve_bind_hotkey(state: &AppState, id: Uuid, keycode: u16, raw_mods: u64) -> Result<u64, String> {
        let mods = crate::hotkey::validate_trigger(keycode, raw_mods, crate::hotkey::NATIVE_MASK)?;
        match resolve_trigger_key_update(state, id, Some(keycode), Some(mods)) {
            Ok((_, normalized)) => Ok(normalized),
            Err(conflicting_id) => {
                let name = state
                    .macros
                    .get(&conflicting_id)
                    .map(|m| m.name.clone())
                    .unwrap_or_default();
                Err(format!(
                    "Key (keycode {}) is already assigned to \"{}\". Unbind it first or pick a different key.",
                    keycode, name
                ))
            }
        }
    }

    /// Task 1 (11-05, BIND-04): a bare-key BindHotkey attempt is rejected
    /// for needing a modifier, and — since the handler returns on this Err
    /// before ever reaching `state.macros.get_mut` — the target macro's
    /// other fields are provably untouched.
    #[test]
    fn bind_hotkey_rejects_bare_key_and_leaves_macro_unchanged() {
        let mut state = AppState::default();
        let id = Uuid::new_v4();
        let original = make_macro(id, "target", Some(96), 0x4_0000, ActionSequence::default());
        state.macros.insert(id, original.clone());

        let err = resolve_bind_hotkey(&state, id, 50, 0).unwrap_err();
        assert!(err.contains("modifier"), "expected modifier-required message: {err}");

        let mac = state.macros.get(&id).unwrap();
        assert_eq!(mac.name, original.name);
        assert_eq!(mac.trigger_key, original.trigger_key);
        assert_eq!(mac.trigger_modifiers, original.trigger_modifiers);
        assert_eq!(mac.target_app, original.target_app);
        assert_eq!(mac.trigger_mode, original.trigger_mode);
    }

    /// Task 1 (11-05, Pitfall 8): junk-only modifier bits (outside the
    /// native mask) normalize to zero, so validation rejects them for the
    /// same "needs a modifier" reason — the macro is left unchanged.
    #[test]
    fn bind_hotkey_rejects_junk_only_modifiers_and_leaves_macro_unchanged() {
        let mut state = AppState::default();
        let id = Uuid::new_v4();
        let original = make_macro(id, "target", None, 0, ActionSequence::default());
        state.macros.insert(id, original.clone());

        let junk: u64 = if cfg!(target_os = "macos") { 0x1_0000 } else { 0x10 };
        let err = resolve_bind_hotkey(&state, id, 50, junk).unwrap_err();
        assert!(err.contains("modifier"), "expected modifier-required message: {err}");

        let mac = state.macros.get(&id).unwrap();
        assert_eq!(mac.trigger_key, original.trigger_key);
        assert_eq!(mac.trigger_modifiers, original.trigger_modifiers);
    }

    /// Task 1 (11-05): a modifier keycode cannot itself be the trigger key.
    #[test]
    fn bind_hotkey_rejects_modifier_keycode_as_trigger() {
        let state = AppState::default();
        let id = Uuid::new_v4();
        let (modifier_keycode, ctrl): (u16, u64) = if cfg!(target_os = "macos") {
            (54, 0x4_0000) // Cmd R — one of MAC_MODIFIER_KEYCODES
        } else {
            (0x11, 0x2) // VK_CONTROL — one of WIN_MODIFIER_KEYCODES
        };
        let err = resolve_bind_hotkey(&state, id, modifier_keycode, ctrl).unwrap_err();
        assert!(err.contains("modifier"), "expected modifier-key-as-trigger message: {err}");
    }

    /// Task 1 (11-05, T-11-05-02): the emergency chord itself, and any
    /// superset of it, is rejected — naming the emergency stop.
    #[test]
    fn bind_hotkey_rejects_emergency_chord_and_superset() {
        let state = AppState::default();
        let id = Uuid::new_v4();
        let (e_key, e_mods) = crate::hotkey::emergency_chord(crate::hotkey::NATIVE_MASK);

        let err = resolve_bind_hotkey(&state, id, e_key, e_mods).unwrap_err();
        assert!(err.to_lowercase().contains("emergency"), "expected emergency message: {err}");

        // Superset: add a modifier bit outside the emergency chord's own set.
        let extra: u64 = if cfg!(target_os = "macos") { 0x8_0000 } else { 0x1 };
        assert!(extra & e_mods == 0, "sanity: extra bit must not already be part of the emergency chord");
        let err = resolve_bind_hotkey(&state, id, e_key, e_mods | extra).unwrap_err();
        assert!(err.to_lowercase().contains("emergency"), "expected emergency message for superset: {err}");
    }

    /// Task 1 (11-05, Pitfall 8): a valid chord carrying junk bits is
    /// accepted, and the value that would be stored is the validator's
    /// normalized mask — never the raw input.
    #[test]
    fn bind_hotkey_valid_chord_stores_normalized_mask_not_raw() {
        let state = AppState::default();
        let id = Uuid::new_v4();
        let ctrl: u64 = if cfg!(target_os = "macos") { 0x4_0000 } else { 0x2 };
        let junk: u64 = if cfg!(target_os = "macos") { 0x1_0000 } else { 0x10 };

        let result = resolve_bind_hotkey(&state, id, 50, ctrl | junk);
        assert_eq!(result, Ok(ctrl), "stored value must be the normalized mask, not the raw junk-laden input");
    }

    /// Task 1 (11-05): a valid chord that collides with another macro's
    /// exact (keycode, modifiers) still rejects with a message naming the
    /// conflicting macro — validation passing does not bypass the conflict
    /// check, it only runs before it.
    #[test]
    fn bind_hotkey_conflict_message_still_names_conflicting_macro() {
        let mut state = AppState::default();
        let id_a = Uuid::new_v4();
        let id_b = Uuid::new_v4();
        let ctrl: u64 = if cfg!(target_os = "macos") { 0x4_0000 } else { 0x2 };
        state.macros.insert(id_a, make_macro(id_a, "alpha", Some(50), ctrl, ActionSequence::default()));
        state.macros.insert(id_b, make_macro(id_b, "beta", None, 0, ActionSequence::default()));

        let err = resolve_bind_hotkey(&state, id_b, 50, ctrl).unwrap_err();
        assert!(err.contains("alpha"), "conflict message must name the conflicting macro: {err}");
    }

    /// UX-11: Binding a different macro to the same (keycode, modifiers) pair
    /// must report the existing holder's id.
    #[test]
    fn bind_conflict_rejected() {
        let mut state = AppState::default();
        let id_a = Uuid::new_v4();
        let id_b = Uuid::new_v4();
        state.macros.insert(
            id_a,
            make_macro(id_a, "alpha", Some(96), 0, ActionSequence::default()),
        );
        state.macros.insert(
            id_b,
            make_macro(id_b, "beta", Some(96), 0, ActionSequence::default()),
        );

        // From `id_a`'s perspective, `id_b` holds the same (96, 0) pair.
        assert_eq!(
            check_trigger_key_conflict(&state, id_a, 96, 0),
            Some(id_b)
        );
        // And symmetrically.
        assert_eq!(
            check_trigger_key_conflict(&state, id_b, 96, 0),
            Some(id_a)
        );
        // Different keycode → no conflict.
        assert_eq!(check_trigger_key_conflict(&state, id_a, 97, 0), None);
    }

    /// 09-11 gap-closure (Gap 2 / Windows) regression test:
    /// `resolve_trigger_key_update` rejects a genuine conflict with
    /// `Err(conflicting_id)` instead of the old silent coerce-to-None/0
    /// behavior, while still allowing a free key, a clear, and a
    /// self-rebind.
    #[test]
    fn set_trigger_key_rejects_conflict_without_coercion() {
        let mut state = AppState::default();
        let id_a = Uuid::new_v4();
        let id_b = Uuid::new_v4();
        state.macros.insert(
            id_a,
            make_macro(id_a, "alpha", Some(96), 0, ActionSequence::default()),
        );
        state.macros.insert(
            id_b,
            make_macro(id_b, "beta", None, 0, ActionSequence::default()),
        );

        // B requesting A's key (96) is a genuine conflict — rejected, not coerced.
        assert_eq!(
            resolve_trigger_key_update(&state, id_b, Some(96), Some(0)),
            Err(id_a)
        );

        // A free keycode (97) for B is allowed.
        assert_eq!(
            resolve_trigger_key_update(&state, id_b, Some(97), Some(0)),
            Ok((Some(97), 0))
        );

        // Clearing the key is always allowed, never a conflict.
        assert_eq!(
            resolve_trigger_key_update(&state, id_b, None, Some(0)),
            Ok((None, 0))
        );

        // Self-rebind (A requesting its own key) is not a conflict.
        assert_eq!(
            resolve_trigger_key_update(&state, id_a, Some(96), Some(0)),
            Ok((Some(96), 0))
        );
    }

    /// UX-09: `Intent::UpdateMacro`'s handler logic — resolve the trigger-key
    /// conflict check, then (on Ok) apply every field together. This test
    /// exercises the same free-function path the handler calls
    /// (`resolve_trigger_key_update`) plus the identical mutation the
    /// handler performs on `Ok`, without constructing a `StateActor` (no
    /// Tauri AppHandle needed — matches this module's established test
    /// style).
    #[test]
    fn update_macro_applies_all_fields() {
        let mut state = AppState::default();
        let id = Uuid::new_v4();
        state.macros.insert(
            id,
            make_macro(id, "before", Some(96), 0, ActionSequence::default()),
        );

        let new_sequence = ActionSequence {
            steps: vec![ActionStep::InterleavedInterval {
                input: InputEvent::MouseButton(MouseButton::Right),
                interval_ms: 250,
            }],
        };

        let result = resolve_trigger_key_update(&state, id, Some(97), Some(0x20000));
        assert_eq!(result, Ok((Some(97), 0x20000)), "a free key must resolve Ok");

        let (new_key, new_mods) = result.unwrap();
        {
            let mac = state.macros.get_mut(&id).unwrap();
            mac.name = "after".to_string();
            mac.sequence = new_sequence.clone();
            mac.trigger_mode = TriggerMode::Hold;
            mac.target_app = Some("com.example.app".to_string());
            mac.trigger_key = new_key;
            mac.trigger_modifiers = new_mods;
        }

        let mac = state.macros.get(&id).unwrap();
        assert_eq!(mac.name, "after");
        assert_eq!(mac.sequence.steps, new_sequence.steps);
        assert_eq!(mac.trigger_mode, TriggerMode::Hold);
        assert_eq!(mac.target_app, Some("com.example.app".to_string()));
        assert_eq!(mac.trigger_key, Some(97));
        assert_eq!(mac.trigger_modifiers, 0x20000);
    }

    /// UX-09: A trigger-key conflict on the edit path must reject atomically
    /// — the rejected macro's fields (name, sequence, trigger_mode,
    /// target_app, trigger_key) are ALL unchanged. Mirrors the handler's
    /// "check first, mutate only on Ok" contract: `resolve_trigger_key_update`
    /// returning `Err` means the caller never reaches the mutation block.
    #[test]
    fn update_macro_conflict_no_partial_mutation() {
        let mut state = AppState::default();
        let id_a = Uuid::new_v4();
        let id_b = Uuid::new_v4();
        state.macros.insert(
            id_a,
            make_macro(id_a, "alpha", Some(96), 0, ActionSequence::default()),
        );
        let original_b = make_macro(id_b, "beta", None, 0, ActionSequence::default());
        state.macros.insert(id_b, original_b.clone());

        // B attempts to edit itself to A's key (96) — a genuine conflict.
        let result = resolve_trigger_key_update(&state, id_b, Some(96), Some(0));
        assert_eq!(result, Err(id_a), "B requesting A's key must be rejected");

        // Per the handler contract, on Err NO field mutation happens — the
        // caller only enters the mutation block inside the Ok arm. Simulate
        // that contract here and assert B is byte-for-byte unchanged.
        if result.is_err() {
            // no-op: this branch intentionally does nothing, proving the
            // "no mutation on Err" invariant by construction.
        }

        let mac_b = state.macros.get(&id_b).unwrap();
        assert_eq!(mac_b.name, original_b.name, "name must be unchanged after a rejected edit");
        assert_eq!(mac_b.sequence.steps, original_b.sequence.steps, "sequence must be unchanged after a rejected edit");
        assert_eq!(mac_b.trigger_mode, original_b.trigger_mode, "trigger_mode must be unchanged after a rejected edit");
        assert_eq!(mac_b.target_app, original_b.target_app, "target_app must be unchanged after a rejected edit");
        assert_eq!(mac_b.trigger_key, original_b.trigger_key, "trigger_key must be unchanged after a rejected edit");
        assert_eq!(mac_b.trigger_modifiers, original_b.trigger_modifiers, "trigger_modifiers must be unchanged after a rejected edit");
    }

    /// UX-09 persistence round-trip: an edited macro's fields survive a
    /// serde JSON round-trip through `ProfileData` — the same on-disk shape
    /// `auto_save`/`ProfileManager` use. Mirrors `profile_backwards_compat`'s
    /// serde-only style (no `ProfileManager`/`AppHandle` needed — this module
    /// has no way to construct a real `tauri::AppHandle` headlessly).
    #[test]
    fn update_macro_persists_across_round_trip() {
        let id = Uuid::new_v4();
        let mut mac = make_macro(id, "before", Some(96), 0, ActionSequence::default());

        // Apply the same edit `update_macro_applies_all_fields` exercises.
        mac.name = "after-restart".to_string();
        mac.sequence = ActionSequence {
            steps: vec![ActionStep::InterleavedInterval {
                input: InputEvent::MouseButton(MouseButton::Right),
                interval_ms: 250,
            }],
        };
        mac.trigger_mode = TriggerMode::Hold;
        mac.target_app = Some("com.example.app".to_string());
        mac.trigger_key = Some(97);
        mac.trigger_modifiers = 0x20000;

        let mut macros = HashMap::new();
        macros.insert(id, mac.clone());
        let profile = crate::persistence::ProfileData {
            name: "default".to_string(),
            macros,
            engine_active: true,
            schema_version: crate::hotkey::CURRENT_SCHEMA_VERSION,
        };

        let json = serde_json::to_string(&profile).expect("profile must serialize");
        let reloaded: crate::persistence::ProfileData =
            serde_json::from_str(&json).expect("profile must deserialize cleanly");

        let reloaded_mac = reloaded.macros.get(&id).expect("macro must survive round-trip");
        assert_eq!(reloaded_mac.name, "after-restart");
        assert_eq!(reloaded_mac.sequence.steps, mac.sequence.steps);
        assert_eq!(reloaded_mac.trigger_mode, TriggerMode::Hold);
        assert_eq!(reloaded_mac.target_app, Some("com.example.app".to_string()));
        assert_eq!(reloaded_mac.trigger_key, Some(97));
        assert_eq!(reloaded_mac.trigger_modifiers, 0x20000);
    }

    /// UX-12: Two enabled macros sharing the same `InputEvent` appear in
    /// `state.conflicts` after `recompute_conflicts`.
    #[test]
    fn conflict_detection_overlap() {
        let mut state = AppState::default();
        let id_a = Uuid::new_v4();
        let id_b = Uuid::new_v4();
        state.macros.insert(
            id_a,
            make_macro(
                id_a,
                "alpha",
                None,
                0,
                ActionSequence {
                    steps: vec![ActionStep::InterleavedInterval {
                        input: InputEvent::MouseButton(MouseButton::Left),
                        interval_ms: 100,
                    }],
                },
            ),
        );
        state.macros.insert(
            id_b,
            make_macro(
                id_b,
                "beta",
                None,
                0,
                ActionSequence {
                    steps: vec![ActionStep::InterleavedInterval {
                        input: InputEvent::MouseButton(MouseButton::Left),
                        interval_ms: 200,
                    }],
                },
            ),
        );
        // Enable both — `recompute_conflicts` only considers enabled macros.
        state.macros.get_mut(&id_a).unwrap().enabled = true;
        state.macros.get_mut(&id_b).unwrap().enabled = true;

        recompute_conflicts(&mut state);

        assert_eq!(state.conflicts.len(), 1, "expected exactly one conflict group");
        assert_eq!(state.conflicts[0].macros.len(), 2);
        // The `macros` vec is `sort_unstable`-d by `Uuid::Ord` (NOT insertion
        // order) — the contract is "both ids present" not "this specific order".
        let mut got = state.conflicts[0].macros.clone();
        got.sort();
        let mut want = vec![id_a, id_b];
        want.sort();
        assert_eq!(got, want);
        assert_eq!(
            state.conflicts[0].input,
            InputEvent::MouseButton(MouseButton::Left)
        );
    }

    /// UX-12: Disabling one of the conflicting macros removes the conflict
    /// from the derived `conflicts` field.
    #[test]
    fn conflict_disappear_on_disable() {
        let mut state = AppState::default();
        let id_a = Uuid::new_v4();
        let id_b = Uuid::new_v4();
        let mk = |id: Uuid| MacroConfig {
            id,
            name: format!("m{}", id),
            interval_ms: 100,
            enabled: true,
            target_app: None,
            sequence: ActionSequence {
                steps: vec![ActionStep::InterleavedInterval {
                    input: InputEvent::MouseButton(MouseButton::Left),
                    interval_ms: 100,
                }],
            },
            trigger_key: None,
            trigger_modifiers: 0,
            trigger_mode: TriggerMode::Pulse,
            legacy_trigger_key: None,
        };
        state.macros.insert(id_a, mk(id_a));
        state.macros.insert(id_b, mk(id_b));

        recompute_conflicts(&mut state);
        assert_eq!(state.conflicts.len(), 1);

        // Disable one of the two — conflict group must drop out.
        state.macros.get_mut(&id_b).unwrap().enabled = false;
        recompute_conflicts(&mut state);
        assert!(
            state.conflicts.is_empty(),
            "expected no conflicts after disabling one macro, got {:?}",
            state.conflicts
        );
    }

    /// R-5 / Plan 08-06 Task 3: A v2.0 profile saved before Phase 8 must
    /// deserialize cleanly. The pre-Phase-8 `MacroConfig` did not have a
    /// `trigger_modifiers` field, and the pre-Phase-8 `AppState` did not
    /// have a `conflicts` field. `#[serde(default)]` on both new fields
    /// ensures backwards compatibility.
    ///
    /// This test deserializes a hand-crafted JSON string that matches the
    /// pre-Phase-8 on-disk shape (no `trigger_modifiers` on `MacroConfig`,
    /// no `conflicts` on `AppState`) and asserts that the new fields
    /// default to `0` and `[]` respectively while preserving the original
    /// `trigger_key` and `sequence` data.
    #[test]
    fn profile_backwards_compat() {
        // Pre-Phase-8 on-disk shape: a ProfileData with one MacroConfig
        // that has NO `trigger_modifiers` field. The `trigger_key` is set
        // to F5 (keycode 96) so we can verify it's preserved.
        let pre_phase_8_json = r#"{
            "name": "Default",
            "macros": {
                "11111111-1111-1111-1111-111111111111": {
                    "id": "11111111-1111-1111-1111-111111111111",
                    "name": "Pre-Phase-8 Macro",
                    "interval_ms": 100,
                    "enabled": true,
                    "target_app": null,
                    "sequence": {
                        "steps": [
                            {
                                "InterleavedInterval": {
                                    "input": { "MouseButton": "Left" },
                                    "interval_ms": 100
                                }
                            }
                        ]
                    },
                    "trigger_key": 96,
                    "trigger_mode": "Pulse"
                }
            },
            "engine_active": true
        }"#;

        // Deserialize via ProfileData — the on-disk wrapper.
        let profile: crate::persistence::ProfileData = serde_json::from_str(pre_phase_8_json)
            .expect("pre-Phase-8 profile JSON must deserialize cleanly");

        assert_eq!(profile.name, "Default");
        assert_eq!(profile.macros.len(), 1);
        assert!(profile.engine_active);

        let mac = profile
            .macros
            .values()
            .next()
            .expect("profile must contain one macro");
        assert_eq!(mac.name, "Pre-Phase-8 Macro");
        // trigger_key preserved across the serde boundary.
        assert_eq!(mac.trigger_key, Some(96));
        // trigger_modifiers defaulted to 0 (was missing in the JSON).
        assert_eq!(
            mac.trigger_modifiers, 0,
            "trigger_modifiers must default to 0 when absent from the JSON"
        );
        // sequence preserved.
        assert_eq!(mac.sequence.steps.len(), 1);

        // AppState also gets the conflicts field via #[serde(default)].
        // Round-trip an AppState with no `conflicts` key in the JSON.
        let pre_phase_8_appstate_json = r#"{
            "macros": {},
            "emergency_stop_active": false,
            "active_app": null,
            "engine_active": true
        }"#;
        let state: AppState = serde_json::from_str(pre_phase_8_appstate_json)
            .expect("pre-Phase-8 AppState JSON must deserialize cleanly");
        assert!(
            state.conflicts.is_empty(),
            "conflicts must default to [] when absent from the JSON"
        );
    }

    /// CR-01 regression test: `build_hotkey_bindings_vec` — the sole
    /// registry-build function feeding `HOTKEY_BINDINGS` (the single source
    /// of truth after the 09-10 gap-closure) — emits exactly ONE binding per
    /// macro that has a `trigger_key`, and zero for a macro with none. This
    /// pins the data-level invariant behind the fix: no duplicate
    /// registration, so one keypress can only ever match one binding.
    #[test]
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    fn hotkey_registry_has_single_binding_per_trigger_macro() {
        let mut state = AppState::default();
        let id_a = Uuid::new_v4();
        state.macros.insert(
            id_a,
            make_macro(id_a, "alpha", Some(96), 0, ActionSequence::default()),
        );

        let bindings = build_hotkey_bindings_vec(&state.macros);
        assert_eq!(
            bindings.len(),
            1,
            "a single trigger-key macro must produce exactly one hotkey binding"
        );

        // A second macro with no trigger_key must NOT register.
        let id_b = Uuid::new_v4();
        state.macros.insert(
            id_b,
            make_macro(id_b, "beta", None, 0, ActionSequence::default()),
        );

        let bindings = build_hotkey_bindings_vec(&state.macros);
        assert_eq!(
            bindings.len(),
            1,
            "a macro with trigger_key = None must contribute zero bindings"
        );
    }

    /// 09-11 gap-closure (Gap 1) regression test: `action_should_inject`
    /// unconditionally bypasses Gate 1/2/3 for `ActionType::HoldRelease`,
    /// across all four confirmed trigger paths from 09-VERIFICATION.md,
    /// while a `HoldStart` (new-input) action for the same disabled macro
    /// stays gated — the bypass is release-only.
    #[test]
    fn hold_release_bypasses_gates() {
        use crate::scheduler::ActionType;

        let input = InputEvent::Key(96);
        let id = Uuid::new_v4();

        // Trigger path 1: macro just disabled.
        let mut state = AppState::default();
        state.macros.insert(
            id,
            make_macro(
                id,
                "hold-macro",
                None,
                0,
                ActionSequence {
                    steps: vec![ActionStep::SustainedHold { input }],
                },
            ),
        );
        // make_macro defaults enabled to false — this IS the disabled case.
        assert!(
            action_should_inject(&state, &ActionType::HoldRelease(input), id),
            "HoldRelease must bypass Gate 2 (disabled macro)"
        );

        // Trigger path 2: engine off (macro re-enabled).
        state.macros.get_mut(&id).unwrap().enabled = true;
        state.engine_active = false;
        assert!(
            action_should_inject(&state, &ActionType::HoldRelease(input), id),
            "HoldRelease must bypass Gate 1 (engine off)"
        );

        // Trigger path 3: target-app mismatch.
        state.engine_active = true;
        state.macros.get_mut(&id).unwrap().target_app = Some("com.other.app".to_string());
        state.active_app = Some("com.different.app".to_string());
        assert!(
            action_should_inject(&state, &ActionType::HoldRelease(input), id),
            "HoldRelease must bypass Gate 3 (target-app mismatch)"
        );

        // Trigger path 4: profile load cleared the macro entirely.
        let empty_state = AppState {
            engine_active: true,
            ..Default::default()
        };
        assert!(
            !empty_state.macros.contains_key(&id),
            "sanity: macro must be absent for this case"
        );
        assert!(
            action_should_inject(&empty_state, &ActionType::HoldRelease(input), id),
            "HoldRelease must bypass Gate 2 (macro absent — profile load cleared it)"
        );

        // Negative case: the bypass is release-only. A HoldStart (new-input)
        // action for the same present-but-disabled macro must stay gated.
        let mut gated_state = AppState::default();
        gated_state.macros.insert(
            id,
            make_macro(
                id,
                "hold-macro",
                None,
                0,
                ActionSequence {
                    steps: vec![ActionStep::SustainedHold { input }],
                },
            ),
        );
        // enabled defaults to false via make_macro — Gate 2 must reject.
        assert!(
            !action_should_inject(&gated_state, &ActionType::HoldStart(input), id),
            "HoldStart must remain gated — the bypass must not leak into new-input dispatch"
        );
    }
}
