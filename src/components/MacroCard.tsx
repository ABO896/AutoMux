import type { Component } from "solid-js";
import { Show, For } from "solid-js";
import MacroForm, { type MacroFormProps } from "./MacroForm";
import KeyCaptureField from "./KeyCaptureField";
import Toggle from "./Toggle";
import { formatChord, resolveKeyName } from "../keymap";
import { formatStep, type MacroConfig, type RunningState } from "../App";

// D-13/D-14: one macro card — normal display, inline edit, and inline delete
// confirmation. All state is owned by App (only one card is ever in edit or
// confirm mode) and arrives as accessors read inline.
interface MacroCardProps {
  macro: MacroConfig;
  runningState: () => RunningState;
  // Friendly name of the target app, or null for a global macro.
  targetLabel: () => string | null;
  isEditing: () => boolean;
  editForm: MacroFormProps;
  onEditStart: () => void;
  onToggleEnabled: () => void;
  isConfirmingDelete: () => boolean;
  onDeleteStart: () => void;
  onDeleteConfirm: () => void;
  onDeleteCancel: () => void;

  // MIGR-02/D-01: rebind control offered directly on a flagged card.
  rebindRecording: () => boolean;
  rebindCaptureError: () => string | null;
  heldModifiers: () => string;
  onRebindStartCapture: () => void;
  onCancelCapture: () => void;
}

const DOT_CLASS: Record<RunningState, string> = {
  firing: "bg-success animate-pulse",
  combined: "bg-success animate-pulse",
  held: "bg-accent",
  waiting: "bg-warning",
  paused: "bg-warning",
  disabled: "bg-text-dim",
};

const MacroCard: Component<MacroCardProps> = (props) => {
  // MIGR-01: the one "needs a new trigger" test, shared with App's notice.
  const isFlagged = () => props.macro.legacy_trigger_key !== null;

  // States the toggle alone does not explain; plain on/off needs no text.
  const statusText = (): string | null => {
    switch (props.runningState()) {
      case "firing":
        return "Running";
      case "held":
        return "Holding";
      case "combined":
        return "Running (hold + repeat)";
      case "waiting":
        return props.targetLabel()
          ? `Waiting for ${props.targetLabel()}`
          : "Starts when you leave AutoMux";
      case "paused":
        return "Engine is off";
      default:
        return null;
    }
  };

  return (
    <div class="glass-card p-4">
      <Show
        when={!props.isConfirmingDelete()}
        fallback={
          <div class="flex items-center justify-between gap-3">
            <div class="flex-1 min-w-0">
              <p class="text-[15px] font-semibold text-text-main flex items-center min-w-0">
                <span class="shrink-0">Delete "</span>
                <span class="truncate min-w-0" title={props.macro.name}>
                  {props.macro.name}
                </span>
                <span class="shrink-0">"?</span>
              </p>
              <p class="text-[13px] text-text-dim mt-1">This can't be undone.</p>
            </div>
            <div class="flex items-center gap-1.5 shrink-0">
              <button
                type="button"
                onClick={() => props.onDeleteCancel()}
                class="px-2.5 py-1 rounded-md text-[11px] font-semibold bg-surface-alt border border-border text-text-muted hover:text-text-main transition-colors cursor-pointer"
              >
                Cancel
              </button>
              <button
                type="button"
                onClick={() => props.onDeleteConfirm()}
                class="px-2.5 py-1 rounded-md text-[11px] font-semibold bg-danger/10 text-danger border border-danger/20 hover:bg-danger/20 transition-colors cursor-pointer"
              >
                Delete
              </button>
            </div>
          </div>
        }
      >
        <Show when={!props.isEditing()} fallback={<MacroForm {...props.editForm} />}>
          <div class="flex items-center justify-between gap-2 mb-2">
            <div class={`flex items-center gap-2 flex-1 min-w-0 ${isFlagged() ? "opacity-60" : ""}`}>
              <span class={`w-2 h-2 rounded-full shrink-0 ${DOT_CLASS[props.runningState()]}`} />
              <span
                class="text-[15px] font-semibold text-text-main truncate"
                title={props.macro.name}
              >
                {props.macro.name}
              </span>
              <Show when={statusText()}>
                <span class="text-[11px] font-semibold text-text-dim truncate">{statusText()}</span>
              </Show>
            </div>
            <div class="flex items-center gap-1.5 shrink-0">
              <Toggle
                small
                on={() => props.macro.enabled}
                label={`Enable "${props.macro.name}"`}
                onToggle={() => props.onToggleEnabled()}
                disabledReason={() => (isFlagged() ? "Set a new hotkey first" : null)}
              />
              <button
                type="button"
                onClick={() => props.onEditStart()}
                class="px-2.5 py-1 rounded-md text-[11px] font-semibold transition-colors cursor-pointer
                       bg-surface-alt border border-border text-text-muted hover:text-text-main hover:border-border-hover"
                title="Edit macro"
                aria-label={`Edit "${props.macro.name}"`}
              >
                ✎
              </button>
              <button
                type="button"
                onClick={() => props.onDeleteStart()}
                class="px-2.5 py-1 rounded-md text-[11px] font-semibold transition-colors cursor-pointer
                       bg-danger/10 text-danger border border-danger/20 hover:bg-danger/20"
                title="Delete macro"
                aria-label={`Delete "${props.macro.name}"`}
              >
                ✕
              </button>
            </div>
          </div>

          {/* What it does, where, and what starts it */}
          <div class="flex flex-wrap items-center gap-1.5 text-[11px] font-semibold text-text-muted">
            <For each={props.macro.sequence.steps}>
              {(step) => (
                <span class="bg-surface-alt border border-border rounded px-2 py-0.5">
                  {formatStep(step, props.macro.trigger_mode)}
                </span>
              )}
            </For>
            <span
              class="px-1 truncate max-w-[14rem]"
              title={props.macro.target_app ?? "Works in any app"}
            >
              {props.targetLabel() ? `🎯 ${props.targetLabel()}` : "🌐 Any app"}
            </span>
            <span class="flex-1" />
            <Show
              when={isFlagged()}
              fallback={
                <span class={props.macro.trigger_key !== null ? "text-text-main" : "text-text-dim"}>
                  {props.macro.trigger_key !== null
                    ? formatChord(props.macro.trigger_key, props.macro.trigger_modifiers)
                    : "No hotkey"}
                </span>
              }
            >
              <span class="bg-warning/10 text-warning border border-warning/20 rounded-full px-2 py-0.5">
                Was: {resolveKeyName(props.macro.legacy_trigger_key!)}, needs a modifier
              </span>
              <KeyCaptureField
                name="New hotkey"
                label={() => "Set new key…"}
                hasValue={() => false}
                recording={props.rebindRecording}
                heldModifiers={props.heldModifiers}
                onStartCapture={() => props.onRebindStartCapture()}
                onCancelRecording={() => props.onCancelCapture()}
                captureError={props.rebindCaptureError}
                compact
              />
            </Show>
          </div>
        </Show>
      </Show>
    </div>
  );
};

export default MacroCard;
