import type { Component, JSX } from "solid-js";
import { Show, For, Index, onMount } from "solid-js";
import KeyCaptureField from "./KeyCaptureField";
import { formatChord, resolveKeyName } from "../keymap";
import {
  appLabel,
  type ActionSequence,
  type ActionStep,
  type InputEvent,
  type RunningApp,
  type TriggerMode,
} from "../App";

// Mirror MIN_INTERVAL_MS / MAX_INTERVAL_MS in src-tauri/src/scheduler/mod.rs.
const MIN_INTERVAL_MS = 50;
const MAX_INTERVAL_MS = 24 * 60 * 60 * 1000;

// D-13: the field set shared by the "New Macro" panel and the inline card
// edit, so the two can never produce different shapes for the same input.
export interface MacroFormSubmitValues {
  name: string;
  sequence: ActionSequence;
  intervalMs: number;
  triggerMode: TriggerMode;
  targetApp: string | null;
  triggerKey: number | null;
  triggerModifiers: number;
}

// One editable action. All of a macro's actions run at the same time.
export interface StepFields {
  input: "Left" | "Right" | "Middle" | "KeyPress";
  // D-11/D-12: the key a Key Press sends — separate from the trigger.
  key: number | null;
  hold: boolean;
  // Kept as typed text; ignored while `hold` is on.
  interval: string;
}

export const NEW_STEP: StepFields = { input: "Left", key: null, hold: false, interval: "100" };

// Every signal is owned by App and passed as accessor + callback; this form
// has no state of its own. Props are read inline, never destructured.
export interface MacroFormProps {
  // Prefix for element ids: the new and edit forms can be open together.
  idPrefix: string;
  name: () => string;
  onNameChange: (v: string) => void;
  steps: () => StepFields[];
  onStepChange: (index: number, change: Partial<StepFields>) => void;
  onStepAdd: () => void;
  onStepRemove: (index: number) => void;
  target: () => string;
  onTargetChange: (v: string) => void;
  apps: () => RunningApp[];
  appsLoading: () => boolean;
  appsError: () => boolean;
  onRefreshApps: () => void;

  triggerKeyCode: () => number | null;
  triggerKeyModifiers: () => number;
  triggerKeyRecording: () => boolean;
  triggerCaptureError: () => string | null;
  onTriggerKeyStartCapture: () => void;
  onTriggerKeyClear: () => void;

  actionKeyRecording: (index: number) => boolean;
  onActionKeyStartCapture: (index: number) => void;

  heldModifiers: () => string;
  onCancelCapture: () => void;

  submitLabel: string;
  onSubmit: (values: MacroFormSubmitValues) => void;
  onCancel: () => void;
}

const FIELD =
  "w-full bg-background border border-border rounded-lg px-3 py-2 text-sm text-text-main " +
  "focus:outline-none focus:border-accent transition-colors placeholder:text-text-dim";

const Field: Component<{ label: string; for?: string; class?: string; children: JSX.Element }> = (
  props,
) => (
  <div class={`flex flex-col gap-1 min-w-0 ${props.class ?? ""}`}>
    <label for={props.for} class="text-[11px] font-medium text-text-muted">
      {props.label}
    </label>
    {props.children}
  </div>
);

const MacroForm: Component<MacroFormProps> = (props) => {
  let nameInput: HTMLInputElement | undefined;
  onMount(() => nameInput?.focus());
  const id = (field: string) => `${props.idPrefix}-${field}`;

  const intervalValid = (step: StepFields) => {
    const ms = Number(step.interval);
    return Number.isInteger(ms) && ms >= MIN_INTERVAL_MS && ms <= MAX_INTERVAL_MS;
  };
  const rate = (step: StepFields) => {
    const perSecond = 1000 / Number(step.interval);
    return perSecond >= 1
      ? `≈ ${Number(perSecond.toFixed(1))} per second`
      : `every ${Number((Number(step.interval) / 1000).toFixed(1))} s`;
  };
  const inputId = (step: StepFields) => (step.input === "KeyPress" ? `Key ${step.key}` : step.input);

  // The first thing that still has to be fixed before the form can be saved.
  const problem = (): string | null => {
    const steps = props.steps();
    if (!props.name().trim()) return "Give the macro a name.";
    if (steps.some((s) => s.input === "KeyPress" && s.key === null))
      return "Choose which key to press.";
    if (steps.some((s) => !s.hold && !intervalValid(s)))
      return `Interval must be a whole number from ${MIN_INTERVAL_MS} to ${MAX_INTERVAL_MS} ms.`;
    // Two actions on one button would release each other's presses.
    if (new Set(steps.map(inputId)).size < steps.length)
      return "Each action needs a different button or key.";
    return null;
  };

  // A saved target that is not running has no entry in the list; show it
  // anyway, or the select would look empty.
  const targetMissing = () =>
    props.target() !== "" && !props.apps().some((app) => app.identifier === props.target());
  const optionLabel = (app: RunningApp) =>
    props.apps().filter((other) => other.display_name === app.display_name).length > 1
      ? `${app.display_name} (${app.identifier})`
      : app.display_name;

  function handleSubmit(e: SubmitEvent) {
    e.preventDefault();
    if (problem() !== null) return;
    const steps = props.steps();
    const toStep = (s: StepFields): ActionStep => {
      const input: InputEvent = s.input === "KeyPress" ? { Key: s.key! } : { MouseButton: s.input };
      return s.hold
        ? { SustainedHold: { input } }
        : { InterleavedInterval: { input, interval_ms: Number(s.interval) } };
    };
    props.onSubmit({
      name: props.name().trim(),
      sequence: { steps: steps.map(toStep) },
      intervalMs: Number(steps.find((s) => !s.hold)?.interval ?? 100),
      triggerMode: steps.every((s) => s.hold) ? "Hold" : "Pulse",
      targetApp: props.target() || null,
      triggerKey: props.triggerKeyCode(),
      triggerModifiers: props.triggerKeyModifiers(),
    });
  }

  return (
    <form
      class="flex flex-col gap-3"
      onSubmit={handleSubmit}
      onKeyDown={(e) => {
        if (e.key === "Escape") props.onCancel();
      }}
    >
      <Field label="Name" for={id("name")}>
        <input
          ref={nameInput}
          id={id("name")}
          type="text"
          maxLength={80}
          placeholder="e.g. AFK Farm"
          value={props.name()}
          onInput={(e) => props.onNameChange(e.currentTarget.value)}
          class={FIELD}
        />
      </Field>

      {/* Index, not For: editing a field replaces the step object, and For
          would then rebuild the row and drop focus while typing. */}
      <Index each={props.steps()}>
        {(step, index) => (
          <fieldset class="flex flex-col gap-3 border border-border rounded-lg p-3 min-w-0">
            <legend class="sr-only">Action {index + 1}</legend>
            <div class="flex items-end gap-2">
              <Field label={`Action ${index + 1}`} for={id(`input-${index}`)} class="flex-1">
                <select
                  id={id(`input-${index}`)}
                  value={step().input}
                  onChange={(e) =>
                    props.onStepChange(index, {
                      input: e.currentTarget.value as StepFields["input"],
                    })
                  }
                  class={FIELD}
                >
                  <option value="Left">🖱 Left Click</option>
                  <option value="Right">🖱 Right Click</option>
                  <option value="Middle">🖱 Middle Click</option>
                  <option value="KeyPress">⌨ Key Press</option>
                </select>
              </Field>
              <Field label="How" for={id(`mode-${index}`)} class="flex-1">
                <select
                  id={id(`mode-${index}`)}
                  value={step().hold ? "hold" : "repeat"}
                  onChange={(e) =>
                    props.onStepChange(index, { hold: e.currentTarget.value === "hold" })
                  }
                  class={FIELD}
                >
                  <option value="repeat">⏱ Repeat</option>
                  <option value="hold">🔒 Hold down</option>
                </select>
              </Field>
              <Show when={props.steps().length > 1}>
                <button
                  type="button"
                  onClick={() => props.onStepRemove(index)}
                  aria-label={`Remove action ${index + 1}`}
                  title="Remove action"
                  class="px-2.5 py-2 text-sm rounded-lg border border-border text-text-muted hover:text-danger
                         hover:border-danger/40 transition-colors cursor-pointer"
                >
                  ✕
                </button>
              </Show>
            </div>
            <Show when={step().input === "KeyPress" || !step().hold}>
              <div class="grid grid-cols-2 gap-3">
                <Show when={step().input === "KeyPress"}>
                  <Field label="Key to press">
                    <KeyCaptureField
                      name="Key to press"
                      label={() =>
                        step().key !== null ? resolveKeyName(step().key!) : "Click to set key…"
                      }
                      hasValue={() => step().key !== null}
                      recording={() => props.actionKeyRecording(index)}
                      heldModifiers={props.heldModifiers}
                      onStartCapture={() => props.onActionKeyStartCapture(index)}
                      onCancelRecording={() => props.onCancelCapture()}
                    />
                  </Field>
                </Show>
                {/* A held input never repeats, so it has no interval. */}
                <Show when={!step().hold}>
                  <Field label="Repeat every (ms)" for={id(`interval-${index}`)}>
                    <input
                      id={id(`interval-${index}`)}
                      type="number"
                      min={MIN_INTERVAL_MS}
                      max={MAX_INTERVAL_MS}
                      step={1}
                      value={step().interval}
                      onInput={(e) =>
                        props.onStepChange(index, { interval: e.currentTarget.value })
                      }
                      class={FIELD}
                    />
                    <Show when={intervalValid(step())}>
                      <span class="text-[11px] text-text-dim">{rate(step())}</span>
                    </Show>
                  </Field>
                </Show>
              </div>
            </Show>
          </fieldset>
        )}
      </Index>
      <div class="flex items-center gap-2">
        <button
          type="button"
          onClick={() => props.onStepAdd()}
          class="px-2.5 py-1 rounded-md bg-accent/10 border border-accent/30 text-accent text-xs font-medium
                 hover:bg-accent/20 transition-colors cursor-pointer"
        >
          + Add action
        </button>
        <span class="text-[11px] text-text-dim">All actions run at the same time.</span>
      </div>

      <div class="grid grid-cols-2 gap-3">
        <Field label="Works in" for={id("target")}>
          <div class="flex gap-1">
            {/* `selected` per option, not `value` on the select: options
                arrive after the select, and `value` is not re-applied. */}
            <select
              id={id("target")}
              onChange={(e) => props.onTargetChange(e.currentTarget.value)}
              class={FIELD}
            >
              <option value="" selected={props.target() === ""}>
                🌐 Any app
              </option>
              <Show when={targetMissing()}>
                <option value={props.target()} selected>
                  {appLabel(props.target(), props.apps())} (not running)
                </option>
              </Show>
              <For each={props.apps()}>
                {(app) => (
                  <option
                    value={app.identifier}
                    title={app.identifier}
                    selected={props.target() === app.identifier}
                  >
                    {optionLabel(app)}
                  </option>
                )}
              </For>
            </select>
            <button
              type="button"
              onClick={() => props.onRefreshApps()}
              disabled={props.appsLoading()}
              aria-label="Refresh app list"
              title="Refresh app list"
              class="px-2 rounded-lg border border-border text-text-muted hover:text-text-main hover:border-border-hover
                     transition-colors cursor-pointer disabled:opacity-50"
            >
              ↻
            </button>
          </div>
          <Show when={props.appsError()}>
            <span class="text-[11px] text-danger" role="alert">
              Could not list running apps. Try refreshing.
            </span>
          </Show>
        </Field>
        <Field label="Hotkey (optional)">
          <KeyCaptureField
            name="Hotkey"
            label={() =>
              props.triggerKeyCode() !== null
                ? formatChord(props.triggerKeyCode(), props.triggerKeyModifiers())
                : "Click to set…"
            }
            hasValue={() => props.triggerKeyCode() !== null}
            recording={props.triggerKeyRecording}
            heldModifiers={props.heldModifiers}
            captureError={props.triggerCaptureError}
            onStartCapture={() => props.onTriggerKeyStartCapture()}
            onCancelRecording={() => props.onCancelCapture()}
            onClear={() => props.onTriggerKeyClear()}
          />
        </Field>
      </div>

      <div class="flex items-center gap-2">
        <p class="flex-1 text-[11px] text-text-dim" aria-live="polite">
          {problem()}
        </p>
        <button
          type="button"
          onClick={() => props.onCancel()}
          class="px-4 py-2 rounded-lg text-xs font-medium transition-colors cursor-pointer
                 bg-surface-alt border border-border text-text-muted hover:text-text-main"
        >
          Cancel
        </button>
        <button
          type="submit"
          disabled={problem() !== null}
          class="px-4 py-2 rounded-lg bg-accent text-white text-xs font-medium
                 hover:bg-accent/80 transition-colors disabled:opacity-40 disabled:cursor-not-allowed cursor-pointer"
        >
          {props.submitLabel}
        </button>
      </div>
    </form>
  );
};

export default MacroForm;
