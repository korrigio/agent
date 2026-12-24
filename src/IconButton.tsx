import type { LucideIcon } from "lucide-react";
import { type ComponentProps, type CSSProperties, useId, useState } from "react";

/** Below this distance to the lower edge of the window, the name appears above the icon. */
const ROOM_BELOW = 56;
/** Between the icon and its name. */
const GAP = 4;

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
  const [place, setPlace] = useState<CSSProperties | null>(null);
  const reason = useId();

  // The name is placed in the window and not beside the icon, because a list that scrolls would cut it off.
  const show = (button: HTMLElement) => {
    const { top, bottom, left, right } = button.getBoundingClientRect();
    const { innerWidth, innerHeight } = globalThis;
    setPlace({
      ...(innerHeight - bottom < ROOM_BELOW
        ? { bottom: innerHeight - top + GAP }
        : { top: bottom + GAP }),
      ...(left > innerWidth / 2 ? { right: innerWidth - right } : { left }),
    });
  };
  const hide = () => setPlace(null);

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
      onMouseEnter={(event) => show(event.currentTarget)}
      onMouseLeave={hide}
      onFocus={({ currentTarget }) =>
        currentTarget.matches(":focus-visible") && show(currentTarget)}
      onBlur={hide}
      onKeyDown={(event) => event.key === "Escape" && hide()}
    >
      <Icon />
      {unavailable && <span id={reason} hidden>{unavailable}</span>}
      {place && <span className="tip" style={place} aria-hidden>{unavailable ?? name}</span>}
    </button>
  );
}
