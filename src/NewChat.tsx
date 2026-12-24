import { type ReactNode, useState } from "react";
import {
  type Choice,
  type Class_Serialize as Class,
  commands,
  type MarkedPlace,
} from "./bindings.ts";
import type { Talking } from "./Conversation.tsx";
import { MessageField, PlanInUse } from "./MessageField.tsx";
import { ModelMenu, useChosen } from "./ModelMenu.tsx";
import { serviceOf, startingChoice } from "./models.ts";
import { ask, explain } from "./problems.ts";
import { useNotice } from "./useNotice.tsx";

/** Where a message for a new chat in a class waits until it is sent. */
export const newIn = (classId: number | null) => `new in ${classId}`;

/** A chat before its first message, on the start page or in a class. */
export function NewChat(
  { classId, classChoice, wanted, access, drafts, choices, noticed, marked, onBegun, children }: {
    /** The class in which it begins. */
    classId: number | null;
    /** The start page lets the teacher choose the class. */
    classChoice?: { classes: Class[]; onChoose: (classId: number | null) => void };
    /** The model and thoroughness that the settings have for new chats. */
    wanted: Choice | null | undefined;
    onBegun: (chat: number) => void;
    /** Stands below the message field. */
    children?: ReactNode;
  } & Omit<Talking, "onConnect">,
) {
  const place = classChoice ? "start" : newIn(classId);
  const [chosen, choose] = useChosen(place, choices);
  const [problem, setProblem] = useState<string | null>(null);
  const { mayGoTo, notice } = useNotice(noticed, access.freeGemini);
  /** There is at least one connected service. */
  const next = startingChoice(chosen ?? wanted, access);
  const Heading = classChoice ? "h1" : "h2";

  const begin = async (text: string, places: MarkedPlace[]) => {
    setProblem(null);
    if (!await mayGoTo(serviceOf(next))) return false;
    const result = await ask(commands.beginChat(classId, next, text, places), explain);
    if ("message" in result) {
      setProblem(result.message);
      return false;
    }
    choose(null);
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
      {notice}
      <MessageField
        place={place}
        hidden={notice !== null}
        drafts={drafts}
        marked={marked}
        placeholder="Nächste Woche beginne ich mit Kapitel 1.8. Was schlägst du vor?"
        below={
          <>
            {classChoice && classChoice.classes.length > 0 && (
              <label>
                Klasse
                <select
                  value={classId ?? ""}
                  onChange={({ target: { value } }) =>
                    classChoice.onChoose(value === "" ? null : Number(value))}
                >
                  <option value="">Ohne Klasse</option>
                  {classChoice.classes.map(({ id, name }) => (
                    <option key={id} value={id}>{name}</option>
                  ))}
                </select>
              </label>
            )}
            <ModelMenu choice={next} access={access} onChoose={choose} />
          </>
        }
        onSend={begin}
      >
        {problem && <p role="alert">{problem}</p>}
      </MessageField>
      <div className="about">
        {classChoice && classId === null && (
          <p>
            Ohne Klasse kommt der Agent an keine Dateien. {classChoice.classes.length > 0
              ? "Du kannst dem Chat später eine Klasse geben."
              : "Mit „Neue Klasse“ wählst du einen Ordner für ihn aus."}
          </p>
        )}
        <PlanInUse
          service={serviceOf(next)}
          freeGemini={access.freeGemini}
          onProblem={setProblem}
        />
      </div>
      {children}
    </div>
  );
}
