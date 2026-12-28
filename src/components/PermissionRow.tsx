import type { Component } from "solid-js";
import { Show } from "solid-js";

interface PermissionRowProps {
  title: string;
  // null while the first check is still running.
  granted: () => boolean | null;
  pending: () => boolean;
  hint: string;
  buttonId: string;
  onRequest: () => void;
}

const PermissionRow: Component<PermissionRowProps> = (props) => {
  const status = () => {
    if (props.granted() === true)
      return { text: "Granted", color: "text-success", dot: "bg-success" };
    if (props.granted() === null)
      return { text: "Checking…", color: "text-text-dim", dot: "bg-text-dim" };
    if (props.pending())
      return { text: "Waiting for you…", color: "text-warning", dot: "bg-warning status-pulse" };
    return { text: "Not granted", color: "text-danger", dot: "bg-danger status-pulse" };
  };
  return (
    <div>
      <div class="flex items-center justify-between mb-1">
        <span class="text-xs font-medium text-text-main">{props.title}</span>
        <span class="flex items-center gap-1.5">
          <span class={`w-2 h-2 rounded-full ${status().dot}`} />
          <span class={`text-[11px] font-medium ${status().color}`}>{status().text}</span>
        </span>
      </div>
      <p class="text-xs text-text-dim">{props.hint}</p>
      <Show when={props.granted() === false && !props.pending()}>
        <button
          id={props.buttonId}
          type="button"
          onClick={() => props.onRequest()}
          class="mt-2 w-full py-1.5 rounded-lg bg-accent/10 border border-accent/30 text-accent text-xs font-medium
                 hover:bg-accent/20 hover:border-accent/50 transition-all duration-200 cursor-pointer"
        >
          Grant Access
        </button>
      </Show>
    </div>
  );
};

export default PermissionRow;
