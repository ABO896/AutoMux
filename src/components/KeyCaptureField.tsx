import type { Component } from "solid-js";
import { Show } from "solid-js";

// D-12: reusable key-capture widget, used for trigger chords, the Key Press
// action and the rebind control on flagged cards. App owns the single keydown
// listener (T-03-08); this component only reflects state and delegates.
// Props are accessors read inline, never destructured.
interface KeyCaptureFieldProps {
  // What is being set, for assistive tech, e.g. "Hotkey".
  name: string;
  // Text when not recording: the committed key, or a placeholder.
  label: () => string;
  // Whether `label()` is a committed value rather than a placeholder.
  hasValue: () => boolean;
  // Whether THIS instance is the one capturing.
  recording: () => boolean;
  // Live echo of the modifiers held while recording ("" when none).
  heldModifiers: () => string;
  onStartCapture: () => void;
  onCancelRecording: () => void;
  // When given, a committed value can be removed.
  onClear?: () => void;
  // Smaller styling for the macro card's meta row.
  compact?: boolean;
  // D-06: why the last key press was rejected.
  captureError?: () => string | null;
}

const KeyCaptureField: Component<KeyCaptureFieldProps> = (props) => {
  const text = () => {
    if (!props.recording()) return props.label();
    return props.heldModifiers() ? `${props.heldModifiers()} …` : "Press a key…";
  };
  const tone = () => {
    if (props.recording()) return "border-accent text-accent";
    return props.hasValue()
      ? "border-border text-text-main hover:border-border-hover"
      : "border-border text-text-dim hover:border-border-hover hover:text-text-main";
  };
  const sideButton =
    "text-text-dim hover:text-text-main leading-none cursor-pointer px-1.5 py-1 rounded";

  return (
    <div class="flex flex-col min-w-0">
      <div class="flex items-center gap-1">
        <button
          type="button"
          aria-label={`${props.name}: ${text()}`}
          onClick={() => props.onStartCapture()}
          class={`border cursor-pointer text-left truncate transition-colors ${
            props.compact
              ? "px-1.5 py-0.5 rounded border-dashed text-[11px] font-semibold"
              : "flex-1 bg-background rounded-lg px-3 py-2 text-sm"
          } ${tone()}`}
        >
          {text()}
        </button>
        <Show when={props.recording()}>
          <button
            type="button"
            class={sideButton}
            aria-label={`Cancel setting ${props.name}`}
            onClick={() => props.onCancelRecording()}
          >
            ✕
          </button>
        </Show>
        <Show when={!props.recording() && props.hasValue() && props.onClear}>
          <button
            type="button"
            class={sideButton}
            aria-label={`Remove ${props.name}`}
            title={`Remove ${props.name}`}
            onClick={() => props.onClear?.()}
          >
            ✕
          </button>
        </Show>
      </div>
      <Show when={props.captureError?.()}>
        {(message) => (
          <p class="text-[11px] text-danger mt-1 max-w-[16rem]" role="alert">
            {message()}
          </p>
        )}
      </Show>
    </div>
  );
};

export default KeyCaptureField;
