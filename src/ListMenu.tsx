import { Check, ChevronDown, type LucideIcon } from "lucide-react";
import { type KeyboardEvent, useEffect, useId, useRef, useState } from "react";
import { useMenu } from "./useMenu.ts";

/** After this time without a key, the next letter begins a new name. In milliseconds. */
const PAUSE = 800;
const NOTHING_TYPED = { text: "", time: 0 };

/** One thing to choose. */
export type Choosable<T> = {
  value: T;
  name: string;
  icon: LucideIcon;
  /** It stands apart from the others, because it means something else. */
  isApart?: boolean;
};

/** Shows what is chosen. A click opens the list of everything, which works with the keyboard like the lists of the system. */
export function ListMenu<T extends string | number | null>(
  { label, options, chosen, none, onChoose }: {
    /** What is chosen here, for screen readers. The name of the chosen one follows it. */
    label: string;
    options: Choosable<T>[];
    chosen: T;
    /** What the button shows when the chosen one is not among the options. */
    none: { name: string; icon: LucideIcon };
    onChoose: (chosen: T) => void;
  },
) {
  const menu = useMenu();
  const { isOpen, close } = menu;
  /** Where the keyboard or the mouse is in the list. */
  const [active, setActive] = useState(chosen);
  const id = useId();
  const list = useRef<HTMLUListElement>(null);
  /** The letters that were just typed, and when the last one was. */
  const typed = useRef(NOTHING_TYPED);

  /** The line in the open list, otherwise the chosen one. Below zero if there is none. */
  const index = options.findIndex(({ value }) => value === (isOpen ? active : chosen));
  const at = Math.max(index, 0);
  const { name, icon: Icon } = options.find(({ value }) => value === chosen) ?? none;

  useEffect(() => {
    // Newer browsers return something here, which React would take for the end of the effect.
    if (isOpen) list.current?.children[at]?.scrollIntoView({ block: "nearest" });
  }, [isOpen, at]);

  const open = () => {
    typed.current = NOTHING_TYPED;
    setActive(chosen);
    menu.open();
  };

  const choose = (value: T) => {
    close();
    onChoose(value);
  };

  /** Goes to the next name that begins with the typed letters. The same letter again goes on to the one after it. */
  const seek = (letter: string, now: number) => {
    const { text: before, time: last } = typed.current;
    const text = (now - last > PAUSE ? "" : before) + letter.toLowerCase();
    typed.current = { text, time: now };
    const next = (start: string, from: number) =>
      [...options.slice(from), ...options.slice(0, from)]
        .find(({ name }) => name.toLowerCase().startsWith(start));
    const isRepeated = text === text[0].repeat(text.length);
    const found = next(text, text.length > 1 ? at : index + 1) ??
      (isRepeated ? next(text[0], index + 1) : undefined);
    if (found) setActive(found.value);
  };

  const onKeyDown = (event: KeyboardEvent) => {
    const { key, timeStamp } = event;
    if (event.ctrlKey || event.metaKey || (event.altKey && key.length === 1)) return;
    const { text, time } = typed.current;
    // Within a name the space bar is a letter, otherwise it chooses.
    const isTyping = isOpen && text !== "" && timeStamp - time <= PAUSE;
    const move = (to: number) => {
      typed.current = NOTHING_TYPED;
      setActive(options[to].value);
    };
    if (isOpen && (key === "Enter" || (key === " " && !isTyping))) choose(options[at].value);
    else if (key === "ArrowDown" && isOpen) move(Math.min(at + 1, options.length - 1));
    else if (key === "ArrowUp" && isOpen) move(Math.max(at - 1, 0));
    else if (key === "Home" && isOpen) move(0);
    else if (key === "End" && isOpen) move(options.length - 1);
    else if (key === "ArrowDown" || key === "ArrowUp") open();
    else if (key.length === 1 && (key !== " " || isTyping)) {
      if (!isOpen) open();
      seek(key, timeStamp);
    } else return;
    event.preventDefault();
  };

  return (
    <div className="with-menu list-menu" ref={menu.box}>
      <button
        type="button"
        role="combobox"
        ref={menu.button}
        aria-label={`${label} ${name}`}
        aria-haspopup="listbox"
        aria-expanded={isOpen}
        aria-controls={isOpen ? id : undefined}
        aria-activedescendant={isOpen ? `${id}-${at}` : undefined}
        onClick={isOpen ? close : open}
        onKeyDown={onKeyDown}
      >
        <Icon />
        <span className="name">{name}</span>
        <ChevronDown />
      </button>
      {isOpen && (
        <ul
          className="menu"
          id={id}
          ref={list}
          style={menu.place}
          role="listbox"
          aria-label={label}
          // The button keeps the focus, and with it the keys.
          onMouseDown={(event) => event.preventDefault()}
        >
          {options.map(({ value, name, icon: OptionIcon, isApart = false }, row) => {
            const isChosen = value === chosen;
            return (
              <li
                key={value}
                id={`${id}-${row}`}
                role="option"
                aria-selected={isChosen}
                className={`${row === at ? "active" : ""} ${isApart ? "apart" : ""}`}
                onPointerMove={() => setActive(value)}
                onClick={() => choose(value)}
              >
                <OptionIcon />
                <span>{name}</span>
                {isChosen && <Check />}
              </li>
            );
          })}
        </ul>
      )}
    </div>
  );
}
