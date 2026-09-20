---
created: 2026-09-20T13:59:40.248Z
title: Windows hotkey binding limited to single letters
area: general
severity: major
files:
  - src-tauri/src/platform/windows/mod.rs
---

## Problem

On the Windows build, binding a macro to a hotkey only accepts single letter
keys. Key combinations (e.g. modifier+key chords) and non-letter keys such as
backtick (`` ` ``) or `<` cannot be bound. User-reported, not yet reproduced
or root-caused. Likely in the Windows hotkey registration/parsing path
(`bind_hotkey` IPC command and its Windows-side handling).

## Solution

TBD — investigate hotkey capture/registration on Windows (`platform/windows/mod.rs`)
to find why only single-letter keys are accepted; compare against macOS
hotkey binding path for the intended supported key set.
