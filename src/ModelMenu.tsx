import { ChevronDown } from "lucide-react";
import { useId, useState } from "react";
import { NAMES } from "./Accounts.tsx";
import type { Choice, Effort } from "./bindings.ts";
import {
  aboutModel,
  type Access,
  describe,
  EFFORTS,
  hasEffort,
  MODELS,
  offered,
} from "./models.ts";
import { useMenu } from "./useMenu.ts";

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
    <label className="option">
      <input type="radio" name={group} checked={isChosen} onChange={onChoose} />
      <span>{name}</span>
      {about && <small>{about}</small>}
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
    about: string,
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
    <div className="options in-columns">
      <fieldset>
        <legend>Modell</legend>
        <div className="box">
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
        </div>
      </fieldset>
      {hasEffort(choice) && (
        <fieldset>
          <legend>Gründlichkeit</legend>
          <div className="box">
            {(Object.keys(EFFORTS) as Effort[]).map((effort) =>
              option("effort", effort, EFFORTS[effort].name, EFFORTS[effort].about, {
                ...choice,
                effort,
              })
            )}
          </div>
        </fieldset>
      )}
    </div>
  );
}

/** Shows at the message field what the chat works with. A click opens the choice. */
export function ModelMenu({ note, ...props }: Props & {
  /** Stands above the choice. */
  note?: string;
}) {
  const { place, isOpen, box, button, open, close } = useMenu();
  return (
    <div className="with-menu" ref={box}>
      <button
        type="button"
        ref={button}
        aria-expanded={isOpen}
        aria-label={`Modell und Gründlichkeit: ${describe(props.choice)}`}
        onClick={isOpen ? close : open}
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
