import { createSignal, createEffect, onCleanup, onMount, Show, For } from "solid-js";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getVersion } from "@tauri-apps/api/app";
import { IS_MACOS, domKeycodeToNative, formatChord, isModifierCode, resolveKeyName } from "./keymap";
import { getStoredPreference, applyTheme, type ThemePreference } from "./theme";
import Sidebar from "./components/Sidebar";
import ThemeToggle from "./components/ThemeToggle";
import MacroForm, {
  NEW_STEP,
  type MacroFormProps,
  type MacroFormSubmitValues,
  type StepFields,
} from "./components/MacroForm";
import MacroCard from "./components/MacroCard";
import PermissionRow from "./components/PermissionRow";
import Banner from "./components/Banner";
import Toggle from "./components/Toggle";
import "./App.css";

// ── Types (mirrors Rust state) ──────────────────────────────────

export type TriggerMode = "Pulse" | "Hold";

export interface MacroConfig {
  id: string;
  name: string;
  interval_ms: number;
  enabled: boolean;
  target_app: string | null;
  sequence: ActionSequence;
  trigger_key: number | null;
  // UX-13: Platform-native modifier bitmask paired with trigger_key. Values
  // are CGEventFlags bits on macOS and MOD_* on Windows — see computeModifiers
  // in this file for the exact mapping. Mirrors Rust MacroConfig.trigger_modifiers.
  trigger_modifiers: number;
  trigger_mode: TriggerMode;
  // MIGR-01/D-04: mirrors Rust MacroConfig.legacy_trigger_key. Non-null means
  // this macro was migrated from a pre-v2.1 bare-key trigger (no modifier);
  // migration clears trigger_key so the macro cannot fire from any hotkey
  // binding until rebound (plan 11-03) — this field retains the original
  // bare keycode purely so the UI can name it (D-04's "Was: F6" example).
  legacy_trigger_key: number | null;
}

export type ActionStep =
  | { SustainedHold: { input: InputEvent } }
  | { InterleavedInterval: { input: InputEvent; interval_ms: number } };

// 10-04 Task 2: named alias for MacroConfig's inline `{ steps: ActionStep[] }`
// shape — exported so MacroForm.tsx can build/type the value it assembles
// and passes back via its onSubmit callback, without duplicating the shape.
export type ActionSequence = { steps: ActionStep[] };

export type InputEvent =
  | { MouseButton: "Left" | "Right" | "Middle" }
  | { Key: number };

interface AppState {
  macros: Record<string, MacroConfig>;
  emergency_stop_active: boolean;
  active_app: string | null;
  engine_active: boolean;
  // UX-12: derived list of input-event conflicts between currently enabled
  // macros. Populated by `recompute_conflicts()` after every state-mutating
  // intent. Mirrors Rust AppState.conflicts: Vec<InputConflict>.
  conflicts: Array<{ macros: string[]; input: InputEvent }>;
  // The profile every change is auto-saved to.
  active_profile: string;
  // Set when the last session's profile could not be read; auto-save is paused.
  profile_error: string | null;
  // Last auto-save failure; null once a save succeeds.
  save_error: string | null;
  // The previous session ended with an emergency stop: all macros start off.
  recovered_from_emergency: boolean;
}

interface ProfileSummary {
  name: string;
  macro_count: number;
}

export interface RunningApp {
  display_name: string;
  identifier: string;
}

// ── Helpers ─────────────────────────────────────────────────────

// Reported as the active app while AutoMux is in front. Mirrors SELF_APP_ID in
// src-tauri/src/platform/mod.rs; nothing is ever injected while it is active.
const SELF_APP_ID = "com.alvaro.automux";

const GRANT_STEPS =
  "Switch on AutoMux in System Settings. If it is already on, quit and reopen AutoMux.";

const EMERGENCY_CHORD = IS_MACOS ? "⌘⇧Q" : "Ctrl + Shift + Q";

function formatInputEvent(ev: InputEvent): string {
  return "MouseButton" in ev ? `🖱 ${ev.MouseButton} Click` : `⌨ ${resolveKeyName(ev.Key)}`;
}

export function formatStep(step: ActionStep, mode: TriggerMode): string {
  // Hold mode sustains every step, whatever the step itself says.
  if ("InterleavedInterval" in step && mode !== "Hold")
    return `${formatInputEvent(step.InterleavedInterval.input)} every ${step.InterleavedInterval.interval_ms} ms`;
  return `Hold ${formatInputEvent(stepInput(step))}`;
}

function stepInput(step: ActionStep): InputEvent {
  return "SustainedHold" in step ? step.SustainedHold.input : step.InterleavedInterval.input;
}

/** Friendly name for a bundle ID (macOS) or executable path (Windows). */
export function appLabel(identifier: string, apps: RunningApp[]): string {
  if (identifier === SELF_APP_ID) return "AutoMux";
  const running = apps.find((app) => app.identifier === identifier);
  if (running) return running.display_name;
  const last = IS_MACOS ? identifier.split(".").pop() : identifier.split(/[\\/]/).pop();
  return last || identifier;
}

function plural(count: number, noun: string): string {
  return `${count} ${noun}${count === 1 ? "" : "s"}`;
}

// MIGR-01/D-02: Oxford-comma name list for the migration notice, mirroring
// the C-2 conflict region — "A" / "A" and "B" / "A", "B", and "C".
function formatNames(names: string[]): string {
  if (names.length === 0) return "";
  if (names.length === 1) return `"${names[0]}"`;
  if (names.length === 2) return `"${names[0]}" and "${names[1]}"`;
  const allButLast = names.slice(0, -1).map((n) => `"${n}"`).join(", ");
  return `${allButLast}, and "${names[names.length - 1]}"`;
}

export type RunningState =
  | "firing"
  | "held"
  | "combined"
  | "waiting"
  | "paused"
  | "disabled";

/**
 * EXEC-01/EXEC-02: derive a macro's visible running state. Mirrors the gates in
 * Rust `action_should_inject` and `target_matches` (src-tauri/src/state/mod.rs).
 */
function computeRunningState(macro: MacroConfig, state: AppState): RunningState {
  if (!macro.enabled) return "disabled";
  if (!state.engine_active || state.emergency_stop_active) return "paused";
  if (state.active_app === SELF_APP_ID) return "waiting";
  if (macro.target_app !== null && state.active_app !== macro.target_app) return "waiting";

  // The scheduler turns every step into a sustained hold in Hold mode.
  if (macro.trigger_mode === "Hold") return "held";
  // An empty sequence falls back to a repeating left click.
  if (macro.sequence.steps.length === 0) return "firing";

  const hasHold = macro.sequence.steps.some((s) => "SustainedHold" in s);
  const hasInterval = macro.sequence.steps.some((s) => "InterleavedInterval" in s);
  if (hasHold && hasInterval) return "combined";
  return hasHold ? "held" : "firing";
}

/**
 * UX-13: Extract a platform-native modifier bitmask from a KeyboardEvent.
 *
 * macOS: CGEventFlags bits (matching what the CGEventTap callback stores
 *   in `flags.bits()`). Values pinned by `cg_event_flag_constants` test in
 *   `src-tauri/src/platform/macos/observer.rs` (08-01 Task 2).
 *
 *   Shift   = 0x020000
 *   Control = 0x040000
 *   Option  = 0x080000
 *   Command = 0x100000
 *
 * Windows: Win32 MOD_* values. Values pinned by `windows_mod_constants`
 *   test in `src-tauri/src/platform/windows/mod.rs` (08-01 Task 2). The
 *   Windows `hook_callback` synthesizes this same bitmask from
 *   `GetAsyncKeyState` via `build_mod_mask()` (08-03 Task 3).
 *
 *   MOD_ALT     = 0x0001
 *   MOD_CONTROL = 0x0002
 *   MOD_SHIFT   = 0x0004
 *   MOD_WIN     = 0x0008
 *
 * Module-level so the helper is callable from outside the App() closure.
 */
function computeModifiers(e: KeyboardEvent): number {
  if (IS_MACOS) {
    let m = 0;
    if (e.shiftKey) m |= 0x020000;
    if (e.ctrlKey)  m |= 0x040000;
    if (e.altKey)   m |= 0x080000;
    if (e.metaKey)  m |= 0x100000;
    return m;
  } else {
    let m = 0;
    if (e.shiftKey) m |= 0x0004;
    if (e.ctrlKey)  m |= 0x0002;
    if (e.altKey)   m |= 0x0001;
    if (e.metaKey)  m |= 0x0008; // Win key
    return m;
  }
}

// ── App ─────────────────────────────────────────────────────────

export type Tab = "dashboard" | "profiles";

// Module-level listener ref — survives across renders; prevents double-attach (T-03-08)
let _keyCaptureListener: ((e: KeyboardEvent) => void) | null = null;
// keyup / blur companions of the keydown listener — always attached and
// removed together via detachCapture() so none can be stranded (T-11-02-03).
let _keyCaptureKeyUp: ((e: KeyboardEvent) => void) | null = null;
let _keyCaptureBlur: (() => void) | null = null;

function detachCapture() {
  if (_keyCaptureListener) {
    document.removeEventListener("keydown", _keyCaptureListener, true);
    _keyCaptureListener = null;
  }
  if (_keyCaptureKeyUp) {
    document.removeEventListener("keyup", _keyCaptureKeyUp, true);
    _keyCaptureKeyUp = null;
  }
  if (_keyCaptureBlur) {
    window.removeEventListener("blur", _keyCaptureBlur);
    _keyCaptureBlur = null;
  }
}

/** One set of macro form fields: the new-macro panel and the card edit each own one. */
function createMacroFields() {
  const [name, setName] = createSignal("");
  const [steps, setSteps] = createSignal<StepFields[]>([NEW_STEP]);
  const [target, setTarget] = createSignal("");
  const [triggerKey, setTriggerKey] = createSignal<number | null>(null);
  const [triggerModifiers, setTriggerModifiers] = createSignal(0);

  function setTrigger(key: number | null, modifiers: number) {
    setTriggerKey(key);
    setTriggerModifiers(modifiers);
  }

  function changeStep(index: number, change: Partial<StepFields>) {
    setSteps((all) => all.map((step, i) => (i === index ? { ...step, ...change } : step)));
  }

  /** Fill from a macro, or reset to defaults with null. */
  function fill(macro: MacroConfig | null) {
    setName(macro?.name ?? "");
    setSteps(macro ? toStepFields(macro) : [NEW_STEP]);
    setTarget(macro?.target_app ?? "");
    setTrigger(macro?.trigger_key ?? null, macro?.trigger_modifiers ?? 0);
  }

  return {
    name, setName, steps, setSteps, changeStep, target, setTarget,
    triggerKey, triggerModifiers, setTrigger, fill,
  };
}

function toStepFields(macro: MacroConfig): StepFields[] {
  // An empty sequence (old profiles) means one left click at interval_ms.
  if (macro.sequence.steps.length === 0)
    return [
      { ...NEW_STEP, hold: macro.trigger_mode === "Hold", interval: String(macro.interval_ms || 100) },
    ];
  return macro.sequence.steps.map((step) => {
    const ev = stepInput(step);
    return {
      input: "Key" in ev ? "KeyPress" : ev.MouseButton,
      key: "Key" in ev ? ev.Key : null,
      // Hold mode sustains every step, whatever the step itself says.
      hold: macro.trigger_mode === "Hold" || "SustainedHold" in step,
      interval: "InterleavedInterval" in step ? String(step.InterleavedInterval.interval_ms) : "100",
    };
  });
}

function App() {
  let _pendingTimeoutId: ReturnType<typeof setTimeout> | undefined;
  let _imPendingTimeoutId: ReturnType<typeof setTimeout> | undefined;
  let _errorTimer: ReturnType<typeof setTimeout> | undefined;
  let _profileMsgTimer: ReturnType<typeof setTimeout> | undefined;

  const [state, setState] = createSignal<AppState | null>(null);
  const [loadFailed, setLoadFailed] = createSignal(false);
  const [accessibility, setAccessibility] = createSignal<boolean | null>(null);
  const [accessibilityPending, setAccessibilityPending] = createSignal(false);
  const [inputMonitoring, setInputMonitoring] = createSignal<boolean | null>(null);
  const [inputMonitoringPending, setInputMonitoringPending] = createSignal(false);
  // Asked at least once this session: show what to do in System Settings.
  const [accessibilityRequested, setAccessibilityRequested] = createSignal(false);
  const [inputMonitoringRequested, setInputMonitoringRequested] = createSignal(false);
  const [tccIdentityChanged, setTccIdentityChanged] = createSignal(false);
  const [activeTab, setActiveTab] = createSignal<Tab>("dashboard");
  const [appVersion, setAppVersion] = createSignal("…");
  const [themePreference, setThemePreference] = createSignal<ThemePreference>(getStoredPreference());

  // ── Profiles ──
  const [profiles, setProfiles] = createSignal<ProfileSummary[]>([]);
  const [newProfileName, setNewProfileName] = createSignal("");
  const [profileLoading, setProfileLoading] = createSignal(false);
  const [confirmingReplace, setConfirmingReplace] = createSignal(false);
  const [confirmingProfileDelete, setConfirmingProfileDelete] = createSignal<string | null>(null);
  const [profileMessage, setProfileMessage] = createSignal<{
    text: string;
    type: "success" | "error";
  } | null>(null);

  // ── Notices ──
  // T-11-04: carries the backend's own rejection text, so every kind of
  // rejection reaches the user in accurate words.
  const [actionError, setActionError] = createSignal<{ title: string; message: string } | null>(null);
  // The set of conflicts that was dismissed; a different set shows again.
  const [dismissedConflicts, setDismissedConflicts] = createSignal("");
  const [recoveryDismissed, setRecoveryDismissed] = createSignal(false);
  const [globalNoticeDismissed, setGlobalNoticeDismissed] = createSignal(
    localStorage.getItem("automux.hotkey_global_notice_dismissed") === "1",
  );
  const [migrationNoticeDismissed, setMigrationNoticeDismissed] = createSignal(
    localStorage.getItem("automux.migration_notice_dismissed") === "1",
  );

  // ── Macro forms ──
  // Only one card is ever in edit or delete-confirm mode, so both live here.
  const newFields = createMacroFields();
  const editFields = createMacroFields();
  const [showNewMacro, setShowNewMacro] = createSignal(false);
  const [editingCardId, setEditingCardId] = createSignal<string | null>(null);
  const [confirmingDeleteId, setConfirmingDeleteId] = createSignal<string | null>(null);

  // ── Key capture ──
  // Which field is recording: "new:trigger", "edit:action:0", `rebind:${id}`, …
  // One signal, because only one capture can run at a time (T-03-08).
  const [captureSlot, setCaptureSlot] = createSignal<string | null>(null);
  const [recordingModifiers, setRecordingModifiers] = createSignal(0);
  const [captureError, setCaptureError] = createSignal<string | null>(null);

  // ── Process picker ──
  const [apps, setApps] = createSignal<RunningApp[]>([]);
  const [appsLoading, setAppsLoading] = createSignal(false);
  const [appsError, setAppsError] = createSignal(false);

  // ── Derived ───────────────────────────────────────────────────

  const engineActive = () => state()?.engine_active ?? false;
  const activeProfile = () => state()?.active_profile ?? "Default";
  // By name, because the backend's map has no meaningful order.
  const macroList = () =>
    Object.values(state()?.macros ?? {}).sort(
      (a, b) =>
        a.name.localeCompare(b.name, undefined, { numeric: true }) || a.id.localeCompare(b.id),
    );
  // MIGR-01: same legacy_trigger_key test as the badge in MacroCard.
  const flaggedMacros = () => macroList().filter((m) => m.legacy_trigger_key !== null);
  const conflicts = () => state()?.conflicts ?? [];
  const conflictsKey = () => JSON.stringify(conflicts());
  const formOpen = () => showNewMacro() || editingCardId() !== null;
  const typedProfile = () => newProfileName().trim();
  // File systems ignore case, so typing "farm" means the existing "Farm".
  const existingProfile = () =>
    profiles().find((p) => p.name.toLowerCase() === typedProfile().toLowerCase())?.name;
  const replacesProfile = () =>
    existingProfile() !== undefined && existingProfile() !== activeProfile();

  // ── Startup and subscriptions ─────────────────────────────────

  onMount(() => {
    let disposed = false;
    // Each value loads on its own, so one failing call cannot blank the rest.
    async function load<T>(command: string, apply: (value: T) => void, onError?: () => void) {
      try {
        const value = await invoke<T>(command);
        if (!disposed) apply(value);
      } catch (e) {
        console.error(`${command} failed:`, e);
        if (!disposed) onError?.();
      }
    }

    const unlisten = listen<AppState>("state-changed", (event) => setState(event.payload));
    // An event that already arrived is newer than this snapshot.
    void load<AppState>("get_state", (s) => setState((prev) => prev ?? s), () => setLoadFailed(true));
    void load<boolean>("get_tcc_identity_status", setTccIdentityChanged);
    void refreshProfiles();
    void refreshApps();
    getVersion().then(setAppVersion, () => {});
    notifyCapture(false); // The backend may still think a reloaded page is recording.

    // Windows has no such permissions, so there is nothing to poll there.
    const checkPermissions = () => {
      void load<boolean>("check_accessibility", (ok) => {
        setAccessibility(ok);
        if (ok) clearPending();
      });
      void load<boolean>("check_input_monitoring", (ok) => {
        setInputMonitoring(ok);
        if (ok) clearImPending();
      });
    };
    if (IS_MACOS) checkPermissions();
    const poll = IS_MACOS ? setInterval(checkPermissions, 3000) : undefined;

    // Coming back to the window usually means an app was just started or quit.
    const onFocus = () => {
      if (formOpen()) void refreshApps();
    };
    window.addEventListener("focus", onFocus);

    // D-06/D-07: follow the OS appearance while the preference is "system".
    const scheme = window.matchMedia("(prefers-color-scheme: dark)");
    const onScheme = () => {
      if (themePreference() === "system") applyTheme("system");
    };
    scheme.addEventListener("change", onScheme);

    onCleanup(() => {
      disposed = true;
      void unlisten.then((stop) => stop());
      clearInterval(poll);
      window.removeEventListener("focus", onFocus);
      scheme.removeEventListener("change", onScheme);
      stopCapture();
      clearPending();
      clearImPending();
      clearTimeout(_errorTimer);
      clearTimeout(_profileMsgTimer);
    });
  });

  // A capture must never outlive the field it belongs to: its listener
  // swallows every key press in the window.
  createEffect(() => {
    const slot = captureSlot();
    if (slot === null) return;
    const visible =
      activeTab() === "dashboard" &&
      (slot.startsWith("new:")
        ? showNewMacro()
        : slot.startsWith("edit:")
          ? editingCardId() !== null
          : flaggedMacros().some((m) => slot === `rebind:${m.id}`));
    if (!visible) stopCapture();
  });

  // ── Errors ────────────────────────────────────────────────────

  function showError(title: string, message: string) {
    clearTimeout(_errorTimer);
    setActionError({ title, message });
    _errorTimer = setTimeout(() => setActionError(null), 8000);
  }

  /** The backend names keys by keycode; show the chord the user pressed. */
  function showTriggerError(e: unknown, key: number | null, modifiers: number) {
    showError("Could not save macro", String(e).replace(/^Key \(keycode \d+\)/, formatChord(key, modifiers)));
  }

  // ── Permissions ───────────────────────────────────────────────

  function clearPending() {
    setAccessibilityPending(false);
    clearTimeout(_pendingTimeoutId);
  }

  function clearImPending() {
    setInputMonitoringPending(false);
    clearTimeout(_imPendingTimeoutId);
  }

  async function handleRequestAccess() {
    setAccessibilityPending(true);
    setAccessibilityRequested(true);
    clearTimeout(_pendingTimeoutId);
    // The poll ends the wait as soon as access is granted.
    _pendingTimeoutId = setTimeout(clearPending, 30_000);
    try {
      setAccessibility(await invoke<boolean>("request_accessibility"));
    } catch (e) {
      clearPending();
      showError("Could not request access", String(e));
    }
  }

  async function handleRequestInputMonitoringAccess() {
    setInputMonitoringPending(true);
    setInputMonitoringRequested(true);
    clearTimeout(_imPendingTimeoutId);
    _imPendingTimeoutId = setTimeout(clearImPending, 30_000);
    try {
      setInputMonitoring(await invoke<boolean>("request_input_monitoring"));
    } catch (e) {
      clearImPending();
      showError("Could not request access", String(e));
    }
  }

  // ── Macro actions ─────────────────────────────────────────────

  function cycleThemePreference() {
    const order: ThemePreference[] = ["system", "light", "dark"];
    const next = order[(order.indexOf(themePreference()) + 1) % order.length];
    applyTheme(next);
    setThemePreference(next);
  }

  async function handleToggleEngine() {
    try {
      await invoke("toggle_engine");
    } catch (e) {
      showError("Could not switch the engine", String(e));
    }
  }

  function handleOpenNewMacro() {
    if (showNewMacro()) return;
    setActionError(null);
    setEditingCardId(null);
    newFields.fill(null);
    setShowNewMacro(true);
    void refreshApps();
  }

  async function handleCreateMacro(values: MacroFormSubmitValues) {
    const config: MacroConfig = {
      // WR-05: placeholder; the backend assigns the real id.
      id: "00000000-0000-0000-0000-000000000000",
      name: values.name,
      interval_ms: values.intervalMs,
      enabled: false,
      target_app: values.targetApp,
      sequence: values.sequence,
      trigger_key: values.triggerKey,
      trigger_modifiers: values.triggerModifiers,
      trigger_mode: values.triggerMode,
      legacy_trigger_key: null,
    };
    try {
      await invoke<string>("add_macro", { config });
      setShowNewMacro(false);
    } catch (e) {
      showTriggerError(e, values.triggerKey, values.triggerModifiers);
    }
  }

  async function handleToggleMacro(macro: MacroConfig) {
    try {
      await invoke("set_macro_enabled", { id: macro.id, enabled: !macro.enabled });
    } catch (e) {
      showError("Could not switch macro", String(e));
    }
  }

  function handleStartEditMacro(macro: MacroConfig) {
    stopCapture();
    setActionError(null);
    setShowNewMacro(false);
    setConfirmingDeleteId(null);
    editFields.fill(macro);
    setEditingCardId(macro.id);
    void refreshApps();
  }

  /** On rejection the editor stays open with the user's changes intact. */
  async function handleSaveMacro(macro: MacroConfig, values: MacroFormSubmitValues) {
    try {
      await invoke("update_macro", {
        id: macro.id,
        name: values.name,
        sequence: values.sequence,
        trigger_mode: values.triggerMode,
        target_app: values.targetApp,
        trigger_key: values.triggerKey,
        trigger_modifiers: values.triggerModifiers,
      });
      setEditingCardId(null);
    } catch (e) {
      showTriggerError(e, values.triggerKey, values.triggerModifiers);
    }
  }

  // MIGR-02: sets only the trigger. The macro stays off (D-03), and the badge
  // goes away with the backend's next state broadcast.
  async function handleRebind(id: string, key: number, modifiers: number) {
    try {
      await invoke("set_macro_trigger_key", { id, trigger_key: key, modifiers });
    } catch (e) {
      showTriggerError(e, key, modifiers);
    }
  }

  function handleDeleteStart(id: string) {
    setEditingCardId(null);
    setConfirmingDeleteId(id);
  }

  async function handleDeleteConfirm(id: string) {
    try {
      await invoke("remove_macro", { id });
      setConfirmingDeleteId(null);
    } catch (e) {
      // The confirmation stays open so the user can retry.
      showError("Could not delete macro", String(e));
    }
  }

  // ── Key capture ───────────────────────────────────────────────

  function notifyCapture(active: boolean) {
    invoke("set_capture_active", { active }).catch((e) =>
      console.error("set_capture_active failed:", e),
    );
  }

  function stopCapture() {
    if (captureSlot() !== null) notifyCapture(false);
    detachCapture();
    setCaptureSlot(null);
    setRecordingModifiers(0);
    setCaptureError(null);
  }

  // `onCommit` receives the platform-native (keycode, modifiers) pair.
  function startCapture(
    slot: string,
    onCommit: (nativeCode: number, modifiers: number) => void,
    opts: { requireModifier?: boolean } = {},
  ) {
    stopCapture();
    setCaptureSlot(slot);
    notifyCapture(true);

    function onKeyDown(e: KeyboardEvent) {
      e.preventDefault();
      e.stopPropagation();
      if (e.isComposing || e.repeat) return;
      // D-05: echo the held modifiers live.
      const mods = computeModifiers(e);
      setRecordingModifiers(mods);
      // BIND-03: a modifier on its own never commits.
      if (isModifierCode(e.code)) return;
      // D-08: Escape alone cancels; Modifier+Escape can be bound.
      if (e.code === "Escape" && mods === 0) {
        stopCapture();
        return;
      }
      const nativeCode = domKeycodeToNative(e.code);
      if (nativeCode === null) {
        setCaptureError("This key is not supported. Try another one.");
        return;
      }
      // D-06: reject inline and keep recording.
      if (opts.requireModifier && mods === 0) {
        setCaptureError(
          `A hotkey needs a modifier (Ctrl, Alt, Shift or ${IS_MACOS ? "Cmd" : "Win"}) so normal typing is not hijacked.`,
        );
        return;
      }
      stopCapture();
      onCommit(nativeCode, mods);
    }
    _keyCaptureListener = onKeyDown;
    _keyCaptureKeyUp = (e) => setRecordingModifiers(computeModifiers(e));
    _keyCaptureBlur = stopCapture;
    document.addEventListener("keydown", _keyCaptureListener, true);
    document.addEventListener("keyup", _keyCaptureKeyUp, true);
    window.addEventListener("blur", _keyCaptureBlur);
  }

  const heldModifiers = () => formatChord(null, recordingModifiers());
  const captureErrorIn = (slot: string) => (captureSlot() === slot ? captureError() : null);

  /** Everything the two macro forms have in common. */
  function formProps(
    idPrefix: "new" | "edit",
    fields: ReturnType<typeof createMacroFields>,
    rest: Pick<MacroFormProps, "submitLabel" | "onSubmit" | "onCancel">,
  ): MacroFormProps {
    const trigger = `${idPrefix}:trigger`;
    const action = (index: number) => `${idPrefix}:action:${index}`;
    return {
      idPrefix,
      name: fields.name,
      onNameChange: fields.setName,
      steps: fields.steps,
      onStepChange: fields.changeStep,
      onStepAdd: () => fields.setSteps((all) => [...all, NEW_STEP]),
      onStepRemove: (index) => {
        // Rows after it shift, so a running capture would hit the wrong one.
        stopCapture();
        fields.setSteps((all) => all.filter((_, i) => i !== index));
      },
      target: fields.target,
      onTargetChange: fields.setTarget,
      apps,
      appsLoading,
      appsError,
      onRefreshApps: refreshApps,
      triggerKeyCode: fields.triggerKey,
      triggerKeyModifiers: fields.triggerModifiers,
      triggerKeyRecording: () => captureSlot() === trigger,
      triggerCaptureError: () => captureErrorIn(trigger),
      onTriggerKeyStartCapture: () =>
        startCapture(trigger, fields.setTrigger, { requireModifier: true }),
      onTriggerKeyClear: () => fields.setTrigger(null, 0),
      actionKeyRecording: (index) => captureSlot() === action(index),
      onActionKeyStartCapture: (index) =>
        startCapture(action(index), (key) => fields.changeStep(index, { key })),
      heldModifiers,
      onCancelCapture: stopCapture,
      ...rest,
    };
  }

  // Runs when a form opens, when the window regains focus with a form open, and
  // on demand — never on the select's own focus, because changing the options
  // while the native popup is open makes clicks land on the wrong app.
  // Unchanged entries keep their object identity so <For> leaves their <option>
  // alone.
  async function refreshApps() {
    if (appsLoading()) return;
    setAppsLoading(true);
    try {
      const result = await invoke<RunningApp[]>("list_running_apps");
      const previous = new Map(apps().map((app) => [app.identifier, app]));
      setApps(
        result.map((app) => {
          const existing = previous.get(app.identifier);
          return existing?.display_name === app.display_name ? existing : app;
        }),
      );
      setAppsError(false);
    } catch (e) {
      console.error("list_running_apps failed:", e);
      setAppsError(true);
    } finally {
      setAppsLoading(false);
    }
  }

  // ── Profile actions ───────────────────────────────────────────

  function showProfileMsg(text: string, type: "success" | "error") {
    clearTimeout(_profileMsgTimer);
    setProfileMessage({ text, type });
    _profileMsgTimer = setTimeout(() => setProfileMessage(null), type === "error" ? 8000 : 3000);
  }

  async function refreshProfiles() {
    try {
      setProfiles(await invoke<ProfileSummary[]>("list_profiles"));
    } catch (e) {
      console.error("Failed to refresh profiles:", e);
    }
  }

  function handleSelectTab(tab: Tab) {
    setActiveTab(tab);
    setConfirmingProfileDelete(null);
    setConfirmingReplace(false);
    if (tab === "profiles") void refreshProfiles();
  }

  async function runProfileAction(verb: string, action: () => Promise<string>) {
    if (profileLoading()) return;
    setProfileLoading(true);
    try {
      showProfileMsg(await action(), "success");
      await refreshProfiles();
    } catch (e) {
      showProfileMsg(`${verb} failed: ${e}`, "error");
    } finally {
      setProfileLoading(false);
    }
  }

  function handleSaveProfile(e: SubmitEvent) {
    e.preventDefault();
    if (replacesProfile() && !confirmingReplace()) {
      setConfirmingReplace(true);
      return;
    }
    setConfirmingReplace(false);
    const name = existingProfile() ?? typedProfile();
    void runProfileAction("Save", async () => {
      await invoke("save_profile", { name });
      setNewProfileName("");
      return "Profile saved";
    });
  }

  function handleLoadProfile(name: string) {
    void runProfileAction("Load", async () => {
      await invoke("load_profile", { name });
      setEditingCardId(null);
      setConfirmingDeleteId(null);
      return `Loaded "${name}"`;
    });
  }

  function handleDeleteProfile(name: string) {
    setConfirmingProfileDelete(null);
    void runProfileAction("Delete", async () => {
      await invoke("delete_profile", { name });
      return `Deleted "${name}"`;
    });
  }

  // ── Render ────────────────────────────────────────────────────

  const smallButton =
    "px-2.5 py-1 rounded-md text-[11px] font-medium transition-colors cursor-pointer border " +
    "disabled:opacity-40 disabled:cursor-default";

  return (
    <main class="w-full h-screen flex flex-col">
      {/* ── Titlebar / Drag Region ── */}
      <div
        data-tauri-drag-region
        class="h-10 flex items-center justify-between px-4 border-b border-border shrink-0"
      >
        <div class="flex items-center gap-2">
          <div class="w-3 h-3 rounded-full bg-accent" />
          <span class="text-sm font-semibold tracking-tight">AutoMux</span>
        </div>
        <span class="text-[11px] text-text-dim font-mono">v{appVersion()}</span>
      </div>

      <div class="flex flex-1 min-h-0">
        <Sidebar activeTab={activeTab} onSelectTab={handleSelectTab}>
          <ThemeToggle preference={themePreference} onCycle={cycleThemePreference} />
        </Sidebar>

        <div class="flex-1 min-w-0 overflow-y-auto p-4 flex flex-col gap-3">
          {/* ── Problems that matter on every tab ── */}
          <Show when={loadFailed() && state() === null}>
            <Banner tone="danger" icon="⚠" title="AutoMux could not start properly">
              Your macros could not be loaded. Quit and reopen the app.
            </Banner>
          </Show>
          <Show when={state()?.profile_error}>
            {(message) => (
              <Banner id="profile-error-banner" tone="danger" icon="⚠" title="Changes are not being saved">
                {message()} The file has been left untouched. In Profiles, load another profile or
                save under a new name to continue.
              </Banner>
            )}
          </Show>
          <Show when={state()?.save_error}>
            {(message) => (
              <Banner id="auto-save-error-banner" tone="danger" icon="⚠" title="Changes are not being saved">
                {message()} Check free disk space and file permissions.
              </Banner>
            )}
          </Show>

          <Show when={activeTab() === "dashboard"}>
            {/* ═══════════════ DASHBOARD TAB ═══════════════ */}
            <Show when={state()?.recovered_from_emergency && !recoveryDismissed()}>
              <Banner
                id="emergency-recovery-banner"
                tone="warning"
                icon="⚠"
                title="All macros were switched off"
                onDismiss={() => setRecoveryDismissed(true)}
              >
                The last session ended with an emergency stop. Switch on the macros you want to use
                again.
              </Banner>
            </Show>

            {/* ── Status Row ── */}
            <div class="flex gap-3">
              <Show when={IS_MACOS}>
                <section class="glass-card flex-1 p-4 flex flex-col gap-3" aria-label="Permissions">
                  <span class="text-xs font-medium text-text-muted uppercase tracking-wider">
                    Permissions
                  </span>
                  <PermissionRow
                    title="Accessibility"
                    granted={accessibility}
                    pending={accessibilityPending}
                    hint={
                      accessibility() !== false
                        ? "Required to click and press keys"
                        : accessibilityRequested()
                          ? GRANT_STEPS
                          : tccIdentityChanged()
                            ? "AutoMux was updated, so macOS needs you to allow it again."
                            : "Required to click and press keys"
                    }
                    buttonId="btn-request-access"
                    onRequest={handleRequestAccess}
                  />
                  <PermissionRow
                    title="Input Monitoring"
                    granted={inputMonitoring}
                    pending={inputMonitoringPending}
                    hint={
                      inputMonitoring() === false && inputMonitoringRequested()
                        ? GRANT_STEPS
                        : inputMonitoring() === false
                        ? "Hotkeys and the emergency stop will not work until this is granted."
                        : "Required for hotkeys and the emergency stop"
                    }
                    buttonId="btn-request-input-monitoring"
                    onRequest={handleRequestInputMonitoringAccess}
                  />
                </section>
              </Show>

              <section class="glass-card flex-1 min-w-0 p-4 flex flex-col gap-3" aria-label="Engine">
                <div class="flex items-center justify-between">
                  <span class="text-xs font-medium text-text-muted uppercase tracking-wider">
                    Engine
                  </span>
                  <Toggle
                    id="toggle-engine"
                    on={engineActive}
                    label="Macro engine"
                    onToggle={handleToggleEngine}
                  />
                </div>
                <p class="text-xs text-text-dim">
                  {engineActive()
                    ? "Macros that are switched on will run."
                    : "Nothing runs and hotkeys are ignored."}
                </p>
                <div class="min-w-0">
                  <p class="text-[11px] text-text-muted">Active app</p>
                  <p class="text-sm text-text-main truncate" title={state()?.active_app ?? undefined}>
                    {state()?.active_app ? appLabel(state()!.active_app!, apps()) : "—"}
                  </p>
                </div>
              </section>
            </div>

            {/* ── First-Run Global Notice (UX-14) ── */}
            <Show when={!globalNoticeDismissed()}>
              <Banner
                id="first-run-global-notice"
                tone="accent"
                icon="🌍"
                title="Hotkeys work everywhere"
                dismissLabel="Got it"
                onDismiss={() => {
                  localStorage.setItem("automux.hotkey_global_notice_dismissed", "1");
                  setGlobalNoticeDismissed(true);
                }}
              >
                They fire even when AutoMux is in the background.{" "}
                {IS_MACOS
                  ? "Both permissions above are needed for that."
                  : "To control apps that run as administrator, run AutoMux as administrator too."}{" "}
                Press {EMERGENCY_CHORD} at any time to stop everything and quit.
              </Banner>
            </Show>

            {/* ── Migration Notice (MIGR-01, D-02) ── */}
            <Show when={!migrationNoticeDismissed() && flaggedMacros().length > 0}>
              <Banner
                id="migration-notice"
                tone="warning"
                icon="⚠"
                title={`${plural(flaggedMacros().length, "macro")} disabled by this update`}
                dismissLabel="Got it"
                onDismiss={() => {
                  localStorage.setItem("automux.migration_notice_dismissed", "1");
                  setMigrationNoticeDismissed(true);
                }}
              >
                {formatNames(flaggedMacros().map((m) => m.name))} used a key with no modifier, which
                is no longer allowed. Rebind {flaggedMacros().length === 1 ? "it" : "each"} with
                Ctrl, Alt, Shift, or {IS_MACOS ? "Cmd" : "Win"} to re-enable.
              </Banner>
            </Show>

            {/* ── Conflict Warnings (UX-12) ── */}
            <Show when={conflicts().length > 0 && dismissedConflicts() !== conflictsKey()}>
              <Banner
                id="conflict-warning"
                tone="warning"
                icon="⚠"
                title="Some macros use the same input"
                onDismiss={() => setDismissedConflicts(conflictsKey())}
              >
                <For each={conflicts()}>
                  {(conflict) => (
                    <span class="block">
                      {formatNames(
                        conflict.macros.map((id) => state()?.macros[id]?.name ?? "").filter(Boolean),
                      )}{" "}
                      — {formatInputEvent(conflict.input)}
                    </span>
                  )}
                </For>
                Running together, they can click faster than you set, or release a button the other is holding.
              </Banner>
            </Show>

            {/* ── Macros List ── */}
            <div class="flex items-center justify-between mt-1">
              <span class="text-xs font-medium text-text-muted uppercase tracking-wider">
                Macros
              </span>
              <Show when={macroList().length > 0 && !showNewMacro()}>
                <button
                  id="btn-open-new-macro"
                  type="button"
                  onClick={handleOpenNewMacro}
                  class="px-2.5 py-1 rounded-md bg-accent/10 border border-accent/30 text-accent text-xs font-medium
                         hover:bg-accent/20 hover:border-accent/50 transition-all cursor-pointer"
                >
                  + New macro
                </button>
              </Show>
            </div>

            <Show when={showNewMacro()}>
              <div class="glass-card p-4 border-accent/30">
                <MacroForm
                  {...formProps("new", newFields, {
                    submitLabel: "Create Macro",
                    onSubmit: handleCreateMacro,
                    onCancel: () => setShowNewMacro(false),
                  })}
                />
              </div>
            </Show>

            <Show when={state() !== null && macroList().length === 0 && !showNewMacro()}>
              <div class="glass-card p-6 flex flex-col items-center justify-center text-center">
                <div class="text-2xl mb-2 opacity-30">⚡</div>
                <p class="text-xs text-text-dim">No macros yet.</p>
                <button
                  id="btn-open-new-macro-empty"
                  type="button"
                  onClick={handleOpenNewMacro}
                  class="mt-3 px-4 py-2 rounded-lg bg-accent text-white text-xs font-medium
                         hover:bg-accent/80 transition-colors cursor-pointer"
                >
                  + Create Your First Macro
                </button>
              </div>
            </Show>

            <div class="flex flex-col gap-2">
              {/* Keyed by id: every backend event replaces all macro objects,
                  and iterating those would rebuild each card — and lose focus
                  in an open edit form — whenever anything changes. */}
              <For each={macroList().map((m) => m.id)}>
                {(id) => {
                  let last = state()!.macros[id];
                  // Falls back to the last value while a deleted card unmounts.
                  const macro = () => (last = state()?.macros[id] ?? last);
                  const slot = `rebind:${id}`;
                  return (
                    <MacroCard
                      macro={macro()}
                      runningState={() => computeRunningState(macro(), state()!)}
                      targetLabel={() => {
                        const target = macro().target_app;
                        return target === null ? null : appLabel(target, apps());
                      }}
                      isEditing={() => editingCardId() === id}
                      editForm={formProps("edit", editFields, {
                        submitLabel: "Save Changes",
                        onSubmit: (values) => handleSaveMacro(macro(), values),
                        onCancel: () => setEditingCardId(null),
                      })}
                      onEditStart={() => handleStartEditMacro(macro())}
                      onToggleEnabled={() => handleToggleMacro(macro())}
                      isConfirmingDelete={() => confirmingDeleteId() === id}
                      onDeleteStart={() => handleDeleteStart(id)}
                      onDeleteConfirm={() => handleDeleteConfirm(id)}
                      onDeleteCancel={() => setConfirmingDeleteId(null)}
                      rebindRecording={() => captureSlot() === slot}
                      rebindCaptureError={() => captureErrorIn(slot)}
                      heldModifiers={heldModifiers}
                      onRebindStartCapture={() =>
                        startCapture(slot, (key, mods) => handleRebind(id, key, mods), {
                          requireModifier: true,
                        })
                      }
                      onCancelCapture={stopCapture}
                    />
                  );
                }}
              </For>
            </div>
          </Show>

          <Show when={activeTab() === "profiles"}>
            {/* ═══════════════ PROFILES TAB ═══════════════ */}
            <Show when={profileMessage()}>
              {(msg) => (
                <div
                  role={msg().type === "error" ? "alert" : "status"}
                  class={`rounded-lg px-4 py-2.5 text-xs font-medium flex items-center gap-2 border ${
                    msg().type === "success"
                      ? "bg-success/10 text-success border-success/20"
                      : "bg-danger/10 text-danger border-danger/20"
                  }`}
                >
                  <span aria-hidden="true">{msg().type === "success" ? "✓" : "✕"}</span>
                  <span>{msg().text}</span>
                </div>
              )}
            </Show>

            <form class="glass-card p-4" onSubmit={handleSaveProfile}>
              <label
                for="input-profile-name"
                class="text-xs font-medium text-text-muted uppercase tracking-wider block"
              >
                Save as new profile
              </label>
              <p class="text-xs text-text-dim mt-1 mb-3">
                Changes are saved to "{activeProfile()}" automatically. Save under a new name to keep
                it as it is and continue in a copy.
              </p>
              <div class="flex gap-2">
                <input
                  id="input-profile-name"
                  type="text"
                  maxLength={64}
                  placeholder="Profile name"
                  value={newProfileName()}
                  onInput={(e) => {
                    setNewProfileName(e.currentTarget.value);
                    setConfirmingReplace(false);
                  }}
                  class="flex-1 min-w-0 bg-background border border-border rounded-lg px-3 py-2 text-sm
                         focus:outline-none focus:border-accent transition-colors placeholder:text-text-dim"
                />
                <button
                  id="btn-save-profile"
                  type="submit"
                  disabled={profileLoading() || typedProfile() === ""}
                  class={`px-4 py-2 rounded-lg text-white text-xs font-medium transition-colors
                         disabled:opacity-40 disabled:cursor-not-allowed cursor-pointer ${
                           confirmingReplace()
                             ? "bg-danger hover:bg-danger/80"
                             : "bg-accent hover:bg-accent/80"
                         }`}
                >
                  {confirmingReplace() ? "Replace" : "Save"}
                </button>
              </div>
              <Show when={confirmingReplace()}>
                <p class="text-[11px] text-danger mt-2" role="alert">
                  "{existingProfile()}" already exists. Its macros will be replaced by the current ones.
                </p>
              </Show>
            </form>

            <div class="flex items-center justify-between mt-1">
              <span class="text-xs font-medium text-text-muted uppercase tracking-wider">
                Saved Profiles
              </span>
              <span class="text-[11px] text-text-dim">{plural(profiles().length, "profile")}</span>
            </div>

            <div class="flex flex-col gap-2">
              <For each={profiles()}>
                {(profile) => {
                  const isActive = () => activeProfile() === profile.name;
                  return (
                    <div class={`glass-card p-4 ${isActive() ? "border-accent/40" : ""}`}>
                      <div class="flex items-center justify-between gap-2">
                        <div class="flex items-center gap-2 min-w-0">
                          <span
                            class={`w-2 h-2 rounded-full shrink-0 ${isActive() ? "bg-accent" : "bg-text-dim"}`}
                          />
                          <span class="text-sm font-medium truncate" title={profile.name}>
                            {profile.name}
                          </span>
                          <span class="text-[11px] text-text-dim shrink-0">
                            {plural(profile.macro_count, "macro")}
                          </span>
                        </div>
                        <div class="flex items-center gap-1.5 shrink-0">
                          <Show
                            when={!isActive()}
                            fallback={
                              <span class="text-[11px] font-medium text-accent">In use</span>
                            }
                          >
                            <Show
                              when={confirmingProfileDelete() === profile.name}
                              fallback={
                                <>
                                  <button
                                    type="button"
                                    onClick={() => handleLoadProfile(profile.name)}
                                    disabled={profileLoading()}
                                    class={`${smallButton} bg-accent/10 text-accent border-accent/20 hover:bg-accent/20`}
                                  >
                                    Load
                                  </button>
                                  <Show when={profile.name !== "Default"}>
                                    <button
                                      type="button"
                                      onClick={() => setConfirmingProfileDelete(profile.name)}
                                      disabled={profileLoading()}
                                      aria-label={`Delete profile "${profile.name}"`}
                                      title="Delete profile"
                                      class={`${smallButton} bg-danger/10 text-danger border-danger/20 hover:bg-danger/20`}
                                    >
                                      ✕
                                    </button>
                                  </Show>
                                </>
                              }
                            >
                              <span class="text-[11px] text-text-dim">Delete for good?</span>
                              <button
                                type="button"
                                onClick={() => setConfirmingProfileDelete(null)}
                                class={`${smallButton} bg-surface-alt text-text-muted border-border hover:text-text-main`}
                              >
                                Cancel
                              </button>
                              <button
                                type="button"
                                onClick={() => handleDeleteProfile(profile.name)}
                                class={`${smallButton} bg-danger/10 text-danger border-danger/20 hover:bg-danger/20`}
                              >
                                Delete
                              </button>
                            </Show>
                          </Show>
                        </div>
                      </div>
                    </div>
                  );
                }}
              </For>
            </div>
          </Show>
        </div>
      </div>

      {/* ── Error Toast ── fixed, so it is seen wherever the list is scrolled */}
      <Show when={actionError()}>
        {(err) => (
          <div class="fixed bottom-10 left-[100px] right-4 z-10 rounded-lg bg-surface shadow-lg">
            <Banner
              id="action-error-toast"
              tone="danger"
              icon="✕"
              title={err().title}
              onDismiss={() => setActionError(null)}
            >
              {err().message}
            </Banner>
          </div>
        )}
      </Show>

      {/* ── Footer ── */}
      <div class="h-8 flex items-center justify-center border-t border-border shrink-0 px-4">
        <span class="text-[11px] text-text-dim truncate">
          {EMERGENCY_CHORD} stops everything and quits &nbsp;·&nbsp; 📁 {activeProfile()}
        </span>
      </div>
    </main>
  );
}

export default App;
