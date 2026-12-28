import { createEffect, createSignal, on, Show, type Component, type JSX } from "solid-js";

/**
 * Opens and closes its content by height, so what is below visibly makes room.
 * The content stays mounted until it has finished closing.
 */
const Reveal: Component<{ when: boolean; children: JSX.Element }> = (props) => {
  const [mounted, setMounted] = createSignal(props.when);
  let box: HTMLDivElement | undefined;
  let animation: Animation | undefined;

  function animate(open: boolean, done?: () => void) {
    // jsdom-like shells and reduced motion get the end state at once.
    if (!box || matchMedia("(prefers-reduced-motion: reduce)").matches) return done?.();
    const from = animation ? box.offsetHeight : open ? 0 : box.scrollHeight;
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

  createEffect(
    on(
      () => props.when,
      (when) => {
        if (when) {
          setMounted(true);
          animate(true);
        } else if (mounted()) {
          animate(false, () => !props.when && setMounted(false));
        }
      },
      { defer: true },
    ),
  );

  return (
    <Show when={mounted()}>
      {/* A closing form must not take clicks or focus. */}
      <div ref={box} inert={!props.when}>
        {props.children}
      </div>
    </Show>
  );
};

export default Reveal;
