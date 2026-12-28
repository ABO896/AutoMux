import type { Component } from "solid-js";

interface ToggleProps {
  id?: string;
  on: () => boolean;
  // Full accessible name, e.g. `Enable "AFK Farm"`.
  label: string;
  onToggle: () => void;
  // Set when the control cannot be used; shown as the tooltip.
  disabledReason?: () => string | null;
  small?: boolean;
}

// Labelled on/off switch. The state is always spelled out next to the track,
// so it never depends on colour alone.
const Toggle: Component<ToggleProps> = (props) => {
  const reason = () => props.disabledReason?.() ?? null;
  return (
    <button
      id={props.id}
      type="button"
      role="switch"
      aria-checked={props.on()}
      aria-label={props.label}
      disabled={reason() !== null}
      title={reason() ?? (props.on() ? "On — click to turn off" : "Off — click to turn on")}
      onClick={() => props.onToggle()}
      class="flex items-center gap-1.5 cursor-pointer disabled:cursor-not-allowed disabled:opacity-50 rounded-full"
    >
      <span
        class={`text-[11px] font-semibold w-6 text-right ${props.on() ? "text-accent" : "text-text-dim"}`}
      >
        {props.on() ? "On" : "Off"}
      </span>
      <span class={`toggle-track ${props.small ? "toggle-small" : ""}`} data-active={props.on()}>
        <span class="toggle-thumb" />
      </span>
    </button>
  );
};

export default Toggle;
