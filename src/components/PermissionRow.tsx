import type { Component } from "solid-js";
import { Show } from "solid-js";

interface PermissionRowProps {
  title: string;
  // null while the first check is still running.
  granted: boolean | null;
  pending: boolean;
  hint: string;
  buttonId: string;
  onRequest: () => void;
}

const PermissionRow: Component<PermissionRowProps> = (props) => (
  <div class="flex items-center gap-4">
    <div class="flex-1 min-w-0">
      <p class="font-semibold">{props.title}</p>
      <p class="text-text-muted">{props.hint}</p>
    </div>
    <Show
      when={props.granted === false}
      fallback={
        <span class={props.granted ? "text-text-muted" : "text-text-dim"}>
          {props.granted ? "Allowed" : "Checking…"}
        </span>
      }
    >
      <button
        id={props.buttonId}
        type="button"
        class="button button-primary"
        disabled={props.pending}
        onClick={() => props.onRequest()}
      >
        {props.pending ? "Waiting for you…" : "Allow"}
      </button>
    </Show>
  </div>
);

export default PermissionRow;
