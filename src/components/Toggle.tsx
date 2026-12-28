import type { Component } from "solid-js";

interface ToggleProps {
  id?: string;
  on: boolean;
  // Full accessible name, e.g. `Run "AFK Farm"`.
  label: string;
  onToggle: () => void;
  // Set when the control cannot be used; shown as the tooltip.
  disabledReason?: string | null;
  size?: "large";
}

// The knob carries an I or O like a power switch, so the state never depends on
// colour alone.
const Toggle: Component<ToggleProps> = (props) => (
  <button
    id={props.id}
    type="button"
    role="switch"
    aria-checked={props.on}
    aria-label={props.label}
    disabled={!!props.disabledReason}
    title={props.disabledReason ?? (props.on ? "On. Click to turn off." : "Off. Click to turn on.")}
    onClick={() => props.onToggle()}
    class={`toggle ${props.size === "large" ? "toggle-large" : ""}`}
  >
    <span class="toggle-knob" />
  </button>
);

export default Toggle;
