import { createEffect, createSignal, on, Show, type Component, type JSX } from "solid-js";

/**
 * Opens and closes its content by height, so what is below visibly makes room.
 * The content stays mounted until it has finished closing.
 */
const Reveal: Component<{ when: boolean; children: JSX.Element }> = (props) => {
  // Which opening is on show; 0 for none. Each one builds its content afresh, also
  // when it interrupts the closing of the last, so a form never keeps old values.
  let opened = props.when ? 1 : 0;
  const [mounted, setMounted] = createSignal(opened);
  let box: HTMLDivElement | undefined;
  let animation: Animation | undefined;

  function animate(open: boolean, done?: () => void) {
    // jsdom-like shells and reduced motion get the end state at once.
    if (!box || matchMedia("(prefers-reduced-motion: reduce)").matches) return done?.();
    const from = open ? 0 : box.offsetHeight;
    animation?.cancel();
    const to = open ? box.scrollHeight : 0;
    box.style.overflow = "clip";
    const current = (animation = box.animate(
      [
        { height: `${from}px`, opacity: open ? 0 : 1 },
        { height: `${to}px`, opacity: open ? 1 : 0 },
      ],
      { duration: open ? 220 : 160, easing: "cubic-bezier(0.2, 0.8, 0.2, 1)" },
    ));
    current.onfinish = () => {
      animation = undefined;
      if (box) box.style.overflow = "";
      done?.();
    };
  }

  /** Scroll as far as needed to see it, or to its top if it does not fit. */
  function showAll() {
    const still = matchMedia("(prefers-reduced-motion: reduce)").matches;
    box?.scrollIntoView({ block: "nearest", behavior: still ? "auto" : "smooth" });
  }

  createEffect(
    on(
      () => props.when,
      (when) => {
        if (when) {
          setMounted(++opened);
          // The new content is in the page only after this effect.
          queueMicrotask(() => animate(true, showAll));
        } else if (mounted()) {
          animate(false, () => !props.when && setMounted(0));
        }
      },
      { defer: true },
    ),
  );

  return (
    <Show when={mounted()} keyed>
      {/* A closing form must not take clicks or focus. */}
      <div ref={box} inert={!props.when}>
        {props.children}
      </div>
    </Show>
  );
};

export default Reveal;
