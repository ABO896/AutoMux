import type { Component } from "solid-js";

// 16 × 16, drawn as strokes in the text colour.
const PATHS = {
  plus: "M8 3v10M3 8h10",
  close: "M4 4l8 8M12 4l-8 8",
  edit: "M3 13l.7-3L10.5 3.2a1.1 1.1 0 0 1 1.6 0l.7.7a1.1 1.1 0 0 1 0 1.6L6 12.3z",
  trash: "M3 4.5h10M6.5 4.5V3h3v1.5M4.5 4.5l.6 8.5h5.8l.6-8.5",
  chevron: "M4.5 6.5L8 10l3.5-3.5",
  back: "M9.5 4L5.5 8l4 4",
  settings: "M2.5 5h6M12.5 5h1M2.5 11h1M7.5 11h6M10.5 3.2v3.6M5.5 9.2v3.6",
  shrink: "M13 3L9.5 6.5M9.5 3.5v3h3M3 13l3.5-3.5M6.5 12.5v-3h-3",
  grow: "M9.5 6.5L13 3M10 3h3v3M6.5 9.5L3 13M3 10v3h3",
  refresh: "M12.6 6.2A5 5 0 1 0 13 8.8M13 3.5v3h-3",
  target: "M8 2v3M8 11v3M2 8h3M11 8h3M8 8h.01",
  check: "M3.5 8.5l3 3 6-7",
} as const;

export type IconName = keyof typeof PATHS;

const Icon: Component<{ name: IconName; class?: string }> = (props) => (
  <svg
    viewBox="0 0 16 16"
    class={`w-4 h-4 shrink-0 ${props.class ?? ""}`}
    fill="none"
    stroke="currentColor"
    stroke-width="1.5"
    stroke-linecap="round"
    stroke-linejoin="round"
    aria-hidden="true"
  >
    <path d={PATHS[props.name]} />
  </svg>
);

export default Icon;
