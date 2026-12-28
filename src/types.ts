// Data shared with the Rust backend, and how it is put into words.

import { IS_MACOS, resolveKeyName } from "./keymap";

// ── Mirrors of the Rust types in src-tauri/src/state/mod.rs ─────

export type TriggerMode = "Pulse" | "Hold";
export type MouseButton = "Left" | "Right" | "Middle";
export type InputEvent = { MouseButton: MouseButton } | { Key: number };

export type ActionStep =
  | { SustainedHold: { input: InputEvent } }
  | { InterleavedInterval: { input: InputEvent; interval_ms: number } };

export type ActionSequence = { steps: ActionStep[] };

export interface Position {
  x: number;
  y: number;
}

export interface MacroOptions {
  jitter_percent: number;
  double_click: boolean;
  position: Position | null;
  max_count: number | null;
  max_duration_ms: number | null;
}

export interface MacroConfig {
  id: string;
  name: string;
  interval_ms: number;
  enabled: boolean;
  target_app: string | null;
  sequence: ActionSequence;
  trigger_key: number | null;
  // Platform-native bits: CGEventFlags on macOS, MOD_* on Windows.
  trigger_modifiers: number;
  trigger_mode: TriggerMode;
  // Set when a pre-2.1 hotkey without a modifier was removed. The macro cannot
  // run until it gets a new one; this only names the old key.
  legacy_trigger_key: number | null;
  options: MacroOptions;
}

export interface Settings {
  engine_hotkey: { key: number; modifiers: number } | null;
  close_to_tray: boolean;
  check_for_updates: boolean;
}

export interface AppState {
  macros: Record<string, MacroConfig>;
  emergency_stop_active: boolean;
  active_app: string | null;
  engine_active: boolean;
  // Enabled macros that use the same button or key at the same time.
  conflicts: Array<{ macros: string[]; input: InputEvent }>;
  // The profile every change is auto-saved to.
  active_profile: string;
  // The last session's profile could not be read; auto-save is paused.
  profile_error: string | null;
  // Last auto-save failure; null once a save succeeds.
  save_error: string | null;
  // The previous session ended with an emergency stop: all macros start off.
  recovered_from_emergency: boolean;
  settings: Settings;
}

/** One entry of a `macro-stats` event. */
export interface RunStats {
  id: string;
  count: number;
  per_second: number | null;
  finished: boolean;
}

export interface ProfileSummary {
  name: string;
  macro_count: number;
}

export interface RunningApp {
  display_name: string;
  identifier: string;
}

export interface UpdateInfo {
  version: string;
  notes: string | null;
}

// ── Limits, mirrored from src-tauri/src/scheduler/mod.rs ────────

export const MIN_INTERVAL_MS = 20;
export const MAX_INTERVAL_MS = 24 * 60 * 60 * 1000;
export const MAX_JITTER_PERCENT = 50;

export const NO_OPTIONS: MacroOptions = {
  jitter_percent: 0,
  double_click: false,
  position: null,
  max_count: null,
  max_duration_ms: null,
};

// Reported as the active app while AutoMux is in front; nothing is injected
// then. Mirrors SELF_APP_ID in src-tauri/src/platform/mod.rs.
export const SELF_APP_ID = "com.alvaro.automux";

export const EMERGENCY_CHORD = IS_MACOS ? "⌘⇧Q" : "Ctrl + Shift + Q";

// ── Words ───────────────────────────────────────────────────────

export function plural(count: number, noun: string): string {
  return `${count.toLocaleString()} ${noun}${count === 1 ? "" : "s"}`;
}

/** 9.96 → "10", 1.54 → "1.5", 0.25 → "0.25", 0.000278 → "0.00028" */
export function formatRate(perSecond: number): string {
  // Two digits for slow ones, which would otherwise round to 0.
  return perSecond >= 0.1
    ? String(Number(perSecond.toFixed(perSecond >= 1 ? 1 : 2)))
    : String(Number(perSecond.toPrecision(2)));
}

export function formatDuration(ms: number): string {
  if (ms % 3_600_000 === 0) return plural(ms / 3_600_000, "hour");
  if (ms % 60_000 === 0) return plural(ms / 60_000, "minute");
  return ms >= 1000 ? plural(ms / 1000, "second") : `${ms} ms`;
}

/** "10 times a second", "every 2.5 s" */
export function formatPace(intervalMs: number): string {
  const perSecond = 1000 / intervalMs;
  if (perSecond > 1) return `${formatRate(perSecond)} times a second`;
  return perSecond === 1 ? "once a second" : `every ${Number((intervalMs / 1000).toFixed(2))} s`;
}

export function stepInput(step: ActionStep): InputEvent {
  return "SustainedHold" in step ? step.SustainedHold.input : step.InterleavedInterval.input;
}

export function formatInput(input: InputEvent): string {
  return "Key" in input ? resolveKeyName(input.Key) : `${input.MouseButton.toLowerCase()} click`;
}

const capitalize = (text: string) => text.charAt(0).toUpperCase() + text.slice(1);

/** "Left click 10 times a second", "Hold right click", "Press G every 2 s" */
export function formatStep(step: ActionStep, options: MacroOptions): string {
  const input = stepInput(step);
  const isKey = "Key" in input;
  if ("SustainedHold" in step) return `Hold ${formatInput(input)}`;
  const verb = isKey
    ? `Press ${formatInput(input)}`
    : `${options.double_click ? "Double " : ""}${options.double_click ? formatInput(input) : capitalize(formatInput(input))}`;
  return `${verb} ${formatPace(step.InterleavedInterval.interval_ms)}`;
}

/**
 * The steps a macro really runs. Mirrors `Scheduler::start_macro`: no steps (old
 * profiles) means one left click, and Hold mode sustains every step.
 */
export function effectiveSteps(macro: MacroConfig): ActionStep[] {
  const steps: ActionStep[] =
    macro.sequence.steps.length > 0
      ? macro.sequence.steps
      : [
          {
            InterleavedInterval: {
              input: { MouseButton: "Left" },
              interval_ms: macro.interval_ms || 100,
            },
          },
        ];
  if (macro.trigger_mode !== "Hold") return steps;
  return steps.map((step) => ({ SustainedHold: { input: stepInput(step) } }));
}

/** Friendly name for a bundle ID (macOS) or executable path (Windows). */
export function appLabel(identifier: string, apps: RunningApp[]): string {
  if (identifier === SELF_APP_ID) return "AutoMux";
  const running = apps.find((app) => app.identifier === identifier);
  if (running) return running.display_name;
  const last = IS_MACOS ? identifier.split(".").pop() : identifier.split(/[\\/]/).pop();
  return last || identifier;
}

/** `"A"`, `"A" and "B"`, `"A", "B", and "C"` */
export function formatNames(names: string[]): string {
  const quoted = names.map((name) => `"${name}"`);
  if (quoted.length < 3) return quoted.join(" and ");
  return `${quoted.slice(0, -1).join(", ")}, and ${quoted[quoted.length - 1]}`;
}

// ── Running state ───────────────────────────────────────────────

export type RunningState = "off" | "engine-off" | "waiting" | "running";

/** Mirrors `action_should_inject` and `target_matches` in state/mod.rs. */
export function runningState(macro: MacroConfig, state: AppState): RunningState {
  if (!macro.enabled) return "off";
  if (!state.engine_active || state.emergency_stop_active) return "engine-off";
  if (state.active_app === SELF_APP_ID) return "waiting";
  if (macro.target_app !== null && state.active_app !== macro.target_app) return "waiting";
  return "running";
}

/** Mirrors AccessibilityDetails in src-tauri/src/ipc/mod.rs. */
export interface AccessibilityDetails {
  override_page: boolean;
  some_apps: boolean;
}
