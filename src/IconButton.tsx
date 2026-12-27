import type { LucideIcon } from "lucide-react";
import { type ComponentProps, useId } from "react";
import { useTip } from "./useTip.tsx";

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
  const reason = useId();
  const { tip, hide, reached } = useTip(unavailable ?? name);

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
      {...reached}
      onKeyDown={(event) => event.key === "Escape" && hide()}
    >
      <Icon />
      {unavailable && <span id={reason} hidden>{unavailable}</span>}
      {tip}
    </button>
  );
}
