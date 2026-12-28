<div align="center">
  <img src="docs/assets/icon-256.png" width="128" height="128" alt="AutoMux icon">

  <h1>AutoMux</h1>
  <p><strong>A fast, precise auto-clicker for macOS and Windows</strong></p>

  <p>
    <a href="https://github.com/ABO896/AutoMux/releases"><img src="https://img.shields.io/github/v/release/ABO896/AutoMux?style=flat-square&color=6366f1" alt="Release"></a>
    <a href="https://github.com/ABO896/AutoMux/actions"><img src="https://img.shields.io/github/actions/workflow/status/ABO896/AutoMux/release.yml?style=flat-square" alt="Build Status"></a>
    <a href="https://spdx.org/licenses/GPL-3.0-only.html"><img src="https://img.shields.io/badge/License-GPL--3.0--only-blue?style=flat-square" alt="License: GPL-3.0-only"></a>
    <img src="https://img.shields.io/badge/macOS-12%2B-black?style=flat-square" alt="macOS 12+">
    <img src="https://img.shields.io/badge/Windows-x64-0078D4?style=flat-square" alt="Windows x64">
  </p>

  <p>Set what to click or press and how fast, give it a hotkey, and it runs in any app or only in the one you choose. For games, repetitive work, and anything else that needs a steady finger.</p>
</div>

<br/>

## ✨ Features

- **Clicks and keys** — left, right or middle click, or any key, repeated or held down. One macro can do several at once, such as holding right click while left-clicking.
- **Speed your way** — up to 50 times a second, set as clicks per second or milliseconds.
- **Options** — random timing, double-click, a fixed spot on the screen, and stopping by itself after a count or a time.
- **Live numbers** — see the real rate and count of every running macro.
- **Hotkeys** — one per macro, plus one that switches everything on and off. While AutoMux is on, they are not passed on to the app in front, and two macros cannot claim the same one.
- **Per-app macros** — a macro can wait until its app is in front, and pause when it is not.
- **Out of the way** — a small window that stays on top, or no window at all: AutoMux can run from the menu bar or notification area.
- **Profiles** — keep separate sets of macros. Changes are saved as you make them.
- **One-click updates** — signed, and installed from inside the app.
- **Emergency stop** — <kbd>⌘</kbd><kbd>⇧</kbd><kbd>Q</kbd> on macOS, <kbd>Ctrl</kbd><kbd>⇧</kbd><kbd>Q</kbd> on Windows. Lets go of every key and button and quits, whatever is in front.

## 🧠 Technical Excellence

AutoMux isn't just another autoclicker; it is a meticulously engineered desktop automation tool built to respect system resources.

### The Zero-Polling Guarantee

Traditional macro tools poll the operating system's window manager on an interval (e.g. every 50 ms) to determine the active application. This burns CPU cycles and drains battery life.

AutoMux uses **100% push-based OS events**:

- **macOS:** `NSWorkspaceDidActivateApplicationNotification` via `objc2`, with a `CGEventTap` for input observation.
- **Windows:** `SetWinEventHook` subscribed to `EVENT_SYSTEM_FOREGROUND`, with a low-level keyboard hook.

### The Two-Phase Dispatcher

The OS-level hook is decoupled from the macro executor. A single `Scheduler` task owns every timer and only ever emits an `ActionReady` signal; a single `StateActor` task owns all mutable state, validates targeting, and is the sole place input is ever injected. The main OS event loop is never blocked, so macros stay reliable under heavy system load.

## 🚀 Quick Start

### Installation

1. Head to the [Releases](https://github.com/ABO896/AutoMux/releases) page.
2. Download the installer for your OS — `.dmg` (macOS, universal: Apple Silicon + Intel) or `.exe` (Windows x64).
3. Install and run.

**macOS permissions.** AutoMux needs **Accessibility** (called **System & App Protection Override** since macOS 27.3) to click and press keys, and **Input Monitoring** for hotkeys and the emergency stop. Both are under System Settings → Privacy & Security. The app detects and reports missing permissions in-app rather than failing silently.

**Unsigned builds.** Releases are not notarized and Windows builds are not code-signed, so the first launch shows a warning. On macOS: try to open the app once, then go to System Settings → Privacy & Security and click **Open Anyway**. On Windows: **More info** → **Run anyway**.

**Updates.** AutoMux checks for a new version when it starts (you can switch this off in Settings) and installs it when you click **Update and restart**. Versions before 2.2.0 cannot do this: install 2.2.0 by hand, and on macOS allow both permissions once more.

### Building from Source

Requires [Rust](https://rustup.rs/) (stable), [Node.js](https://nodejs.org/) 24+, and the [Tauri 2 prerequisites](https://tauri.app/start/prerequisites/) for your platform.

```bash
# Clone the repository
git clone https://github.com/ABO896/AutoMux.git
cd AutoMux

# Install frontend dependencies
npm install

# Run the developer instance
npm run tauri dev

# Build the release binaries
npm run tauri build
```

Run the Rust test suite with `cd src-tauri && cargo test`, and check types with `npm run typecheck`. CI also drives the built app end to end (`src-tauri/tests/e2e.rs`).

## 🏗️ Architecture

| Layer | Responsibility | Location |
|---|---|---|
| UI | SolidJS + Tailwind; renders state, calls commands | `src/` |
| IPC | Translates Tauri commands into `Intent` messages | `src-tauri/src/ipc/` |
| StateActor | Owns `AppState`, gates and performs all input injection | `src-tauri/src/state/` |
| Scheduler | Owns every timer; emits `ActionReady`, never injects | `src-tauri/src/scheduler/` |
| Platform | `CGEvent` / `SendInput` injection and active-app observation | `src-tauri/src/platform/` |
| Persistence | JSON macro profiles | `src-tauri/src/persistence.rs` |

Built with **Tauri 2**, **Rust** (2021 edition), and **SolidJS**.

## 🤝 Contributing

Contributions are welcome — new trigger modes, frontend polish, or OS-native integration work.

1. Fork the project
2. Create your feature branch (`git checkout -b feature/AmazingFeature`)
3. Commit your changes (`git commit -m 'Add some AmazingFeature'`)
4. Push to the branch (`git push origin feature/AmazingFeature`)
5. Open a pull request

## 📄 License

Distributed under the GNU General Public License v3.0 only. See [`LICENSE`](LICENSE) for details.
