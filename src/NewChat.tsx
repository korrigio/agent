import { type ReactNode, useState } from "react";
import { NAMES } from "./Accounts.tsx";
import { type Class_Serialize as Class, commands, type Service } from "./bindings.ts";
import { MessageField, PlanInUse } from "./MessageField.tsx";
import { ask, explain } from "./problems.ts";

/** A chat before its first message, on the start page or in a class. */
export function NewChat({ classId, choice, connected, freeGemini, drafts, onBegun, children }: {
  /** The class in which it begins. */
  classId: number | null;
  /** The start page lets the teacher choose the class. */
  choice?: { classes: Class[]; onChoose: (classId: number | null) => void };
  /** The services that can be used, at least one. */
  connected: Service[];
  freeGemini: boolean;
  drafts: Map<string, string>;
  onBegun: (chat: number) => void;
  /** Stands below the message field. */
  children?: ReactNode;
}) {
  const [chosen, setChosen] = useState<Service | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const service = chosen && connected.includes(chosen) ? chosen : connected[0];
  const Heading = choice ? "h1" : "h2";

  const begin = async (text: string) => {
    setProblem(null);
    const result = await ask(commands.beginChat(classId, service, text), explain);
    if ("message" in result) {
      setProblem(result.message);
      return false;
    }
    onBegun(result.data);
    return true;
  };

  return (
    <div className="page new-chat">
      <Heading>Was möchtest du vorbereiten?</Heading>
      <p>
        Eine Stunde, eine ganze Reihe, eine Prüfung oder nur ein Arbeitsblatt: Schreib dem Agenten
        einfach, worum es geht. Ihr könnt auch erst eine Idee besprechen, ganz ohne Dateien.
      </p>
      <MessageField
        place={choice ? "start" : `new in ${classId}`}
        drafts={drafts}
        placeholder="Nächste Woche beginne ich mit Kapitel 1.8. Was schlägst du vor?"
        below={choice && choice.classes.length > 0 && (
          <label>
            Klasse
            <select
              value={classId ?? ""}
              onChange={({ target: { value } }) =>
                choice.onChoose(value === "" ? null : Number(value))}
            >
              <option value="">Ohne Klasse</option>
              {choice.classes.map(({ id, name }) => <option key={id} value={id}>{name}</option>)}
            </select>
          </label>
        )}
        onSend={begin}
      >
        {problem && <p role="alert">{problem}</p>}
        {connected.length > 1 && (
          <fieldset>
            <legend>Mit welcher KI beginnt dieser Chat?</legend>
            {connected.map((one) => (
              <label key={one}>
                <input
                  type="radio"
                  name="service"
                  checked={one === service}
                  onChange={() => setChosen(one)}
                />
                {NAMES[one]}
              </label>
            ))}
          </fieldset>
        )}
      </MessageField>
      <div className="about">
        {choice && classId === null && (
          <p>
            Ohne Klasse kommt der Agent an keine Dateien. {choice.classes.length > 0
              ? "Du kannst dem Chat später eine Klasse geben."
              : "Mit „Neue Klasse“ wählst du einen Ordner für ihn aus."}
          </p>
        )}
        <PlanInUse service={service} freeGemini={freeGemini} onProblem={setProblem} />
      </div>
      {children}
    </div>
  );
}
