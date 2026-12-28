import type { Component, JSX } from "solid-js";
import { Show } from "solid-js";

export type BannerTone = "accent" | "warning" | "danger";

// Full class strings, so Tailwind's scanner can see them.
const BOX: Record<BannerTone, string> = {
  accent: "bg-accent/10 border-accent/20",
  warning: "bg-warning/10 border-warning/20",
  danger: "bg-danger/10 border-danger/20",
};
const TEXT: Record<BannerTone, string> = {
  accent: "text-accent",
  warning: "text-warning",
  danger: "text-danger",
};

interface BannerProps {
  id?: string;
  tone: BannerTone;
  icon: string;
  title: string;
  children: JSX.Element;
  dismissLabel?: string;
  // Omit for a banner that must stay until its cause is resolved.
  onDismiss?: () => void;
}

const Banner: Component<BannerProps> = (props) => (
  <div
    id={props.id}
    role={props.tone === "danger" ? "alert" : "status"}
    class={`border rounded-lg p-3 flex items-center gap-3 ${BOX[props.tone]}`}
  >
    <span class={`text-base ${TEXT[props.tone]}`} aria-hidden="true">
      {props.icon}
    </span>
    <div class="flex-1 min-w-0">
      <p class={`text-xs font-medium ${TEXT[props.tone]}`}>{props.title}</p>
      <p class="text-[11px] text-text-muted break-words">{props.children}</p>
    </div>
    <Show when={props.onDismiss}>
      <button
        type="button"
        onClick={() => props.onDismiss?.()}
        class="text-[11px] text-text-muted hover:text-text-main transition-colors duration-200 cursor-pointer shrink-0"
      >
        {props.dismissLabel ?? "Dismiss"}
      </button>
    </Show>
  </div>
);

export default Banner;
