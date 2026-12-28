import type { Component, JSX } from "solid-js";
import { Show } from "solid-js";
import Icon from "./Icon";

interface BannerProps {
  id?: string;
  tone: "info" | "warning" | "danger";
  title: string;
  children?: JSX.Element;
  // Buttons, shown before the dismiss button.
  actions?: JSX.Element;
  // Omit for a banner that must stay until its cause is resolved.
  onDismiss?: () => void;
}

const Banner: Component<BannerProps> = (props) => (
  <div
    id={props.id}
    role={props.tone === "danger" ? "alert" : "status"}
    class="banner"
    data-tone={props.tone}
  >
    <div class="flex-1 min-w-0">
      <p class="font-semibold">{props.title}</p>
      <div class="text-text-muted break-words">{props.children}</div>
    </div>
    {props.actions}
    <Show when={props.onDismiss}>
      <button
        type="button"
        class="icon-button"
        aria-label="Dismiss"
        title="Dismiss"
        onClick={() => props.onDismiss?.()}
      >
        <Icon name="close" />
      </button>
    </Show>
  </div>
);

export default Banner;
