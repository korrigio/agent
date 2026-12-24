import { ChevronDown } from "lucide-react";
import { type CSSProperties, useEffect, useId, useRef, useState } from "react";
import { NAMES } from "./Accounts.tsx";
import type { Choice, Effort } from "./bindings.ts";
import { aboutModel, type Access, describe, EFFORTS, MODELS, offered } from "./models.ts";

/** Between the button and the choice, and between the choice and the edge of the window. */
const GAP = 6;

type Props = { choice: Choice; access: Access; onChoose: (choice: Choice) => void };

/** What the teacher has chosen for the next message at this place. It waits there like an unsent text. */
export function useChosen(place: string, choices: Map<string, Choice>) {
  const [chosen, setChosen] = useState(choices.get(place) ?? null);
  const choose = (choice: Choice | null) => {
    setChosen(choice);
    if (choice) choices.set(place, choice);
    else choices.delete(place);
  };
  return [chosen, choose] as const;
}

/** One of several things to choose from, with a few words about it. */
export function Option({ group, name, about, isChosen, onChoose }: {
  /** The same for all of which only one can be chosen. */
  group: string;
  name: string;
  about?: string;
  isChosen: boolean;
  onChoose: () => void;
}) {
  return (
    <label>
      <input type="radio" name={group} checked={isChosen} onChange={onChoose} />
      <span>
        {name}
        {about && <small>{about}</small>}
      </span>
    </label>
  );
}

/** The models of the connected services and the levels of thoroughness. */
export function ModelChoice({ choice, access, onChoose }: Props) {
  const group = useId();
  const option = (
    kind: "model" | "effort",
    key: string,
    name: string,
    about: string | undefined,
    next: Choice,
  ) => (
    <Option
      key={key}
      group={`${group}-${kind}`}
      name={name}
      about={about}
      isChosen={next[kind] === choice[kind]}
      onChoose={() => onChoose(next)}
    />
  );
  const models = offered(access);
  return (
    <div className="options">
      {access.connected.map((service) => (
        <fieldset key={service}>
          <legend>{NAMES[service]}</legend>
          {models.filter((model) => MODELS[model].service === service).map((model) =>
            option("model", model, MODELS[model].name, aboutModel(model, access), {
              ...choice,
              model,
            })
          )}
        </fieldset>
      ))}
      <fieldset>
        <legend>Gründlichkeit</legend>
        {(Object.keys(EFFORTS) as Effort[]).map((effort) =>
          option("effort", effort, EFFORTS[effort].name, EFFORTS[effort].about, {
            ...choice,
            effort,
          })
        )}
      </fieldset>
    </div>
  );
}

/** Shows at the message field what the chat works with. A click opens the choice. */
export function ModelMenu({ note, ...props }: Props & {
  /** Stands above the choice. */
  note?: string;
}) {
  /** Where the choice stands in the window while it is open. */
  const [place, setPlace] = useState<CSSProperties | null>(null);
  const isOpen = place !== null;
  const menu = useRef<HTMLDivElement>(null);
  const button = useRef<HTMLButtonElement>(null);

  // It is placed in the window and not beside the button, because a page that scrolls would cut it off.
  const open = (button: HTMLElement) => {
    const { top, bottom, left } = button.getBoundingClientRect();
    const { innerWidth, innerHeight } = globalThis;
    const below = innerHeight - bottom;
    setPlace({
      ...(top > below ? { bottom: innerHeight - top + GAP } : { top: bottom + GAP }),
      maxHeight: Math.max(top, below) - 2 * GAP,
      left,
      maxWidth: innerWidth - left - GAP,
    });
  };

  useEffect(() => {
    if (!isOpen) return;
    const close = () => setPlace(null);
    const closeOutside = (event: Event) => {
      if (!(event.target instanceof Node && menu.current?.contains(event.target))) close();
    };
    const outside = ["pointerdown", "focusin", "scroll"];
    outside.forEach((name) => document.addEventListener(name, closeOutside, true));
    globalThis.addEventListener("resize", close);
    return () => {
      outside.forEach((name) => document.removeEventListener(name, closeOutside, true));
      globalThis.removeEventListener("resize", close);
    };
  }, [isOpen]);

  return (
    <div
      className="model-menu"
      ref={menu}
      onKeyDown={(event) => {
        if (event.key !== "Escape" || !isOpen) return;
        setPlace(null);
        button.current?.focus();
      }}
    >
      <button
        type="button"
        ref={button}
        aria-expanded={isOpen}
        aria-label={`Modell und Gründlichkeit: ${describe(props.choice)}`}
        onClick={({ currentTarget }) => isOpen ? setPlace(null) : open(currentTarget)}
      >
        {describe(props.choice)}
        <ChevronDown />
      </button>
      {isOpen && (
        <div className="menu" style={place} role="group" aria-label="Modell und Gründlichkeit">
          {note && <p>{note}</p>}
          <ModelChoice {...props} />
        </div>
      )}
    </div>
  );
}
