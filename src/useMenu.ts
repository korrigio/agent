import { type CSSProperties, useCallback, useEffect, useRef, useState } from "react";

/** Between the button and the menu, and between the menu and the edge of the window. */
const GAP = 6;

/**
 * What every menu does that a button opens: it finds its place in the window and closes as soon as the teacher does something
 * else. `box` belongs to the element around both, `button` to the button. `edge` is the one at which both end.
 */
export function useMenu(edge: "left" | "right" = "left") {
  /** Where the menu stands in the window while it is open. */
  const [place, setPlace] = useState<CSSProperties>();
  const isOpen = place !== undefined;
  const box = useRef<HTMLDivElement>(null);
  const button = useRef<HTMLButtonElement>(null);
  const close = useCallback(() => setPlace(undefined), []);

  // It is placed in the window and not beside the button, because a page that scrolls would cut it off.
  const open = () => {
    if (!button.current) return;
    // On macOS a click alone does not do this, and the keys would go nowhere.
    button.current.focus({ preventScroll: true });
    const { top, bottom, left, right } = button.current.getBoundingClientRect();
    const { innerWidth, innerHeight } = globalThis;
    const below = innerHeight - bottom;
    setPlace({
      ...(top > below ? { bottom: innerHeight - top + GAP } : { top: bottom + GAP }),
      maxHeight: Math.max(top, below) - 2 * GAP,
      ...(edge === "left"
        ? { left, maxWidth: innerWidth - left - GAP }
        : { right: innerWidth - right, maxWidth: right - GAP }),
    });
  };

  useEffect(() => {
    if (!isOpen) return;
    const closeOutside = (event: Event) => {
      if (!(event.target instanceof Node && box.current?.contains(event.target))) close();
    };
    const closeByKey = (event: KeyboardEvent) => {
      if (event.key !== "Escape") return;
      // A dialog around it stays open.
      event.preventDefault();
      close();
      button.current?.focus();
    };
    const outside = ["pointerdown", "focusin", "scroll"];
    const around = box.current;
    outside.forEach((name) => document.addEventListener(name, closeOutside, true));
    around?.addEventListener("keydown", closeByKey);
    globalThis.addEventListener("resize", close);
    return () => {
      outside.forEach((name) => document.removeEventListener(name, closeOutside, true));
      around?.removeEventListener("keydown", closeByKey);
      globalThis.removeEventListener("resize", close);
    };
  }, [isOpen, close]);

  return { place, isOpen, box, button, open, close };
}
