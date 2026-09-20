# Phase 11: Precision Trigger Binding & Safe Migration - Discussion Log

> **Audit trail only.** Do not use as input to planning, research, or execution agents.
> Decisions are captured in CONTEXT.md — this log preserves the alternatives considered.

**Date:** 2026-09-20
**Phase:** 11-Precision Trigger Binding & Safe Migration
**Areas discussed:** Bare-key migration UX, Capture flow & rejection feedback, Suppression policy, Exact-match semantics & conflicts

---

## Todo folding

Matched: Windows hotkey binding limited to single letters (0.6), Unclear whether macro engine is on or off (0.9), Accessibility prompt on Windows (0.6).
**User's choice:** Fold all three.
**Notes:** Two of the three sit outside the Phase 11 ROADMAP scope; CONTEXT.md flags them as separable tasks.

---

## Bare-key migration UX

| Option | Description | Selected |
|--------|-------------|----------|
| Inline badge on card | Dimmed card with "Needs new trigger" badge and inline capture | ✓ |
| Top-of-list banner + badge | Adds a banner counting macros needing rebinding | |
| You decide | Claude picks | |

**User's choice:** Inline badge on the card.

| Option | Description | Selected |
|--------|-------------|----------|
| One-time dismissible notice | Notice on first load, remembered in localStorage | ✓ |
| No notice, badges only | Quiet | |
| Persistent until all rebound | Banner until done | |

**User's choice:** One-time dismissible notice.

| Option | Description | Selected |
|--------|-------------|----------|
| Stay disabled until user enables | Rebind clears flag only | ✓ |
| Auto re-enable on rebind | Restores prior enabled state | |

**User's choice:** Stay disabled until user enables.

| Option | Description | Selected |
|--------|-------------|----------|
| Show old key as hint | Retain legacy keycode for the badge | ✓ |
| Don't retain it | Simpler schema | |

**User's choice:** Show old key as hint.

---

## Capture flow & rejection feedback

| Option | Description | Selected |
|--------|-------------|----------|
| Live-echo held modifiers | Widget shows modifiers as pressed | ✓ |
| Static prompt | No live feedback | |

**User's choice:** Live-echo held modifiers.

| Option | Description | Selected |
|--------|-------------|----------|
| Inline message, capture stays open | Immediate retry | ✓ |
| Inline message, capture closes | Re-arm needed | |
| Toast notification | Transient | |

**User's choice:** Inline message, capture stays open.

| Option | Description | Selected |
|--------|-------------|----------|
| Any modifier incl. Shift-only | Matches Shift+9 example | ✓ |
| Require Ctrl/Alt/Cmd | Shift alone insufficient | |

**User's choice:** Any modifier including Shift-only.

| Option | Description | Selected |
|--------|-------------|----------|
| Escape cancels, unbindable alone | Current behavior | ✓ |
| Escape always cancels, never bindable | Simplest | |

**User's choice:** Escape cancels, unbindable alone.

---

## Suppression policy

| Option | Description | Selected |
|--------|-------------|----------|
| Only when the macro actually fires | Engine on, enabled, scoping passes | ✓ |
| Whenever the combo matches | Even if disabled | |

**User's choice:** Only when the macro actually fires.

| Option | Description | Selected |
|--------|-------------|----------|
| Swallow paired key-up | Avoid orphan key-up | ✓ |
| Key-down only | Simpler | |

**User's choice:** Swallow paired key-up.

| Option | Description | Selected |
|--------|-------------|----------|
| Swallow repeats, fire once | First key-down toggles | ✓ |
| Swallow repeats, fire each | Rapid toggling | |
| Let repeats pass through | Inconsistent | |

**User's choice:** Swallow repeats, fire once.

| Option | Description | Selected |
|--------|-------------|----------|
| Reject at bind time | Reserved e-stop combo refused | ✓ |
| Allow, e-stop wins at runtime | Dead binding | |

**User's choice:** Reject at bind time.

---

## Exact-match semantics & conflicts

| Option | Description | Selected |
|--------|-------------|----------|
| Exact over Ctrl/Alt/Shift/Cmd(Win) | Mask to four bits, require equality | ✓ |
| Exact over all reported flags | Lock keys would break matching | |

**User's choice:** Exact over the four modifier bits.

| Option | Description | Selected |
|--------|-------------|----------|
| Treat left/right as the same | Platform ceiling | ✓ |
| Distinguish left/right | Out of scope | |

**User's choice:** Treat left and right as the same.

| Option | Description | Selected |
|--------|-------------|----------|
| Same keycode + identical normalized mask | Shares runtime matcher | ✓ |
| Any overlapping modifiers | Conservative | |

**User's choice:** Same keycode and identical normalized mask.

| Option | Description | Selected |
|--------|-------------|----------|
| Reject with naming message, no override | Guarantees no double-fire | ✓ |
| Offer to reassign | Steal from other macro | |

**User's choice:** Reject with a message naming the existing macro; no override.

---

## Claude's Discretion

- Wording of badge, notice, and rejection messages.
- Location of the shared normalizer/matcher.

## Deferred Ideas

- Left/right modifier distinction (BIND-F3), Fn bindings (BIND-F1), live label re-resolution (BIND-F2), reassign-on-conflict flow.
