---
created: 2026-09-20T13:59:40.248Z
title: Unclear whether macro engine is on or off
area: ui
severity: minor
files:
  - src/App.tsx
---

## Problem

It's not visually clear whether the macro engine (or an individual macro) is
currently active/enabled or not. User-reported; may affect both macOS and
Windows builds — not confirmed as platform-specific. Needs a clearer status
indicator so users aren't left guessing whether their macros will fire.

## Solution

TBD — add a more prominent/unambiguous on/off state indicator for the
engine toggle (`engineActive` signal) and per-macro enabled state in the UI.
