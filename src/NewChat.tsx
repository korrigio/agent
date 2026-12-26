import { CalendarCheck, X } from "lucide-react";
import type { ReactNode } from "react";
import type {
  Choice,
  Class_Serialize as Class,
  Occasion_Serialize as Occasion,
} from "./bindings.ts";
import { ClassMenu } from "./ClassMenu.tsx";
import type { Talking } from "./Conversation.tsx";
import { FromOtherClass } from "./HandOver.tsx";
import { whenOf } from "./days.ts";
import { IconButton } from "./IconButton.tsx";
import { MessageField, PlanInUse } from "./MessageField.tsx";
import { ModelMenu, useChosen } from "./ModelMenu.tsx";
import { serviceOf, startingChoice } from "./models.ts";
import { useBegin } from "./useBegin.ts";
import type { Handover } from "./useHandovers.ts";

/** Where a message for a new chat in a class waits until it is sent. */
export const newIn = (classId: number | null) => `new in ${classId}`;

/** Every first message about a substitution begins with it. What follows from it is in `src-tauri/src/agent/teaching.md`. */
const SUBSTITUTION = "Bereite diese Stunde für eine Vertretung vor.";

/** A chat before its first message, on the start page or in a class. */
export function NewChat(
  {
    classId,
    classChoice,
    wanted,
    access,
    drafts,
    attached,
    speech,
    choices,
    noticed,
    marked,
    prepares,
    isSubstitution = false,
    onForget,
    from,
    onBegun,
    children,
  }: {
    /** The class in which it begins. */
    classId: number | null;
    /** The start page lets the teacher choose the class. */
    classChoice?: { classes: Class[]; onChoose: (classId: number | null) => void };
    /** The model and thoroughness that the settings have for new chats. */
    wanted: Choice | null | undefined;
    /** The lesson or the exam that the chat will prepare. */
    prepares?: Occasion;
    /** It prepares this lesson for a colleague who takes it. */
    isSubstitution?: boolean;
    /** It shall not prepare this any more. */
    onForget?: () => void;
    /** What the teacher took along from another class. */
    from?: {
      handover: Handover;
      onChange: (summary: string) => void;
      onDiscard: () => void;
    };
    onBegun: (chat: number) => void;
    /** Stands below the message field. */
    children?: ReactNode;
  } & Omit<Talking, "onConnect">,
) {
  const place = classChoice ? "start" : from?.handover.place ?? newIn(classId);
  const [chosen, choose] = useChosen(place, choices);
  /** There is at least one connected service. */
  const next = startingChoice(chosen ?? wanted, access);
  const Heading = classChoice ? "h1" : "h2";
  const thing = prepares?.title === null ? "Stunde" : "Prüfung";

  const { begin, notice, problem, setProblem } = useBegin({
    classId,
    choice: next,
    access,
    noticed,
    prepares: prepares?.parts ?? [],
    origin: from?.handover.origin,
    onBegun: (chat) => {
      choose(null);
      onBegun(chat);
    },
  });

  return (
    <div className="page new-chat">
      <Heading>{from ? "Für diese Klasse anpassen" : "Was möchtest du vorbereiten?"}</Heading>
      {!from && (
        <p>
          Eine Stunde, eine Unterrichtssequenz, eine Prüfung oder nur ein Arbeitsblatt: Schreib dem
          Agenten einfach, worum es geht. Ihr könnt auch erst eine Idee besprechen, ganz ohne
          Dateien.
        </p>
      )}
      {notice}
      {prepares && (
        <p className="for-lesson">
          <CalendarCheck />
          <span>
            {isSubstitution ? "Vertretung für die" : "Für die"} {thing}
            {prepares.title !== null && ` „${prepares.title}“`}: <strong>{whenOf(prepares)}</strong>
          </span>
          {onForget && (
            <IconButton
              icon={X}
              name="Entfernen"
              label={`Nicht für diese ${thing}`}
              onClick={onForget}
            />
          )}
        </p>
      )}
      {from && <FromOtherClass {...from} />}
      <MessageField
        place={place}
        hidden={notice !== null}
        drafts={drafts}
        attached={attached}
        speech={speech}
        marked={marked}
        placeholder={isSubstitution
          ? "Sie üben gerade Längengrade. Das Buch haben alle dabei."
          : prepares
          ? "Das Thema ist Kapitel 1.8. Was schlägst du vor?"
          : "Nächste Woche beginne ich mit Kapitel 1.8. Was schlägst du vor?"}
        suggestion={prepares && !from
          ? isSubstitution ? { label: "Vertretung vorbereiten", text: SUBSTITUTION } : {
            label: `Vorschlag für diese ${thing}`,
            text: `Mach mir einen Vorschlag für diese ${thing}.`,
          }
          : undefined}
        below={
          <>
            {classChoice && classChoice.classes.length > 0 && (
              <ClassMenu
                label="Klasse:"
                classes={classChoice.classes}
                classId={classId}
                none="Ohne Klasse"
                canBeNone
                onChoose={classChoice.onChoose}
              />
            )}
            <ModelMenu choice={next} access={access} onChoose={choose} />
          </>
        }
        onSend={(message) => {
          const { text } = message;
          const needsTask = isSubstitution && text !== SUBSTITUTION;
          return begin(needsTask ? { ...message, text: `${SUBSTITUTION}\n${text}` } : message);
        }}
      >
        {problem && <p role="alert">{problem}</p>}
      </MessageField>
      <div className="about">
        {classChoice && classId === null && (
          <p>
            Ohne Klasse kommt der Agent nur an Dateien, die du hier hinzufügst.{" "}
            {classChoice.classes.length > 0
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
