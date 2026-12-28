import { Show, type Component, type JSX } from "solid-js";
import KeyCaptureField from "./KeyCaptureField";
import Segmented from "./Segmented";
import Toggle from "./Toggle";
import type { KeyCapture } from "../capture";
import { IS_MACOS, formatChord } from "../keymap";
import type { ThemePreference } from "../theme";
import { EMERGENCY_CHORD, type Settings } from "../types";
import type { Updater } from "../updater";

interface SettingsPageProps {
  settings: Settings;
  onChange: (change: Partial<Settings>) => void;
  capture: KeyCapture;
  theme: ThemePreference;
  onThemeChange: (theme: ThemePreference) => void;
  updater: Updater;
  version: string;
  // The macOS permission rows.
  permissions: JSX.Element;
}

const Row: Component<{ title: string; hint?: string; children: JSX.Element }> = (props) => (
  <div class="flex items-center gap-4">
    <div class="flex-1 min-w-0">
      <p class="font-semibold">{props.title}</p>
      <Show when={props.hint}>
        <p class="text-text-muted">{props.hint}</p>
      </Show>
    </div>
    {props.children}
  </div>
);

const SettingsPage: Component<SettingsPageProps> = (props) => {
  const updateHint = () => {
    const status = props.updater.status();
    if (status === "checking") return "Checking…";
    if (status === "latest") return "You have the latest version.";
    if (status === "failed") return "Could not check. Are you online?";
    return props.updater.available()
      ? `Version ${props.updater.available()!.version} is ready to install.`
      : `You have version ${props.version}.`;
  };

  return (
    <div class="settings">
      <section>
        <h2>Control</h2>
        <Row
          title="Hotkey to switch AutoMux on and off"
          hint="Starts or stops every macro at once, from any app."
        >
          <KeyCaptureField
            name="AutoMux hotkey"
            capture={props.capture}
            slot="engine"
            value={
              // Not `&&`: in a prop, Solid turns that into `false`, not null.
              props.settings.engine_hotkey
                ? formatChord(props.settings.engine_hotkey.key, props.settings.engine_hotkey.modifiers)
                : null
            }
            placeholder="Set a hotkey"
            requireModifier
            onCommit={(key, modifiers) => props.onChange({ engine_hotkey: { key, modifiers } })}
            onClear={() => props.onChange({ engine_hotkey: null })}
          />
        </Row>
        <Row
          title="Emergency stop"
          hint="Lets go of every key and button, and quits. It always works and cannot be changed."
        >
          <kbd>{EMERGENCY_CHORD}</kbd>
        </Row>
        <Row
          title="Keep running when the window is closed"
          hint={`AutoMux stays in the ${IS_MACOS ? "menu bar" : "notification area"}. Quit it from there.`}
        >
          <Toggle
            on={props.settings.close_to_tray}
            label="Keep running when the window is closed"
            onToggle={() => props.onChange({ close_to_tray: !props.settings.close_to_tray })}
          />
        </Row>
      </section>

      <Show
        when={IS_MACOS}
        fallback={
          <section>
            <h2>Apps that run as administrator</h2>
            <p class="text-text-muted">
              Windows only lets AutoMux click in them if AutoMux runs as administrator too.
            </p>
          </section>
        }
      >
        <section>
          <h2>macOS permissions</h2>
          {props.permissions}
        </section>
      </Show>

      <section>
        <h2>Appearance</h2>
        <Row title="Theme">
          <Segmented
            name="theme"
            label="Theme"
            value={props.theme}
            options={[
              { value: "system", label: "System" },
              { value: "light", label: "Light" },
              { value: "dark", label: "Dark" },
            ]}
            onChange={(theme) => props.onThemeChange(theme)}
          />
        </Row>
      </section>

      <section>
        <h2>Updates</h2>
        <Row title="Version" hint={updateHint()}>
          <Show
            when={props.updater.available()}
            fallback={
              <button
                type="button"
                class="button"
                disabled={props.updater.status() === "checking"}
                onClick={() => void props.updater.check()}
              >
                Check now
              </button>
            }
          >
            <button
              type="button"
              class="button button-primary"
              disabled={props.updater.progress() !== null}
              onClick={() => void props.updater.install()}
            >
              Update and restart
            </button>
          </Show>
        </Row>
        <Row
          title="Look for updates by itself"
          hint="Asks GitHub when AutoMux starts. It goes online for nothing else."
        >
          <Toggle
            on={props.settings.check_for_updates}
            label="Look for updates by itself"
            onToggle={() => props.onChange({ check_for_updates: !props.settings.check_for_updates })}
          />
        </Row>
      </section>
    </div>
  );
};

export default SettingsPage;
