---
created: 2026-09-20T13:59:40.248Z
title: Accessibility permission prompt shows on Windows
area: general
severity: minor
files:
  - src/App.tsx
  - src-tauri/src/ipc/mod.rs
---

## Problem

The macOS-only Accessibility permission UI/prompt (normally gated by
`AXIsProcessTrusted` / `check_accessibility` / `request_accessibility`)
incorrectly appears on the Windows build, even though Windows has no
equivalent permission requirement. User-reported, not yet reproduced or
root-caused. Likely the frontend isn't branching on platform before showing
the permission gate, or the Windows-side `check_accessibility`/
`request_accessibility` commands return a value that triggers the same UI
path as macOS.

## Solution

TBD — verify platform detection in the frontend permission-gate logic, and
check what the Windows implementations of `check_accessibility` /
`request_accessibility` return; the prompt should be suppressed entirely
on Windows.
