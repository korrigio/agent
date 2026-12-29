import type { LucideIcon } from "lucide-react";
import { type KeyboardEvent, type ReactNode, useEffect, useRef } from "react";
import { ClassDot } from "./ClassDot.tsx";
import { useMenu } from "./useMenu.ts";

/** One line of the menu. */
export type Entry = {
  key: string | number;
  icon: LucideIcon;
  /** The class it belongs to, whose name is part of `name`. */
  classId?: number | null;
  name: string;
  /** The keys that do the same, as they are written on the keyboard. */
  keys?: string;
  /** For the icon, for example the state of a chat. */
  className?: string;
  /** It is what the teacher sees now. */
  isHere?: boolean;
  isDisabled?: boolean;
  /** It stands apart from those before it. */
  isApart?: boolean;
  onChoose: () => void;
};

/** A button that opens a list of things to do. The keyboard goes through it as in the menus of the system. */
export function ActionMenu({ label, className, edge, entries, children }: {
  label: string;
  className?: string;
  /** The edge of the button at which the menu ends as well. */
  edge?: "left" | "right";
  entries: Entry[];
  /** What the button shows. */
  children: ReactNode;
}) {
  const { place, isOpen, box, button, open, close } = useMenu(edge);
  const list = useRef<HTMLDivElement>(null);
  const items = () => [...list.current?.querySelectorAll<HTMLElement>("[role=menuitem]") ?? []];

  useEffect(() => {
    if (!isOpen) return;
    const all = items();
    (all.find((one) => one.ariaCurrent) ?? all[0])?.focus();
  }, [isOpen]);

  const onKeyDown = (event: KeyboardEvent) => {
    const all = items();
    const at = all.indexOf(document.activeElement as HTMLElement);
    const to = {
      ArrowDown: (at + 1) % all.length,
      ArrowUp: (at - 1 + all.length) % all.length,
      Home: 0,
      End: all.length - 1,
    }[event.key];
    if (event.key === "Tab") return close();
    if (to === undefined) return;
    event.preventDefault();
    all[to].focus();
  };

  return (
    <div className={`with-menu ${className ?? ""}`} ref={box}>
      <button
        type="button"
        className="plain"
        ref={button}
        aria-label={label}
        aria-haspopup="menu"
        aria-expanded={isOpen}
        onClick={isOpen ? close : open}
        onKeyDown={(event) => {
          if (isOpen || event.key !== "ArrowDown") return;
          event.preventDefault();
          open();
        }}
      >
        {children}
      </button>
      {isOpen && (
        <div
          className="menu actions-menu"
          role="menu"
          aria-label={label}
          ref={list}
          style={place}
          onKeyDown={onKeyDown}
        >
          {entries.map(({ key, icon: Icon, classId = null, name, keys, className, ...entry }) => (
            <button
              type="button"
              role="menuitem"
              key={key}
              tabIndex={-1}
              className={`plain ${className ?? ""} ${entry.isApart ? "apart" : ""}`}
              aria-current={entry.isHere || undefined}
              aria-disabled={entry.isDisabled || undefined}
              onClick={() => {
                if (entry.isDisabled) return;
                button.current?.focus();
                close();
                entry.onChoose();
              }}
            >
              <Icon />
              <ClassDot classId={classId} />
              <span>{name}</span>
              {keys && <kbd>{keys}</kbd>}
            </button>
          ))}
        </div>
      )}
    </div>
  );
}
