import { createSignal, onCleanup } from "solid-js";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type { UpdateInfo } from "./types";

/** Finding and installing new versions. See src-tauri/src/update.rs. */
export function createUpdater(onError: (title: string, message: string) => void) {
  const [available, setAvailable] = createSignal<UpdateInfo | null>(null);
  const [status, setStatus] = createSignal<"idle" | "checking" | "latest" | "failed">("idle");
  // 0 to 1 while downloading, null otherwise.
  const [progress, setProgress] = createSignal<number | null>(null);

  const unlisten = listen<{ downloaded: number; total: number | null }>("update-progress", (e) =>
    setProgress(e.payload.total ? e.payload.downloaded / e.payload.total : 0),
  );
  onCleanup(() => void unlisten.then((stop) => stop()));

  async function check() {
    if (status() === "checking") return;
    setStatus("checking");
    try {
      setAvailable(await invoke<UpdateInfo | null>("check_for_update"));
      setStatus(available() ? "idle" : "latest");
    } catch (e) {
      console.error("check_for_update failed:", e);
      setStatus("failed");
    }
  }

  /** Restarts the app if it works. */
  async function install() {
    if (progress() !== null) return;
    setProgress(0);
    try {
      await invoke("install_update");
    } catch (e) {
      setProgress(null);
      onError("Could not update", `${e} This version keeps working.`);
    }
  }

  return { available, status, progress, check, install };
}

export type Updater = ReturnType<typeof createUpdater>;
