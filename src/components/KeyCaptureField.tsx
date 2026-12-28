import type { Component } from "solid-js";
import { onCleanup, Show } from "solid-js";
import Icon from "./Icon";
import type { KeyCapture } from "../capture";

interface KeyCaptureFieldProps {
  // What is being set, for assistive tech, e.g. "Hotkey".
  name: string;
  capture: KeyCapture;
  // This field's name in `capture`.
  slot: string;
  // The recorded key as text, or null for none.
  value: string | null;
  placeholder: string;
  requireModifier?: boolean;
  onCommit: (key: number, modifiers: number) => void;
  // When given, a recorded value can be removed.
  onClear?: () => void;
}

/** A button that records the next key press. */
const KeyCaptureField: Component<KeyCaptureFieldProps> = (props) => {
  const recording = () => props.capture.recording(props.slot);
  // Recording swallows all key presses, so it must not outlive the field.
  const slot = props.slot;
  const capture = props.capture;
  onCleanup(() => {
    if (capture.recording(slot)) capture.stop();
  });
  const text = () => {
    if (!recording()) return props.value ?? props.placeholder;
    return props.capture.held() ? `${props.capture.held()} …` : "Press a key…";
  };
  const removable = () => !recording() && props.value !== null && props.onClear;

  return (
    <div class="min-w-0">
      <div class="flex items-center gap-1">
        <button
          type="button"
          aria-label={`${props.name}: ${text()}`}
          onClick={() =>
            props.capture.start(props.slot, props.onCommit, {
              requireModifier: props.requireModifier,
            })
          }
          class="field capture"
          data-recording={recording()}
          data-empty={props.value === null}
        >
          {text()}
        </button>
        <Show when={recording() || removable()}>
          <button
            type="button"
            class="icon-button"
            aria-label={`${recording() ? "Cancel setting" : "Remove"} ${props.name}`}
            title={recording() ? "Cancel" : "Remove"}
            onClick={() => (recording() ? props.capture.stop() : props.onClear?.())}
          >
            <Icon name="close" />
          </button>
        </Show>
      </div>
      <Show when={props.capture.errorIn(props.slot)}>
        {(message) => (
          <p class="text-xs text-danger mt-1" role="alert">
            {message()}
          </p>
        )}
      </Show>
    </div>
  );
};

export default KeyCaptureField;
