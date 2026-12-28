import { createEffect, createSignal, For, on, onCleanup, onMount, Show } from "solid-js";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getVersion } from "@tauri-apps/api/app";
import { createKeyCapture } from "./capture";
import { IS_MACOS, formatChord } from "./keymap";
import { applyTheme, getStoredPreference, type ThemePreference } from "./theme";
import { createUpdater } from "./updater";
import {
  appLabel,
  EMERGENCY_CHORD,
  formatInput,
  formatNames,
  formatRate,
  NO_OPTIONS,
  plural,
  runningState,
  type AccessibilityDetails,
  type ActionStep,
  type AppState,
  type MacroConfig,
  type RunningApp,
  type RunStats,
  type Settings,
} from "./types";
import Banner from "./components/Banner";
import Icon from "./components/Icon";
import MacroForm, { type MacroFormValues } from "./components/MacroForm";
import MacroRow from "./components/MacroRow";
import PermissionRow from "./components/PermissionRow";
import ProfileMenu from "./components/ProfileMenu";
import Reveal from "./components/Reveal";
import Rhythm from "./components/Rhythm";
import SettingsPage from "./components/SettingsPage";
import Toggle from "./components/Toggle";
import "@fontsource-variable/archivo/wdth.css";
import "./App.css";

// The backend replaces it with a real one.
const NIL_ID = "00000000-0000-0000-0000-000000000000";

const GRANT_STEPS =
  "Switch on AutoMux in System Settings. If it is already on, quit and reopen AutoMux.";

type FormStart = Pick<MacroConfig, "sequence"> & Partial<MacroConfig>;

const repeat = (button: "Left" | "Right", ms: number): ActionStep => ({
  InterleavedInterval: { input: { MouseButton: button }, interval_ms: ms },
});
const BLANK: FormStart = { sequence: { steps: [repeat("Left", 100)] } };
const PRESETS: Array<{ title: string; hint: string; start: FormStart }> = [
  { title: "Click fast", hint: "Left click, 10 times a second", start: BLANK },
  {
    title: "Hold a button",
    hint: "Keep right click pressed",
    start: { sequence: { steps: [{ SustainedHold: { input: { MouseButton: "Right" } } }] } },
  },
  {
    title: "Hold and click",
    hint: "Hold right, left click every 0.65 s",
    start: {
      sequence: {
        steps: [{ SustainedHold: { input: { MouseButton: "Right" } } }, repeat("Left", 650)],
      },
    },
  },
];

/** One macOS permission: whether it is granted, and asking for it. */
function createPermission(
  checkCommand: string,
  requestCommand: string,
  onError: (title: string, message: string) => void,
) {
  const [granted, setGranted] = createSignal<boolean | null>(null);
  const [pending, setPending] = createSignal(false);
  const [requested, setRequested] = createSignal(false);
  let timer: ReturnType<typeof setTimeout> | undefined;

  function apply(ok: boolean) {
    setGranted(ok);
    if (!ok) return;
    setPending(false);
    clearTimeout(timer);
  }
  async function check() {
    try {
      apply(await invoke<boolean>(checkCommand));
    } catch (e) {
      console.error(`${checkCommand} failed:`, e);
    }
  }
  async function request() {
    setPending(true);
    setRequested(true);
    clearTimeout(timer);
    // The poll ends the wait as soon as access is granted.
    timer = setTimeout(() => setPending(false), 30_000);
    try {
      apply(await invoke<boolean>(requestCommand));
    } catch (e) {
      setPending(false);
      onError("Could not ask for access", String(e));
    }
  }
  onCleanup(() => clearTimeout(timer));
  return { granted, pending, requested, check, request };
}

function App() {
  const [state, setState] = createSignal<AppState | null>(null);
  const [loadFailed, setLoadFailed] = createSignal(false);
  const [stats, setStats] = createSignal<Record<string, RunStats>>({});
  const [apps, setApps] = createSignal<RunningApp[]>([]);
  const [appsLoading, setAppsLoading] = createSignal(false);
  const [appsError, setAppsError] = createSignal(false);
  const [appVersion, setAppVersion] = createSignal("…");
  const [theme, setTheme] = createSignal<ThemePreference>(getStoredPreference());
  const [permissionsReset, setPermissionsReset] = createSignal(false);
  const [accessDetails, setAccessDetails] = createSignal<AccessibilityDetails>({
    override_page: false,
    some_apps: false,
  });

  // ── View ──
  const [showSettings, setShowSettings] = createSignal(false);
  const [mini, setMini] = createSignal(false);
  // What the "new macro" form starts from; null while it is closed.
  const [newMacro, setNewMacro] = createSignal<FormStart | null>(null);
  // Only one row is ever being edited or deleted.
  const [editingId, setEditingId] = createSignal<string | null>(null);
  const [deletingId, setDeletingId] = createSignal<string | null>(null);

  // ── Notices ──
  const [actionError, setActionError] = createSignal<{ title: string; message: string } | null>(null);
  // The conflicts or update that were dismissed; different ones show again.
  const [dismissedConflicts, setDismissedConflicts] = createSignal("");
  const [dismissedUpdate, setDismissedUpdate] = createSignal("");
  const [recoveryDismissed, setRecoveryDismissed] = createSignal(false);
  let errorTimer: ReturnType<typeof setTimeout> | undefined;

  function showError(title: string, message: string) {
    clearTimeout(errorTimer);
    setActionError({ title, message });
    errorTimer = setTimeout(() => setActionError(null), 8000);
  }

  /** The backend names keys by keycode; show the chord the user pressed. */
  function showHotkeyError(title: string, e: unknown, key: number | null, modifiers: number) {
    showError(title, String(e).replace(/^Key \(keycode \d+\)/, formatChord(key, modifiers)));
  }

  const capture = createKeyCapture();
  const updater = createUpdater(showError);
  const accessibility = createPermission("check_accessibility", "request_accessibility", showError);
  const inputMonitoring = createPermission(
    "check_input_monitoring",
    "request_input_monitoring",
    showError,
  );

  // ── Derived ───────────────────────────────────────────────────

  const engineActive = () => state()?.engine_active ?? false;
  const settings = (): Settings =>
    state()?.settings ?? { engine_hotkey: null, close_to_tray: false, check_for_updates: false };
  const engineHotkey = () => {
    const hotkey = settings().engine_hotkey;
    return hotkey && formatChord(hotkey.key, hotkey.modifiers);
  };
  const macros = () => state()?.macros ?? {};
  // Ids, not objects: every update brings new objects, and a row that is rebuilt
  // loses its focus and its animations. By name, because the map has no order.
  const macroIds = () =>
    Object.values(macros())
      .sort(
        (a, b) =>
          a.name.localeCompare(b.name, undefined, { numeric: true }) || a.id.localeCompare(b.id),
      )
      .map((m) => m.id);
  const flagged = () => Object.values(macros()).filter((m) => m.legacy_trigger_key !== null);
  const conflicts = () => state()?.conflicts ?? [];
  const conflictsKey = () => JSON.stringify(conflicts());
  const permissionMissing = () =>
    accessibility.granted() === false || inputMonitoring.granted() === false;
  const hotkeyTaken = (macro: MacroConfig) =>
    macro.trigger_key !== null &&
    settings().engine_hotkey?.key === macro.trigger_key &&
    settings().engine_hotkey?.modifiers === macro.trigger_modifiers;

  // ── Startup and subscriptions ─────────────────────────────────

  onMount(() => {
    let disposed = false;
    const unlisten = [
      listen<AppState>("state-changed", (event) => setState(event.payload)),
      listen<RunStats[]>("macro-stats", (event) =>
        setStats((all) => ({ ...all, ...Object.fromEntries(event.payload.map((s) => [s.id, s])) })),
      ),
    ];
    // An event that already arrived is newer than this snapshot.
    invoke<AppState>("get_state").then(
      (s) => {
        if (disposed) return;
        setState((prev) => prev ?? s);
        if (s.settings.check_for_updates) void updater.check();
      },
      (e) => {
        console.error("get_state failed:", e);
        setLoadFailed(true);
      },
    );
    invoke<boolean>("get_tcc_identity_status").then(setPermissionsReset, () => {});
    getVersion().then(setAppVersion, () => {});
    void refreshApps();
    capture.reset();

    // Windows has no such permissions, so there is nothing to poll there.
    const checkPermissions = () => {
      void accessibility.check();
      invoke<AccessibilityDetails>("get_accessibility_details").then(setAccessDetails, () => {});
      void inputMonitoring.check();
    };
    if (IS_MACOS) checkPermissions();
    const poll = IS_MACOS ? setInterval(checkPermissions, 3000) : undefined;

    // Coming back to the window usually means an app was just started or quit.
    const onFocus = () => {
      if (newMacro() !== null || editingId() !== null) void refreshApps();
    };
    const onKeyDown = (e: KeyboardEvent) => {
      if (mini() || state() === null) return;
      if (e.key === "Escape" && showSettings() && !e.defaultPrevented) setShowSettings(false);
      if (!(IS_MACOS ? e.metaKey : e.ctrlKey) || e.shiftKey || e.altKey) return;
      if (e.code === "KeyN") {
        e.preventDefault();
        openNewMacro(BLANK);
      } else if (e.code === "Comma") {
        e.preventDefault();
        setShowSettings((shown) => !shown);
      }
    };
    window.addEventListener("focus", onFocus);
    window.addEventListener("keydown", onKeyDown);

    const scheme = window.matchMedia("(prefers-color-scheme: dark)");
    const onScheme = () => {
      if (theme() === "system") applyTheme("system");
    };
    scheme.addEventListener("change", onScheme);

    onCleanup(() => {
      disposed = true;
      unlisten.forEach((u) => void u.then((stop) => stop()));
      clearInterval(poll);
      window.removeEventListener("focus", onFocus);
      window.removeEventListener("keydown", onKeyDown);
      scheme.removeEventListener("change", onScheme);
      capture.stop();
      clearTimeout(errorTimer);
    });
  });

  // Recording swallows every key press, so it must not outlive its field. Forms
  // stop their own when they close; the rest live on one of the two views.
  createEffect(on([showSettings, mini], () => capture.stop(), { defer: true }));

  // A macro switched on again counts from zero.
  createEffect(
    on(
      () => Object.values(macros()).filter((m) => m.enabled).map((m) => m.id).join(),
      (enabled, before = "") => {
        const started = enabled.split(",").filter((id) => !before.includes(id));
        setStats((all) =>
          Object.fromEntries(Object.entries(all).filter(([id]) => !started.includes(id))),
        );
      },
    ),
  );

  // ── Actions ───────────────────────────────────────────────────

  async function handleToggleEngine() {
    try {
      await invoke("toggle_engine");
    } catch (e) {
      showError("Could not switch AutoMux", String(e));
    }
  }

  // Settings are saved as a whole, so changes go one after the other, each on top
  // of the last.
  let settingsSaved = Promise.resolve();
  function handleSettingsChange(change: Partial<Settings>) {
    settingsSaved = settingsSaved.then(async () => {
      const next = { ...settings(), ...change };
      try {
        await invoke("update_settings", { settings: next });
        setState((s) => s && { ...s, settings: next });
      } catch (e) {
        const { key = null, modifiers = 0 } = change.engine_hotkey ?? {};
        showHotkeyError("Could not change the setting", e, key, modifiers);
      }
    });
  }

  function handleThemeChange(next: ThemePreference) {
    applyTheme(next);
    setTheme(next);
  }

  async function handleMini(on: boolean) {
    try {
      await invoke("set_mini_mode", { on, height: 66 + 38 * Math.max(1, macroIds().length) });
      setMini(on);
    } catch (e) {
      showError("Could not resize the window", String(e));
    }
  }

  function openNewMacro(start: FormStart) {
    if (newMacro() !== null) return;
    setActionError(null);
    setShowSettings(false);
    setEditingId(null);
    setNewMacro(start);
    void refreshApps();
  }

  function handleEdit(id: string) {
    setActionError(null);
    setNewMacro(null);
    setDeletingId(null);
    setEditingId((current) => (current === id ? null : id));
    void refreshApps();
  }

  /** On rejection the form stays open with everything the user typed. */
  async function handleCreate(values: MacroFormValues) {
    const config: MacroConfig = {
      id: NIL_ID,
      name: values.name,
      interval_ms: values.intervalMs,
      enabled: false,
      target_app: values.targetApp,
      sequence: values.sequence,
      trigger_key: values.triggerKey,
      trigger_modifiers: values.triggerModifiers,
      trigger_mode: values.triggerMode,
      legacy_trigger_key: null,
      options: values.options,
    };
    try {
      await invoke<string>("add_macro", { config });
      setNewMacro(null);
    } catch (e) {
      showHotkeyError("Could not add the macro", e, values.triggerKey, values.triggerModifiers);
    }
  }

  async function handleSave(id: string, values: MacroFormValues) {
    try {
      await invoke("update_macro", {
        id,
        name: values.name,
        sequence: values.sequence,
        trigger_mode: values.triggerMode,
        target_app: values.targetApp,
        trigger_key: values.triggerKey,
        trigger_modifiers: values.triggerModifiers,
        options: values.options,
      });
      setEditingId(null);
    } catch (e) {
      showHotkeyError("Could not save the macro", e, values.triggerKey, values.triggerModifiers);
    }
  }

  async function handleToggleMacro(macro: MacroConfig) {
    try {
      await invoke("set_macro_enabled", { id: macro.id, enabled: !macro.enabled });
    } catch (e) {
      showError("Could not switch the macro", String(e));
    }
  }

  /** Replaces a hotkey that is no longer allowed. The macro stays off. */
  async function handleRebind(id: string, key: number, modifiers: number) {
    try {
      await invoke("set_macro_trigger_key", { id, trigger_key: key, modifiers });
    } catch (e) {
      showHotkeyError("Could not set the hotkey", e, key, modifiers);
    }
  }

  async function handleDelete(id: string) {
    const row = document.querySelector<HTMLElement>(`[data-id="${id}"]`);
    try {
      await invoke("remove_macro", { id });
      setDeletingId(null);
    } catch (e) {
      // The question stays open, so it can be tried again.
      showError("Could not delete the macro", String(e));
      row?.getAnimations().forEach((animation) => animation.cancel());
    }
  }

  // Runs when a form opens, when the window regains focus with a form open, and
  // on demand; never on the select's own focus, because changing the options
  // while the native popup is open makes clicks land on the wrong app. Unchanged
  // entries keep their identity, so <For> leaves their <option> alone.
  async function refreshApps() {
    if (appsLoading()) return;
    setAppsLoading(true);
    try {
      const result = await invoke<RunningApp[]>("list_running_apps");
      const previous = new Map(apps().map((app) => [app.identifier, app]));
      setApps(
        result.map((app) => {
          const existing = previous.get(app.identifier);
          return existing?.display_name === app.display_name ? existing : app;
        }),
      );
      setAppsError(false);
    } catch (e) {
      console.error("list_running_apps failed:", e);
      setAppsError(true);
    } finally {
      setAppsLoading(false);
    }
  }

  // ── Render ────────────────────────────────────────────────────

  const accessHint = () => {
    const { override_page, some_apps } = accessDetails();
    if (accessibility.granted() !== false) return "Lets AutoMux click and press keys.";
    if (some_apps)
      return "AutoMux may only control some apps, so macros can fail in the others. In System Settings, open AutoMux and turn on Control Your Entire Mac and All Apps.";
    if (accessibility.requested())
      return override_page
        ? "In System Settings, press +, pick AutoMux and choose Override System Protections. If AutoMux is already listed, open it and turn on Control Your Entire Mac and All Apps."
        : GRANT_STEPS;
    if (permissionsReset()) return "AutoMux was updated, so macOS needs you to allow it again.";
    return override_page
      ? "AutoMux cannot click or press keys without it. macOS words this strongly because it covers every app."
      : "AutoMux cannot click or press keys without it.";
  };

  const Permissions = () => (
    <div class="flex flex-col gap-4">
      <PermissionRow
        title={
          accessDetails().override_page ? "System & App Protection Override" : "Accessibility"
        }
        granted={accessibility.granted()}
        pending={accessibility.pending()}
        hint={accessHint()}
        buttonId="btn-request-access"
        onRequest={() => void accessibility.request()}
      />
      <PermissionRow
        title="Input Monitoring"
        granted={inputMonitoring.granted()}
        pending={inputMonitoring.pending()}
        hint={
          inputMonitoring.granted() !== false
            ? "Lets hotkeys and the emergency stop work in other apps."
            : inputMonitoring.requested()
              ? GRANT_STEPS
              : "Hotkeys and the emergency stop do not work without it."
        }
        buttonId="btn-request-input-monitoring"
        onRequest={() => void inputMonitoring.request()}
      />
    </div>
  );

  const Form = (props: {
    idPrefix: "new" | "edit";
    initial: FormStart;
    submitLabel: string;
    onSubmit: (values: MacroFormValues) => Promise<void>;
    onCancel: () => void;
  }) => (
    <MacroForm
      {...props}
      capture={capture}
      apps={apps()}
      appsLoading={appsLoading()}
      appsError={appsError()}
      onRefreshApps={() => void refreshApps()}
    />
  );

  const Problems = () => (
    <>
      <Show when={loadFailed() && state() === null}>
        <Banner tone="danger" title="AutoMux could not start properly">
          Your macros could not be loaded. Quit and reopen the app.
        </Banner>
      </Show>
      <Show when={state()?.profile_error}>
        {(message) => (
          <Banner id="profile-error-banner" tone="danger" title="Changes are not being saved">
            {message()} The file has been left untouched. To continue, load another profile or save
            these macros under a new name.
          </Banner>
        )}
      </Show>
      <Show when={state()?.save_error}>
        {(message) => (
          <Banner id="auto-save-error-banner" tone="danger" title="Changes are not being saved">
            {message()} Check free disk space and file permissions.
          </Banner>
        )}
      </Show>
      <Show when={updater.available()}>
        {(update) => (
          <Show when={dismissedUpdate() !== update().version || updater.progress() !== null}>
            <Banner
              id="update-banner"
              tone="info"
              title={
                updater.progress() === null
                  ? `Version ${update().version} is ready`
                  : `Downloading version ${update().version}`
              }
              onDismiss={
                updater.progress() === null
                  ? () => setDismissedUpdate(update().version)
                  : undefined
              }
              actions={
                <Show when={updater.progress() === null}>
                  <button
                    type="button"
                    class="button button-primary"
                    onClick={() => void updater.install()}
                  >
                    Update and restart
                  </button>
                </Show>
              }
            >
              <Show
                when={updater.progress() !== null}
                fallback="Your macros and settings stay as they are."
              >
                <progress class="progress" aria-label="Downloading" value={updater.progress()!} />
              </Show>
            </Banner>
          </Show>
        )}
      </Show>
    </>
  );

  const Macros = () => (
    <main class="flex flex-col gap-5">
      <section class="master" data-on={engineActive()} aria-label="AutoMux">
        <Toggle
          id="toggle-engine"
          size="large"
          on={engineActive()}
          label="AutoMux"
          onToggle={() => void handleToggleEngine()}
        />
        <div class="min-w-0">
          <h1>{engineActive() ? "AutoMux is on" : "AutoMux is off"}</h1>
          <p class="text-text-muted">
            {engineActive() ? "Macros you switch on run in the app in front." : "Nothing runs until you switch it on."}{" "}
            <Show
              when={engineHotkey()}
              fallback={
                <button type="button" class="link" onClick={() => setShowSettings(true)}>
                  Set a hotkey for this switch
                </button>
              }
            >
              <kbd>{engineHotkey()}</kbd> switches it from anywhere.
            </Show>
          </p>
        </div>
      </section>

      <Show when={permissionMissing()}>
        <section class="macro p-4" data-state="blocked" aria-label="Permissions">
          <Permissions />
        </section>
      </Show>
      <Show when={state()?.recovered_from_emergency && !recoveryDismissed()}>
        <Banner
          id="emergency-recovery-banner"
          tone="warning"
          title="All macros were switched off"
          onDismiss={() => setRecoveryDismissed(true)}
        >
          The last session ended with an emergency stop. Switch on the ones you want to use again.
        </Banner>
      </Show>
      <Show when={flagged().length > 0}>
        <Banner
          id="migration-notice"
          tone="warning"
          title={`${plural(flagged().length, "macro")} ${flagged().length === 1 ? "needs" : "need"} a new hotkey`}
        >
          {formatNames(flagged().map((m) => m.name))} used a key without Ctrl,{" "}
          {IS_MACOS ? "Option, Shift or Cmd" : "Alt, Shift or Win"}, which would go off while typing.
        </Banner>
      </Show>
      <Show when={conflicts().length > 0 && dismissedConflicts() !== conflictsKey()}>
        <Banner
          id="conflict-warning"
          tone="warning"
          title="Some macros share a button"
          onDismiss={() => setDismissedConflicts(conflictsKey())}
        >
          <For each={conflicts()}>
            {(conflict) => (
              <p>
                {formatNames(
                  conflict.macros
                    .map((id) => macros()[id]?.name ?? "?")
                    .sort((a, b) => a.localeCompare(b, undefined, { numeric: true })),
                )}{" "}
                {conflict.macros.length === 2 ? "both" : "all"} use {formatInput(conflict.input)} and get in each other's way.
              </p>
            )}
          </For>
        </Banner>
      </Show>

      <section class="flex flex-col gap-2">
        <Show when={macroIds().length > 0}>
          <div class="flex items-center justify-between">
            <h2>Macros</h2>
            <button
              id="btn-open-new-macro"
              type="button"
              class="button button-primary"
              title={`New macro (${IS_MACOS ? "⌘N" : "Ctrl + N"})`}
              disabled={newMacro() !== null}
              onClick={() => openNewMacro(BLANK)}
            >
              <Icon name="plus" /> New macro
            </button>
          </div>
        </Show>
        <Reveal when={newMacro() !== null}>
          <div class="macro p-4" data-state="new">
            <Form
              idPrefix="new"
              initial={newMacro() ?? BLANK}
              submitLabel="Add macro"
              onSubmit={handleCreate}
              onCancel={() => setNewMacro(null)}
            />
          </div>
        </Reveal>
        <Show when={state() !== null && macroIds().length === 0 && newMacro() === null}>
          <h2>What should it do?</h2>
          <div class="grid grid-cols-3 gap-2">
            <For each={PRESETS}>
              {(preset) => (
                <button type="button" class="preset" onClick={() => openNewMacro(preset.start)}>
                  <span class="macro-name">{preset.title}</span>
                  <span class="text-text-muted">{preset.hint}</span>
                  <Rhythm steps={preset.start.sequence.steps} jitter={0} running />
                </button>
              )}
            </For>
          </div>
          <p class="text-text-muted">
            Pick one to start with. You can change everything about it, or press a key instead.
          </p>
        </Show>
        <For each={macroIds()}>
          {(id) => {
            // Still read once while a deleted row is being removed.
            const last = macros()[id];
            const macro = () => macros()[id] ?? last;
            return (
              <MacroRow
                macro={macro()}
                state={state() ? runningState(macro(), state()!) : "off"}
                target={macro().target_app ? appLabel(macro().target_app!, apps()) : null}
                stats={stats()[id]}
                hotkeyTaken={hotkeyTaken(macro())}
                capture={capture}
                onToggle={() => void handleToggleMacro(macro())}
                onRebind={(key, modifiers) => void handleRebind(id, key, modifiers)}
                editing={editingId() === id}
                onEdit={() => handleEdit(id)}
                confirmingDelete={deletingId() === id}
                onDelete={() => {
                  setEditingId(null);
                  setDeletingId(id);
                }}
                onDeleteConfirm={() => void handleDelete(id)}
                onDeleteCancel={() => setDeletingId(null)}
              >
                <Form
                  idPrefix="edit"
                  initial={{ ...macro(), options: { ...NO_OPTIONS, ...macro().options } }}
                  submitLabel="Save changes"
                  onSubmit={(values) => handleSave(id, values)}
                  onCancel={() => setEditingId(null)}
                />
              </MacroRow>
            );
          }}
        </For>
      </section>
      <p class="text-text-dim">
        <kbd>{EMERGENCY_CHORD}</kbd> stops everything and quits, whatever is in front.
      </p>
    </main>
  );

  const Mini = () => (
    <div class="mini">
      <header class="flex items-center gap-2" data-tauri-drag-region>
        <Toggle
          on={engineActive()}
          label="AutoMux"
          onToggle={() => void handleToggleEngine()}
        />
        <span class="flex-1 font-semibold" data-tauri-drag-region>
          {engineActive() ? "On" : "Off"}
        </span>
        <button
          type="button"
          class="icon-button"
          aria-label="Full window"
          title="Full window"
          onClick={() => void handleMini(false)}
        >
          <Icon name="grow" />
        </button>
      </header>
      <For each={macroIds()} fallback={<p class="text-text-muted">No macros yet.</p>}>
        {(id) => {
          const last = macros()[id];
          const macro = () => macros()[id] ?? last;
          const running = () => state() !== null && runningState(macro(), state()!) === "running";
          return (
            <div class="flex items-center gap-2 h-9.5">
              <Toggle
                on={macro().enabled}
                label={`Run "${macro().name}"`}
                disabledReason={macro().legacy_trigger_key !== null ? "Set a new hotkey first" : null}
                onToggle={() => void handleToggleMacro(macro())}
              />
              <span class="flex-1 truncate" title={macro().name}>
                {macro().name}
              </span>
              <Show
                when={running() && stats()[id]?.per_second}
                fallback={
                  <Show when={macro().trigger_key !== null}>
                    <kbd>{formatChord(macro().trigger_key, macro().trigger_modifiers)}</kbd>
                  </Show>
                }
              >
                {(rate) => <span class="text-live tabular-nums">{formatRate(rate())}/s</span>}
              </Show>
            </div>
          );
        }}
      </For>
    </div>
  );

  return (
    <>
      <Show when={!mini()} fallback={<Mini />}>
        <div class="flex flex-col h-screen">
          <header class="topbar">
            <Show
              when={showSettings()}
              fallback={
                <ProfileMenu
                  active={state()?.active_profile ?? "Default"}
                  onError={showError}
                  onSwitched={() => {
                    setEditingId(null);
                    setDeletingId(null);
                  }}
                />
              }
            >
              <button type="button" class="profile-button" onClick={() => setShowSettings(false)}>
                <Icon name="back" /> Macros
              </button>
            </Show>
            <span class="flex-1" />
            <button
              id="btn-mini"
              type="button"
              class="icon-button"
              aria-label="Small window that stays on top"
              title="Small window that stays on top"
              onClick={() => void handleMini(true)}
            >
              <Icon name="shrink" />
            </button>
            <button
              id="btn-settings"
              type="button"
              class="icon-button"
              aria-pressed={showSettings()}
              aria-label="Settings"
              title={`Settings (${IS_MACOS ? "⌘," : "Ctrl + ,"})`}
              onClick={() => setShowSettings((shown) => !shown)}
            >
              <Icon name="settings" />
            </button>
          </header>
          <div class="flex-1 overflow-y-auto">
            <div class="page">
              <Problems />
              {/* Hidden, not removed: an open form keeps what was typed. */}
              <div class="view" hidden={showSettings()}>
                <Macros />
              </div>
              <Show when={showSettings()}>
                <div class="view view-settings">
                  <SettingsPage
                    settings={settings()}
                    onChange={handleSettingsChange}
                    capture={capture}
                    theme={theme()}
                    onThemeChange={handleThemeChange}
                    updater={updater}
                    version={appVersion()}
                    permissions={<Permissions />}
                  />
                </div>
              </Show>
            </div>
          </div>
        </div>
      </Show>
      <Show when={actionError()}>
        {(error) => (
          <div class="toast">
            <Banner
              id="action-error-toast"
              tone="danger"
              title={error().title}
              onDismiss={() => setActionError(null)}
            >
              {error().message}
            </Banner>
          </div>
        )}
      </Show>
    </>
  );
}

export default App;
