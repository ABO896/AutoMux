import type { Component } from "solid-js";
import { Index } from "solid-js";
import type { ActionStep } from "../types";

// The strip works like a chart recorder: time runs at one fixed speed for every
// macro, so the ticks are exactly as far apart as the clicks are in time.
// Fast enough that the shortest interval (20 ms, 3 px) still shows its ticks.
const PX_PER_MS = 0.15;
const TICK = 1.5;
const LONGEST_GAP = 640;
// Fixed "random" offsets from -1 to 1: enough to look uneven, and stable.
const UNEVEN = [0.3, -0.8, 0.6, -0.2, 0.9, -0.5, 0.1, -1, 0.7, -0.4, 1, -0.6];

interface Lane {
  size: number;
  shift: number;
  // How long moving by `shift` takes.
  duration: number;
  image: string;
}

function lane(intervalMs: number, jitterPercent: number): Lane {
  // Half pixels keep tiles sharp on high-density screens.
  const gap = Math.min(LONGEST_GAP, Math.max(TICK * 2, Math.round(intervalMs * PX_PER_MS * 2) / 2));
  if (jitterPercent === 0) {
    // Whole tiles, and enough of them that a loop takes a few seconds.
    const tiles = Math.ceil(240 / gap);
    return {
      size: gap,
      shift: gap * tiles,
      duration: intervalMs * tiles,
      image: `linear-gradient(90deg, currentColor ${TICK}px, transparent 0)`,
    };
  }
  const size = gap * UNEVEN.length;
  const stops = UNEVEN.flatMap((offset, i) => {
    const at = Math.max(0, gap * (i + (offset * jitterPercent) / 200));
    return [`transparent ${at}px`, `currentColor ${at}px ${at + TICK}px`, `transparent ${at + TICK}px`];
  });
  return { size, shift: size, duration: intervalMs * UNEVEN.length, image: `linear-gradient(90deg, ${stops.join(", ")})` };
}

/** What a macro does, as a moving strip: ticks repeat, a solid bar is held. */
const Rhythm: Component<{
  steps: ActionStep[];
  jitter: number;
  running: boolean;
}> = (props) => (
  <div class="rhythm" data-running={props.running} aria-hidden="true">
    <Index each={props.steps}>
      {(step) => {
        const repeat = () => {
          const s = step();
          return "InterleavedInterval" in s
            ? lane(s.InterleavedInterval.interval_ms, props.jitter)
            : null;
        };
        const style = () => {
          const l = repeat();
          return l
            ? {
                "background-image": l.image,
                "background-size": `${l.size}px 100%`,
                "--shift": `${-l.shift}px`,
                "animation-duration": `${l.duration}ms`,
                right: `${-l.shift}px`,
              }
            : {};
        };
        return (
          <div class="rhythm-lane" data-hold={repeat() === null}>
            <div class="rhythm-marks" style={style()} />
          </div>
        );
      }}
    </Index>
  </div>
);

export default Rhythm;
