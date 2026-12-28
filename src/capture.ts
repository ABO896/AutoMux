import { createSignal } from "solid-js";
import { invoke } from "@tauri-apps/api/core";
import { IS_MACOS, domKeycodeToNative, formatChord, isModifierCode } from "./keymap";

/**
 * The modifiers held during a key event, as platform-native bits: CGEventFlags on
 * macOS, MOD_* on Windows. Pinned by `cg_event_flag_constants` and
 * `windows_mod_constants` in src-tauri/src/platform.
 */
function computeModifiers(e: KeyboardEvent): number {
  const [shift, ctrl, alt, meta] = IS_MACOS
    ? [0x020000, 0x040000, 0x080000, 0x100000]
    : [0x0004, 0x0002, 0x0001, 0x0008];
  return (
    (e.shiftKey ? shift : 0) |
    (e.ctrlKey ? ctrl : 0) |
    (e.altKey ? alt : 0) |
    (e.metaKey ? meta : 0)
  );
}

function notifyBackend(active: boolean) {
  invoke("set_capture_active", { active }).catch((e) =>
    console.error("set_capture_active failed:", e),
  );
}

/**
 * Records one key press for the field that asked. Only one field can record at a
 * time, because recording swallows every key press in the window.
 */
export function createKeyCapture() {
  // Which field is recording: "new:trigger", "edit:action:0", "engine", …
  const [slot, setSlot] = createSignal<string | null>(null);
  const [modifiers, setModifiers] = createSignal(0);
  const [error, setError] = createSignal<string | null>(null);
  let detach = () => {};

  function stop() {
    if (slot() !== null) notifyBackend(false);
    detach();
    detach = () => {};
    setSlot(null);
    setModifiers(0);
    setError(null);
  }

  /** `onCommit` receives the platform-native keycode and modifier bits. */
  function start(
    name: string,
    onCommit: (key: number, modifiers: number) => void,
    opts: { requireModifier?: boolean } = {},
  ) {
    stop();
    setSlot(name);
    notifyBackend(true);

    const onKeyDown = (e: KeyboardEvent) => {
      e.preventDefault();
      e.stopPropagation();
      if (e.isComposing || e.repeat) return;
      const mods = computeModifiers(e);
      setModifiers(mods);
      // A modifier on its own never commits.
      if (isModifierCode(e.code)) return;
      // Escape alone cancels; with a modifier it can be recorded.
      if (e.code === "Escape" && mods === 0) return stop();
      const key = domKeycodeToNative(e.code);
      if (key === null) {
        setError("This key is not supported. Try another one.");
        return;
      }
      if (opts.requireModifier && mods === 0) {
        setError(
          `Add ${IS_MACOS ? "Ctrl, Option, Shift or Cmd" : "Ctrl, Alt, Shift or Win"}, so normal typing does not set it off.`,
        );
        return;
      }
      stop();
      onCommit(key, mods);
    };
    const onKeyUp = (e: KeyboardEvent) => setModifiers(computeModifiers(e));
    document.addEventListener("keydown", onKeyDown, true);
    document.addEventListener("keyup", onKeyUp, true);
    window.addEventListener("blur", stop);
    detach = () => {
      document.removeEventListener("keydown", onKeyDown, true);
      document.removeEventListener("keyup", onKeyUp, true);
      window.removeEventListener("blur", stop);
    };
  }

  return {
    slot,
    start,
    stop,
    /** The modifiers held right now, for a live echo. */
    held: () => formatChord(null, modifiers()),
    recording: (name: string) => slot() === name,
    errorIn: (name: string) => (slot() === name ? error() : null),
    /** The backend may still think a page that was reloaded is recording. */
    reset: () => notifyBackend(false),
  };
}

export type KeyCapture = ReturnType<typeof createKeyCapture>;
