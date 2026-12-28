import { Show, type Component, type JSX } from "solid-js";
import Icon from "./Icon";
import KeyCaptureField from "./KeyCaptureField";
import Reveal from "./Reveal";
import Rhythm from "./Rhythm";
import Toggle from "./Toggle";
import type { KeyCapture } from "../capture";
import { formatChord, resolveKeyName } from "../keymap";
import {
  effectiveSteps,
  formatDuration,
  formatRate,
  formatStep,
  plural,
  type MacroConfig,
  type RunningState,
  type RunStats,
} from "../types";

interface MacroRowProps {
  macro: MacroConfig;
  state: RunningState;
  // Friendly name of the target app, or null for a macro that runs anywhere.
  target: string | null;
  // Since it was last switched on; kept after it stopped at its own limit.
  stats: RunStats | undefined;
  // Its hotkey is the one that switches AutoMux on and off.
  hotkeyTaken: boolean;
  capture: KeyCapture;
  onToggle: () => void;
  onRebind: (key: number, modifiers: number) => void;
  editing: boolean;
  onEdit: () => void;
  // The edit form; only read while editing.
  children: JSX.Element;
  confirmingDelete: boolean;
  onDelete: () => void;
  onDeleteConfirm: () => void;
  onDeleteCancel: () => void;
}

const MacroRow: Component<MacroRowProps> = (props) => {
  const flagged = () => props.macro.legacy_trigger_key !== null;

  const description = () => {
    const { options } = props.macro;
    const steps = effectiveSteps(props.macro).map((step) => formatStep(step, options));
    let text = steps.map((s, i) => (i === 0 ? s : s.charAt(0).toLowerCase() + s.slice(1))).join(" + ");
    if (options.position) text += ` at ${options.position.x}, ${options.position.y}`;
    if (props.target) text += ` in ${props.target}`;
    if (options.max_count) text += `, stops after ${plural(options.max_count, "time")}`;
    if (options.max_duration_ms) text += `, stops after ${formatDuration(options.max_duration_ms)}`;
    return text;
  };

  // What the switch and the strip do not already say.
  const status = (): string | null => {
    if (props.state === "engine-off") return "AutoMux is off";
    if (props.state === "waiting")
      return props.target ? `Waiting for ${props.target}` : "Starts when you leave AutoMux";
    const stats = props.stats;
    if (!stats || (props.state === "off" && !stats.finished)) return null;
    if (props.state === "off")
      return stats.count > 0 ? `Done, ran ${plural(stats.count, "time")}` : "Done";
    const rate = stats.per_second === null ? "" : `${formatRate(stats.per_second)} a second, `;
    return stats.count > 0 ? `${rate}${plural(stats.count, "time")} so far` : null;
  };

  return (
    <article class="macro" data-id={props.macro.id} data-state={props.state}>
      <Show
        when={!props.confirmingDelete}
        fallback={
          <div class="flex items-center gap-2 p-3 min-h-16">
            <p class="flex-1 min-w-0 font-semibold break-words">Delete "{props.macro.name}" for good?</p>
            <button type="button" class="button" onClick={() => props.onDeleteCancel()}>
              Keep
            </button>
            <button type="button" class="button button-danger" onClick={() => props.onDeleteConfirm()}>
              Delete
            </button>
          </div>
        }
      >
        <div class="flex items-center gap-3 p-3">
          <Toggle
            on={props.macro.enabled}
            label={`Run "${props.macro.name}"`}
            onToggle={() => props.onToggle()}
            disabledReason={flagged() ? "Set a new hotkey first" : null}
          />
          <div class="flex-1 min-w-0">
            <div class="flex items-baseline gap-3">
              <h3 class="macro-name" title={props.macro.name}>
                {props.macro.name}
              </h3>
              <Show when={status()}>
                <span class="macro-status">{status()}</span>
              </Show>
            </div>
            <p class="text-text-muted">{description()}</p>
          </div>
          <Show when={props.macro.trigger_key !== null}>
            <kbd title={props.hotkeyTaken ? "This hotkey switches AutoMux on and off" : "Starts and stops it"} data-taken={props.hotkeyTaken}>
              {formatChord(props.macro.trigger_key, props.macro.trigger_modifiers)}
            </kbd>
          </Show>
          <div class="flex">
            <button
              type="button"
              class="icon-button"
              aria-expanded={props.editing}
              aria-label={`Edit "${props.macro.name}"`}
              title="Edit"
              onClick={() => props.onEdit()}
            >
              <Icon name="edit" />
            </button>
            <button
              type="button"
              class="icon-button hover:text-danger"
              aria-label={`Delete "${props.macro.name}"`}
              title="Delete"
              onClick={() => props.onDelete()}
            >
              <Icon name="trash" />
            </button>
          </div>
        </div>
        <Show when={flagged() || props.hotkeyTaken}>
          <div class="flex flex-wrap items-center gap-2 px-3 pb-3 text-warning">
            <Show
              when={flagged()}
              fallback="Its hotkey also switches AutoMux on and off, so it does not start this macro. Edit it to pick another."
            >
              <span>
                {resolveKeyName(props.macro.legacy_trigger_key!)} on its own is no longer allowed as a
                hotkey.
              </span>
              <KeyCaptureField
                name="New hotkey"
                capture={props.capture}
                slot={`rebind:${props.macro.id}`}
                value={null}
                placeholder="Set a new one"
                requireModifier
                onCommit={(key, modifiers) => props.onRebind(key, modifiers)}
              />
            </Show>
          </div>
        </Show>
        <Reveal when={props.editing}>
          <div class="p-3 pt-1">{props.children}</div>
        </Reveal>
      </Show>
      <Show when={!props.editing}>
        <Rhythm
          steps={effectiveSteps(props.macro)}
          jitter={props.macro.options.jitter_percent}
          running={props.state === "running"}
        />
      </Show>
    </article>
  );
};

export default MacroRow;
