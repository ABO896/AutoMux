import { createEffect, createSignal, For, onCleanup, Show, type Component } from "solid-js";
import { invoke } from "@tauri-apps/api/core";
import Icon from "./Icon";
import { plural, type ProfileSummary } from "../types";

interface ProfileMenuProps {
  active: string;
  onError: (title: string, message: string) => void;
  // A different set of macros is loaded now.
  onSwitched: () => void;
}

/** The profile in use, and a menu to switch, save and delete profiles. */
const ProfileMenu: Component<ProfileMenuProps> = (props) => {
  let root: HTMLDivElement | undefined;
  let button: HTMLButtonElement | undefined;
  const [open, setOpen] = createSignal(false);
  const [profiles, setProfiles] = createSignal<ProfileSummary[]>([]);
  const [name, setName] = createSignal("");
  const [busy, setBusy] = createSignal(false);
  const [confirmingReplace, setConfirmingReplace] = createSignal(false);
  const [confirmingDelete, setConfirmingDelete] = createSignal<string | null>(null);

  const typed = () => name().trim();
  // File systems ignore case, so typing "farm" means the existing "Farm".
  const existing = () =>
    profiles().find((p) => p.name.toLowerCase() === typed().toLowerCase())?.name;

  async function refresh() {
    setProfiles(await invoke<ProfileSummary[]>("list_profiles"));
  }

  /** Returns whether it worked. */
  async function run(title: string, action: () => Promise<unknown>): Promise<boolean> {
    if (busy()) return false;
    setBusy(true);
    try {
      await action();
      // Only the list in this menu; the action itself has worked.
      await refresh().catch((e) => console.error("list_profiles failed:", e));
      return true;
    } catch (e) {
      props.onError(title, String(e));
      return false;
    } finally {
      setBusy(false);
    }
  }

  function toggle() {
    setOpen((o) => !o);
    setConfirmingDelete(null);
    setConfirmingReplace(false);
    setName("");
    if (open()) void refresh().catch((e) => props.onError("Could not list the profiles", String(e)));
  }

  createEffect(() => {
    if (!open()) return;
    const onPointer = (e: PointerEvent) => {
      if (!root?.contains(e.target as Node)) setOpen(false);
    };
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== "Escape") return;
      setOpen(false);
      button?.focus();
    };
    document.addEventListener("pointerdown", onPointer);
    document.addEventListener("keydown", onKey);
    onCleanup(() => {
      document.removeEventListener("pointerdown", onPointer);
      document.removeEventListener("keydown", onKey);
    });
  });

  async function handleLoad(profile: string) {
    if (await run("Could not load the profile", () => invoke("load_profile", { name: profile }))) {
      setOpen(false);
      props.onSwitched();
    }
  }

  async function handleSave(e: SubmitEvent) {
    e.preventDefault();
    if (existing() !== undefined && existing() !== props.active && !confirmingReplace()) {
      setConfirmingReplace(true);
      return;
    }
    const target = existing() ?? typed();
    if (await run("Could not save the profile", () => invoke("save_profile", { name: target }))) {
      setOpen(false);
    }
  }

  return (
    <div ref={root} class="relative">
      <button
        ref={button}
        type="button"
        id="btn-profiles"
        class="profile-button"
        aria-haspopup="dialog"
        aria-expanded={open()}
        title="Switch profile"
        onClick={toggle}
      >
        <span class="truncate">{props.active}</span>
        <Icon name="chevron" />
      </button>
      <Show when={open()}>
        <div class="menu" role="dialog" aria-label="Profiles">
          <ul>
            <For each={profiles()}>
              {(profile) => (
                <li class="flex items-center">
                  <Show
                    when={confirmingDelete() !== profile.name}
                    fallback={
                      <>
                        <span class="flex-1 min-w-0 truncate px-2">Delete "{profile.name}"?</span>
                        <button type="button" class="button" onClick={() => setConfirmingDelete(null)}>
                          Keep
                        </button>
                        <button
                          type="button"
                          class="button button-danger ml-1"
                          onClick={async () => {
                            await run("Could not delete the profile", () =>
                              invoke("delete_profile", { name: profile.name }),
                            );
                            setConfirmingDelete(null);
                          }}
                        >
                          Delete
                        </button>
                      </>
                    }
                  >
                    <button
                      type="button"
                      class="menu-item"
                      disabled={busy()}
                      aria-current={profile.name === props.active}
                      onClick={() =>
                        profile.name === props.active ? setOpen(false) : void handleLoad(profile.name)
                      }
                    >
                      <Icon name="check" class={profile.name === props.active ? "" : "invisible"} />
                      <span class="flex-1 truncate text-left" title={profile.name}>
                        {profile.name}
                      </span>
                      <span class="text-text-dim">{plural(profile.macro_count, "macro")}</span>
                    </button>
                    <button
                      type="button"
                      class="icon-button hover:text-danger disabled:invisible"
                      disabled={profile.name === "Default" || profile.name === props.active}
                      aria-label={`Delete profile "${profile.name}"`}
                      title="Delete profile"
                      onClick={() => setConfirmingDelete(profile.name)}
                    >
                      <Icon name="trash" />
                    </button>
                  </Show>
                </li>
              )}
            </For>
          </ul>
          <form class="flex gap-2 p-2 border-t border-border" onSubmit={handleSave}>
            <input
              id="input-profile-name"
              type="text"
              class="field"
              autocomplete="off"
              maxLength={64}
              aria-label="Save these macros as"
              placeholder="Save these macros as…"
              value={name()}
              onInput={(e) => {
                setName(e.currentTarget.value);
                setConfirmingReplace(false);
              }}
            />
            <button
              type="submit"
              class={`button ${confirmingReplace() ? "button-danger" : "button-primary"}`}
              disabled={busy() || typed() === ""}
            >
              {confirmingReplace() ? "Replace" : "Save"}
            </button>
          </form>
          <Show when={confirmingReplace()}>
            <p class="px-3 pb-3 text-danger" role="alert">
              "{existing()}" already exists. Its macros will be replaced by these.
            </p>
          </Show>
        </div>
      </Show>
    </div>
  );
};

export default ProfileMenu;
