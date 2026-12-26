import type { LucideIcon } from "lucide-react";
import { type ComponentProps, useEffect, useId, useLayoutEffect, useRef, useState } from "react";

/** Between the button and its name. In pixels. */
const GAP = 4;
/** Where there is little room, the name may lie over the empty edge of the button. In pixels. */
const OVERLAP = 5;
/** Between the name and the lower edge of the window. In pixels. */
const MARGIN = 2;
/** The mouse has to stay so long on an icon, so that nothing flickers when it only passes. In milliseconds, as in Korrigio. */
const DELAY = 400;
/** From one icon to the next, the name appears at once. In milliseconds. */
const BETWEEN = 200;
/** It has the focus, and not because of a click, see `watchMouse.ts`. */
const BY_KEYBOARD = ":root:not([data-mouse]) :focus-visible";
/** When a name was last to be seen on the page. */
const lastSeen = { at: -Infinity };

type Props = Omit<ComponentProps<"button">, "type" | "aria-label" | "children" | "className"> & {
  icon: LucideIcon;
  /** What the button does, in one or two words. It appears when the mouse or the keyboard reaches the icon. */
  name: string;
  /** The whole name for screen readers, for example with the thing that the button is about. */
  label?: string;
  /** Why the button does nothing at the moment. It can still be reached, so that the teacher learns the reason. */
  unavailable?: string;
};

/** A button that is only an icon. */
export function IconButton(
  { icon: Icon, name, label = name, unavailable, onClick, ...rest }: Props,
) {
  /** The button whose name can be seen. */
  const [named, setNamed] = useState<HTMLElement | null>(null);
  const tip = useRef<HTMLSpanElement>(null);
  const waiting = useRef<ReturnType<typeof setTimeout>>(undefined);
  const reason = useId();
  const text = unavailable ?? name;
  useEffect(() => () => clearTimeout(waiting.current), []);

  // The name is placed in the window and not beside the icon, because a list that scrolls would cut it off. It stands above only
  // when there is no room below, because there it can lie over what the teacher writes.
  useLayoutEffect(() => {
    if (!named || !tip.current) return;
    const { style } = tip.current;
    const { top, bottom, left, right } = named.getBoundingClientRect();
    const { innerWidth, innerHeight } = globalThis;
    const isLeft = left <= innerWidth / 2;
    style.left = isLeft ? `${left}px` : "auto";
    style.right = isLeft ? "auto" : `${innerWidth - right}px`;
    // Only now, because its height depends on the room beside it.
    const lowest = innerHeight - MARGIN - tip.current.offsetHeight;
    const isAbove = lowest < bottom - OVERLAP;
    style.top = isAbove ? "auto" : `${Math.min(bottom + GAP, lowest)}px`;
    style.bottom = isAbove ? `${innerHeight - top + GAP}px` : "auto";
  }, [named, text]);

  const show = (button: HTMLElement) => {
    clearTimeout(waiting.current);
    setNamed(button);
  };
  const showSoon = (button: HTMLElement) => {
    if (performance.now() - lastSeen.at < BETWEEN) return show(button);
    clearTimeout(waiting.current);
    waiting.current = setTimeout(() => setNamed(button), DELAY);
  };
  const hide = () => {
    clearTimeout(waiting.current);
    if (named) lastSeen.at = performance.now();
    setNamed(null);
  };

  return (
    <button
      {...rest}
      type="button"
      className="icon"
      aria-label={label}
      aria-disabled={unavailable !== undefined || undefined}
      aria-describedby={unavailable && reason}
      onClick={(event) => {
        hide();
        if (unavailable === undefined) onClick?.(event);
      }}
      onMouseEnter={(event) => showSoon(event.currentTarget)}
      onMouseLeave={hide}
      onFocus={({ currentTarget }) => currentTarget.matches(BY_KEYBOARD) && show(currentTarget)}
      onBlur={hide}
      onKeyDown={(event) => event.key === "Escape" && hide()}
    >
      <Icon />
      {unavailable && <span id={reason} hidden>{unavailable}</span>}
      {named && <span className="tip" ref={tip} aria-hidden>{text}</span>}
    </button>
  );
}
