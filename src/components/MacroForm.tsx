import { createSignal, For, onCleanup, onMount, Show, type Component, type JSX } from "solid-js";
import { createStore } from "solid-js/store";
import { invoke } from "@tauri-apps/api/core";
import Icon from "./Icon";
import KeyCaptureField from "./KeyCaptureField";
import Reveal from "./Reveal";
import Rhythm from "./Rhythm";
import Segmented from "./Segmented";
import Toggle from "./Toggle";
import type { KeyCapture } from "../capture";
import { formatChord, resolveKeyName } from "../keymap";
import {
  appLabel,
  effectiveSteps,
  formatRate,
  formatStep,
  MAX_INTERVAL_MS,
  MAX_JITTER_PERCENT,
  MIN_INTERVAL_MS,
  NO_OPTIONS,
  stepInput,
  type ActionStep,
  type InputEvent,
  type MacroConfig,
  type MacroOptions,
  type MouseButton,
  type Position,
  type RunningApp,
  type TriggerMode,
} from "../types";

export interface MacroFormValues {
  name: string;
  sequence: { steps: ActionStep[] };
  intervalMs: number;
  triggerMode: TriggerMode;
  targetApp: string | null;
  triggerKey: number | null;
  triggerModifiers: number;
  options: MacroOptions;
}

interface MacroFormProps {
  // Prefix for element ids and capture slots.
  idPrefix: "new" | "edit";
  // What to start from. Read once: later state updates must not undo typing.
  initial: Pick<MacroConfig, "sequence"> & Partial<MacroConfig>;
  capture: KeyCapture;
  apps: RunningApp[];
  appsLoading: boolean;
  appsError: boolean;
  onRefreshApps: () => void;
  submitLabel: string;
  onSubmit: (values: MacroFormValues) => Promise<void>;
  onCancel: () => void;
}

interface StepFields {
  input: MouseButton | "Key";
  key: number | null;
  hold: boolean;
  // null while the typed rate is not usable.
  ms: number | null;
  text: string;
}

type RateUnit = "cps" | "ms";
type StopAfter = "never" | "count" | "time";

const UNIT_KEY = "automux.rate_unit";
const TIME_UNITS = { s: 1000, min: 60_000, h: 3_600_000 } as const;

const MAX_CPS = 1000 / MIN_INTERVAL_MS;
const MIN_SLIDER_CPS = 0.1;
// The slider is logarithmic: from 1 to 2 a second matters as much as 10 to 20.
const toSlider = (ms: number) =>
  (Math.log(1000 / ms / MIN_SLIDER_CPS) / Math.log(MAX_CPS / MIN_SLIDER_CPS)) * 100;
const fromSlider = (position: number) => {
  const cps = MIN_SLIDER_CPS * (MAX_CPS / MIN_SLIDER_CPS) ** (position / 100);
  return cps >= 5 ? Math.round(cps) : cps >= 1 ? Math.round(cps * 2) / 2 : Math.round(cps * 10) / 10;
};

const rateText = (ms: number, unit: RateUnit) => (unit === "ms" ? String(ms) : formatRate(1000 / ms));

const Field: Component<{ label: string; for?: string; children: JSX.Element }> = (props) => (
  <div class="flex flex-col gap-1 min-w-0">
    <label for={props.for} class="text-text-muted">
      {props.label}
    </label>
    {props.children}
  </div>
);

const MacroForm: Component<MacroFormProps> = (props) => {
  // eslint-disable-next-line solid/reactivity -- a snapshot on purpose
  const initial = props.initial;
  const initialOptions = initial.options ?? NO_OPTIONS;
  const id = (field: string) => `${props.idPrefix}-${field}`;

  const [unit, setUnit] = createSignal<RateUnit>(
    localStorage.getItem(UNIT_KEY) === "ms" ? "ms" : "cps",
  );
  const newStep = (): StepFields => ({
    input: "Left",
    key: null,
    hold: false,
    ms: 100,
    text: rateText(100, unit()),
  });

  const [form, setForm] = createStore({
    name: initial.name ?? "",
    steps: effectiveSteps({ interval_ms: 100, trigger_mode: "Pulse", ...initial } as MacroConfig).map(
      (step): StepFields => {
        const input = stepInput(step);
        const ms = "InterleavedInterval" in step ? step.InterleavedInterval.interval_ms : 100;
        return {
          input: "Key" in input ? "Key" : input.MouseButton,
          key: "Key" in input ? input.Key : null,
          hold: "SustainedHold" in step,
          ms,
          text: rateText(ms, unit()),
        };
      },
    ),
    target: initial.target_app ?? "",
    triggerKey: initial.trigger_key ?? null,
    triggerModifiers: initial.trigger_modifiers ?? 0,
    jitter: initialOptions.jitter_percent,
    doubleClick: initialOptions.double_click,
    position: initialOptions.position as Position | null,
    ...initialStop(initialOptions),
  });
  const [optionsOpen, setOptionsOpen] = createSignal(
    JSON.stringify(initialOptions) !== JSON.stringify(NO_OPTIONS),
  );
  const [saving, setSaving] = createSignal(false);

  // The rate is what people come to set, so it is ready to be typed over.
  onMount(() => {
    const rate = document.getElementById(id("rate-0")) as HTMLInputElement | null;
    (rate ?? document.getElementById(id("name")))?.focus({ preventScroll: true });
    rate?.select();
  });

  // ── Rate ──────────────────────────────────────────────────────

  function handleRateInput(index: number, text: string) {
    const value = Number(text);
    const ms = unit() === "ms" ? value : Math.round(1000 / value);
    const usable =
      text.trim() !== "" &&
      Number.isInteger(ms) &&
      ms >= MIN_INTERVAL_MS &&
      ms <= MAX_INTERVAL_MS &&
      // Just above the limit still rounds to an allowed number of milliseconds.
      (unit() === "ms" || value <= MAX_CPS);
    setForm("steps", index, { text, ms: usable ? ms : null });
  }

  function handleUnitChange(next: RateUnit) {
    setUnit(next);
    localStorage.setItem(UNIT_KEY, next);
    setForm("steps", () => true, (step) => (step.ms === null ? {} : { text: rateText(step.ms, next) }));
  }

  // ── Fixed position ────────────────────────────────────────────

  const [countdown, setCountdown] = createSignal<number | null>(null);
  const [cursor, setCursor] = createSignal<Position | null>(null);
  let pickTimer: ReturnType<typeof setInterval> | undefined;

  function stopPicking() {
    clearInterval(pickTimer);
    setCountdown(null);
    setCursor(null);
  }
  onCleanup(() => {
    stopPicking();
    if (props.capture.slot()?.startsWith(props.idPrefix)) props.capture.stop();
  });

  /** Follow the cursor for three seconds and keep where it ends up. */
  function pickPosition() {
    stopPicking();
    const end = Date.now() + 3000;
    setCountdown(3);
    pickTimer = setInterval(async () => {
      try {
        const position = await invoke<Position>("get_cursor_position");
        if (countdown() === null) return; // Cancelled meanwhile.
        setCursor(position);
        const left = Math.ceil((end - Date.now()) / 1000);
        if (left > 0) return void setCountdown(left);
        setForm("position", position);
        stopPicking();
      } catch (e) {
        console.error("get_cursor_position failed:", e);
        stopPicking();
      }
    }, 100);
  }

  // ── Submit ────────────────────────────────────────────────────

  const toStep = (step: StepFields): ActionStep => {
    const input: InputEvent = step.input === "Key" ? { Key: step.key! } : { MouseButton: step.input };
    return step.hold
      ? { SustainedHold: { input } }
      : { InterleavedInterval: { input, interval_ms: step.ms ?? 1000 } };
  };
  const clicksRepeatedly = () => form.steps.some((s) => !s.hold && s.input !== "Key");
  const usesMouse = () => form.steps.some((s) => s.input !== "Key");
  const repeats = () => form.steps.some((s) => !s.hold);

  const options = (): MacroOptions => ({
    jitter_percent: repeats() ? form.jitter : 0,
    double_click: form.doubleClick && clicksRepeatedly(),
    position: usesMouse() ? form.position : null,
    max_count: form.stopAfter === "count" && repeats() ? Number(form.stopCount) : null,
    max_duration_ms:
      form.stopAfter === "time" ? Math.round(Number(form.stopTime) * TIME_UNITS[form.stopUnit]) : null,
  });

  // Good enough to run with, so a name is never in the way.
  const suggestedName = () => {
    const step = form.steps[0];
    if (step.input === "Key" && step.key === null) return "Press a key";
    return formatStep(toStep(step), NO_OPTIONS).replace(/ (every|once|[\d.]+ times) .*$/, "");
  };

  // The first thing that has to be fixed before the form can be saved.
  const problem = (): string | null => {
    const same = new Set(form.steps.map((s) => (s.input === "Key" ? `Key ${s.key}` : s.input)));
    if (form.steps.some((s) => s.input === "Key" && s.key === null)) return "Choose which key to press.";
    if (form.steps.some((s) => !s.hold && s.ms === null))
      return unit() === "ms"
        ? `Use a whole number from ${MIN_INTERVAL_MS} to ${MAX_INTERVAL_MS.toLocaleString()} ms.`
        : `Use a rate above 0, up to ${MAX_CPS} times a second.`;
    // Two actions on one button would release each other's presses.
    if (same.size < form.steps.length) return "Each action needs a different button or key.";
    if (form.stopAfter === "count" && repeats()) {
      const count = Number(form.stopCount);
      if (!Number.isInteger(count) || count < 1 || count > 4_000_000_000)
        return "Enter how many times to run before stopping.";
    }
    if (form.stopAfter === "time") {
      const ms = options().max_duration_ms!;
      if (!(ms >= 100 && ms <= 1000 * TIME_UNITS.h)) return "Enter how long to run before stopping.";
    }
    return null;
  };

  async function handleSubmit(e: SubmitEvent) {
    e.preventDefault();
    if (problem() !== null || saving()) return;
    setSaving(true);
    try {
      await props.onSubmit({
        name: form.name.trim() || suggestedName(),
        sequence: { steps: form.steps.map(toStep) },
        intervalMs: form.steps.find((s) => !s.hold)?.ms ?? 100,
        triggerMode: repeats() ? "Pulse" : "Hold",
        targetApp: form.target || null,
        triggerKey: form.triggerKey,
        triggerModifiers: form.triggerModifiers,
        options: options(),
      });
    } finally {
      setSaving(false);
    }
  }

  // A saved target that is not running has no entry in the list.
  const targetMissing = () =>
    form.target !== "" && !props.apps.some((app) => app.identifier === form.target);
  const optionLabel = (app: RunningApp) =>
    props.apps.filter((other) => other.display_name === app.display_name).length > 1
      ? `${app.display_name} (${app.identifier})`
      : app.display_name;

  return (
    <form
      class="flex flex-col gap-4"
      onSubmit={handleSubmit}
      onKeyDown={(e) => {
        if (e.key === "Escape") props.onCancel();
      }}
    >
      <For each={form.steps}>
        {(step, index) => (
          <fieldset class="step">
            <legend class="sr-only">Action {index() + 1}</legend>
            <div class="flex flex-wrap items-center gap-2">
              <Segmented
                name={id(`input-${index()}`)}
                label="What to press"
                value={step.input}
                options={[
                  { value: "Left", label: "Left click" },
                  { value: "Right", label: "Right click" },
                  { value: "Middle", label: "Middle click" },
                  { value: "Key", label: "Key" },
                ]}
                onChange={(input) => setForm("steps", index(), { input })}
              />
              <Show when={step.input === "Key"}>
                <KeyCaptureField
                  name="Key to press"
                  capture={props.capture}
                  slot={id(`action-${index()}`)}
                  value={step.key === null ? null : resolveKeyName(step.key)}
                  placeholder="Choose key"
                  onCommit={(key) => setForm("steps", index(), { key })}
                />
              </Show>
              <span class="flex-1" />
              <Show when={form.steps.length > 1}>
                <button
                  type="button"
                  class="icon-button"
                  aria-label={`Remove action ${index() + 1}`}
                  title="Remove action"
                  onClick={() => {
                    // Later rows shift, so a recording would hit the wrong one.
                    props.capture.stop();
                    setForm("steps", (all) => all.filter((_, i) => i !== index()));
                  }}
                >
                  <Icon name="close" />
                </button>
              </Show>
            </div>
            <div class="flex flex-wrap items-center gap-2">
              <Segmented
                name={id(`mode-${index()}`)}
                label="How to press it"
                value={step.hold ? "hold" : "repeat"}
                options={[
                  { value: "repeat", label: "Repeat" },
                  { value: "hold", label: "Hold down" },
                ]}
                onChange={(mode) => setForm("steps", index(), { hold: mode === "hold" })}
              />
              {/* A held input never repeats, so it has no rate. */}
              <Show when={!step.hold}>
                <input
                  id={id(`rate-${index()}`)}
                  type="text"
                  inputMode="decimal"
                  autocomplete="off"
                  aria-label={unit() === "ms" ? "Milliseconds between presses" : "Times per second"}
                  aria-invalid={step.ms === null}
                  value={step.text}
                  onInput={(e) => handleRateInput(index(), e.currentTarget.value.replace(",", "."))}
                  class="field rate-input"
                />
                <select
                  class="field w-auto"
                  aria-label="Unit"
                  value={unit()}
                  onChange={(e) => handleUnitChange(e.currentTarget.value as RateUnit)}
                >
                  <option value="cps">times a second</option>
                  <option value="ms">ms apart</option>
                </select>
                <input
                  type="range"
                  class="slider flex-1 min-w-28"
                  aria-label="Speed"
                  aria-valuetext={`${step.text} ${unit() === "ms" ? "ms apart" : "times a second"}`}
                  min={0}
                  max={100}
                  step={0.5}
                  value={toSlider(step.ms ?? 1000)}
                  style={{ "--fill": `${Math.max(0, Math.min(100, toSlider(step.ms ?? 1000)))}%` }}
                  onInput={(e) => {
                    const ms = Math.round(1000 / fromSlider(Number(e.currentTarget.value)));
                    setForm("steps", index(), { ms, text: rateText(ms, unit()) });
                  }}
                />
              </Show>
            </div>
          </fieldset>
        )}
      </For>
      {/* Exactly what the settings above will do. */}
      <Rhythm steps={form.steps.map(toStep)} jitter={options().jitter_percent} running />
      <div>
        <button
          type="button"
          class="button"
          onClick={() => setForm("steps", (all) => [...all, newStep()])}
        >
          <Icon name="plus" /> Add another action
        </button>
        <Show when={form.steps.length > 1}>
          <span class="text-text-dim ml-3">All actions run at the same time.</span>
        </Show>
      </div>

      <div class="grid grid-cols-2 gap-4">
        <Field label="Hotkey to start and stop it">
          <KeyCaptureField
            name="Hotkey"
            capture={props.capture}
            slot={id("trigger")}
            value={form.triggerKey === null ? null : formatChord(form.triggerKey, form.triggerModifiers)}
            placeholder="None"
            requireModifier
            onCommit={(triggerKey, triggerModifiers) => setForm({ triggerKey, triggerModifiers })}
            onClear={() => setForm({ triggerKey: null, triggerModifiers: 0 })}
          />
        </Field>
        <Field label="Works in" for={id("target")}>
          <div class="flex gap-1">
            {/* `selected` per option, not `value` on the select: options arrive
                after the select, and `value` is not re-applied. */}
            <select
              id={id("target")}
              class="field"
              onChange={(e) => setForm("target", e.currentTarget.value)}
            >
              <option value="" selected={form.target === ""}>
                Any app
              </option>
              <Show when={targetMissing()}>
                <option value={form.target} selected>
                  {appLabel(form.target, props.apps)} (not running)
                </option>
              </Show>
              <For each={props.apps}>
                {(app) => (
                  <option
                    value={app.identifier}
                    title={app.identifier}
                    selected={form.target === app.identifier}
                  >
                    {optionLabel(app)}
                  </option>
                )}
              </For>
            </select>
            <button
              type="button"
              class="icon-button"
              disabled={props.appsLoading}
              aria-label="Refresh app list"
              title="Refresh app list"
              onClick={() => props.onRefreshApps()}
            >
              <Icon name="refresh" />
            </button>
          </div>
          <Show when={props.appsError}>
            <span class="text-xs text-danger" role="alert">
              Could not list running apps. Try refreshing.
            </span>
          </Show>
        </Field>
      </div>

      <div>
        <button
          type="button"
          class="disclosure"
          aria-expanded={optionsOpen()}
          onClick={() => setOptionsOpen((open) => !open)}
        >
          <Icon name="chevron" /> More options
        </button>
        <Reveal when={optionsOpen()}>
          <div class="options">
            <Show when={repeats()}>
              <span id={id("jitter-label")}>Random timing</span>
              <div class="flex items-center gap-3">
                <input
                  type="range"
                  class="slider flex-1"
                  aria-labelledby={id("jitter-label")}
                  min={0}
                  max={MAX_JITTER_PERCENT}
                  step={5}
                  value={form.jitter}
                  style={{ "--fill": `${(form.jitter / MAX_JITTER_PERCENT) * 100}%` }}
                  onInput={(e) => setForm("jitter", Number(e.currentTarget.value))}
                />
                <span class="w-14 text-right tabular-nums">
                  {form.jitter === 0 ? "Off" : `±${form.jitter}%`}
                </span>
              </div>
            </Show>
            <Show when={clicksRepeatedly()}>
              <span>Double-click</span>
              <Toggle
                on={form.doubleClick}
                label="Double-click"
                onToggle={() => setForm("doubleClick", (on) => !on)}
              />
            </Show>
            <Show when={usesMouse()}>
              <span>Where to click</span>
              <div class="flex flex-wrap items-center gap-2">
                <Segmented
                  name={id("where")}
                  label="Where to click"
                  value={form.position || countdown() !== null ? "fixed" : "cursor"}
                  options={[
                    { value: "cursor", label: "At the cursor" },
                    { value: "fixed", label: "Fixed spot" },
                  ]}
                  onChange={(where) => {
                    if (where === "fixed") return pickPosition();
                    stopPicking();
                    setForm("position", null);
                  }}
                />
                <Show
                  when={countdown() !== null}
                  fallback={
                    <Show when={form.position}>
                      {(position) => (
                        <button type="button" class="button tabular-nums" onClick={pickPosition}>
                          <Icon name="target" /> {position().x}, {position().y}
                        </button>
                      )}
                    </Show>
                  }
                >
                  <span class="text-live tabular-nums" role="status">
                    Point at the spot: {countdown()}
                    <Show when={cursor()}>{(at) => ` (${at().x}, ${at().y})`}</Show>
                  </span>
                </Show>
              </div>
            </Show>
            <span>Stop by itself</span>
            <div class="flex flex-wrap items-center gap-2">
              <Segmented
                name={id("stop")}
                label="Stop by itself"
                value={!repeats() && form.stopAfter === "count" ? "never" : form.stopAfter}
                options={[
                  { value: "never" as StopAfter, label: "Never" },
                  ...(repeats() ? [{ value: "count" as StopAfter, label: "After a count" }] : []),
                  { value: "time", label: "After a time" },
                ]}
                onChange={(stopAfter) => setForm({ stopAfter })}
              />
              <Show when={form.stopAfter === "count" && repeats()}>
                <input
                  type="text"
                  inputMode="numeric"
                  autocomplete="off"
                  aria-label="Number of times"
                  class="field w-20"
                  value={form.stopCount}
                  onInput={(e) => setForm("stopCount", e.currentTarget.value)}
                />
                <span class="text-text-muted">times</span>
              </Show>
              <Show when={form.stopAfter === "time"}>
                <input
                  type="text"
                  inputMode="decimal"
                  autocomplete="off"
                  aria-label="Length of time"
                  class="field w-20"
                  value={form.stopTime}
                  onInput={(e) => setForm("stopTime", e.currentTarget.value.replace(",", "."))}
                />
                <select
                  class="field w-auto"
                  aria-label="Unit of time"
                  value={form.stopUnit}
                  onChange={(e) =>
                    setForm("stopUnit", e.currentTarget.value as keyof typeof TIME_UNITS)
                  }
                >
                  <option value="s">seconds</option>
                  <option value="min">minutes</option>
                  <option value="h">hours</option>
                </select>
              </Show>
            </div>
          </div>
        </Reveal>
      </div>

      <div class="flex items-end gap-2">
        <div class="flex-1">
          <Field label="Name" for={id("name")}>
            <input
              id={id("name")}
              type="text"
              class="field"
              autocomplete="off"
              maxLength={80}
              placeholder={suggestedName()}
              value={form.name}
              onInput={(e) => setForm("name", e.currentTarget.value)}
            />
          </Field>
        </div>
        <button type="button" class="button" onClick={() => props.onCancel()}>
          Cancel
        </button>
        <button type="submit" class="button button-primary" disabled={problem() !== null || saving()}>
          {props.submitLabel}
        </button>
      </div>
      <p class="text-warning empty:hidden -mt-2" aria-live="polite">
        {problem()}
      </p>
    </form>
  );
};

/** Split a saved limit into the form's fields, in the largest whole unit. */
function initialStop(options: MacroOptions) {
  const ms = options.max_duration_ms;
  const stopUnit: keyof typeof TIME_UNITS =
    ms === null ? "min" : ms % TIME_UNITS.h === 0 ? "h" : ms % TIME_UNITS.min === 0 ? "min" : "s";
  return {
    stopAfter: (options.max_count !== null ? "count" : ms !== null ? "time" : "never") as StopAfter,
    stopCount: String(options.max_count ?? 100),
    stopTime: ms === null ? "5" : String(ms / TIME_UNITS[stopUnit]),
    stopUnit,
  };
}

export default MacroForm;
