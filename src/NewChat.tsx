import { CalendarCheck, CalendarRange, ListTodo, type LucideIcon, X } from "lucide-react";
import { type ReactNode, useState } from "react";
import type {
  Choice,
  Class_Serialize as Class,
  ClassKind,
  Occasion_Serialize as Occasion,
} from "./bindings.ts";
import { ClassMenu, labelsOf } from "./ClassMenu.tsx";
import type { Talking } from "./Conversation.tsx";
import { FromElsewhere } from "./FromElsewhere.tsx";
import { whenOf } from "./days.ts";
import { IconButton } from "./IconButton.tsx";
import { MessageField, PlanInUse } from "./MessageField.tsx";
import { ModelMenu, useChosen } from "./ModelMenu.tsx";
import { serviceOf, startingChoice } from "./models.ts";
import { useBegin } from "./useBegin.ts";
import type { Topic } from "./tabs.ts";
import type { Handover } from "./useHandovers.ts";

/** The place of the message on the start page. */
export const START_PLACE = "start";

/** Every first message about a substitution begins with it. What follows from it is in `src-tauri/src/agent/teaching.md`. */
const SUBSTITUTION = "Bereite diese Stunde für eine Vertretung vor.";

/** What a chat is about from its first message on, and what the app suggests to write. */
type Task = {
  /** Every first message begins with it. */
  opening: string;
  suggestion: { label: string; text: string };
};

/** A sequence of the plan for the school year. How it is planned is in `src-tauri/src/agent/teaching.md`. */
const aboutSequence = (title: string): Task => ({
  opening: `Es geht um die Unterrichtssequenz „${title}“.`,
  suggestion: {
    label: "Unterrichtssequenz planen",
    text: `Plane mit mir die Unterrichtssequenz „${title}“.`,
  },
});

/** Something that the teacher has to do. */
const aboutTodo = (text: string): Task => ({
  opening: `Ich habe zu erledigen: „${text}“.`,
  suggestion: { label: "Dabei helfen lassen", text: `Hilf mir dabei: „${text}“` },
});

const SUBSTITUTE: Task = {
  opening: SUBSTITUTION,
  suggestion: { label: "Vertretung vorbereiten", text: SUBSTITUTION },
};

/** What stands above the field and in it. */
const ABOUT: Record<ClassKind, { heading: string; text: string; example: string }> = {
  class: {
    heading: "Was möchtest du vorbereiten?",
    text:
      "Eine Stunde, eine Unterrichtssequenz, eine Prüfung oder nur ein Arbeitsblatt: Schreib dem " +
      "Agenten einfach, worum es geht. Ihr könnt auch erst eine Idee besprechen, ganz ohne Dateien.",
    example: "Nächste Woche beginne ich mit Kapitel 1.8. Was schlägst du vor?",
  },
  area: {
    heading: "Was steht an?",
    text: "Ein Elternbrief, ein Terminplan, ein Protokoll oder ein Konzept: Schreib dem Agenten " +
      "einfach, worum es geht. Ein großes Projekt könnt ihr auch erst zusammen planen.",
    example: "Im März wählen die Schüler ihre Kurse. Was muss ich bis dahin erledigen?",
  },
};

/** What the new chat is about, until the teacher takes it away. */
function About({ icon: Icon, label, onForget, children }: {
  icon: LucideIcon;
  /** What the button to take it away does. */
  label: string;
  onForget?: () => void;
  children: ReactNode;
}) {
  return (
    <p className="for-lesson">
      <Icon />
      <span>{children}</span>
      {onForget && <IconButton icon={X} name="Entfernen" label={label} onClick={onForget} />}
    </p>
  );
}

/** A chat before its first message, on the start page or in a class. */
export function NewChat(
  {
    place,
    classId,
    kind = "class",
    classChoice,
    wanted,
    access,
    drafts,
    attached,
    speech,
    choices,
    noticed,
    unsent,
    marked,
    prepares,
    isSubstitution = false,
    about,
    onForget,
    from,
    onBegun,
    children,
  }: {
    /** Where the message waits until it is sent. `START_PLACE` for the start page. */
    place: string;
    /** The class in which it begins. */
    classId: number | null;
    /** What this class is. */
    kind?: ClassKind;
    /** The teacher can choose the class here. */
    classChoice?: { classes: Class[]; onChoose: (classId: number | null) => void };
    /** The model and thoroughness that the settings have for new chats. */
    wanted: Choice | null | undefined;
    /** The lesson or the exam that the chat will prepare. */
    prepares?: Occasion;
    /** It prepares this lesson for a colleague who takes it. */
    isSubstitution?: boolean;
    /** What else the chat will be about. */
    about?: Topic;
    /** It shall not be about this any more. */
    onForget?: () => void;
    /** What the teacher took along from another class or got from a colleague. */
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
  const [chosen, choose] = useChosen(place, choices);
  /** There is at least one connected service. */
  const next = startingChoice(chosen ?? wanted, access);
  // A class in the bar has the first heading already.
  const Heading = place === START_PLACE ? "h1" : "h2";
  const thing = prepares?.title === null ? "Stunde" : "Prüfung";

  const [linkProblem, setLinkProblem] = useState<string | null>(null);
  const { begin, notice, problem: unsentProblem } = useBegin({
    place,
    classId,
    choice: next,
    access,
    noticed,
    unsent,
    prepares: prepares?.parts ?? [],
    origin: from?.handover.origin,
    onBegun: (chat) => {
      choose(null);
      onBegun(chat);
    },
  });

  const problem = linkProblem ?? unsentProblem;
  const task = isSubstitution
    ? SUBSTITUTE
    : about
    ? (about.kind === "todo" ? aboutTodo : aboutSequence)(about.name)
    : null;
  return (
    <div className="page new-chat">
      <Heading>{from ? "Für diese Klasse anpassen" : ABOUT[kind].heading}</Heading>
      {!from && <p>{ABOUT[kind].text}</p>}
      {notice}
      {prepares && (
        <About icon={CalendarCheck} label={`Nicht für diese ${thing}`} onForget={onForget}>
          {isSubstitution ? "Vertretung für die" : "Für die"} {thing}
          {prepares.title !== null && ` „${prepares.title}“`}: <strong>{whenOf(prepares)}</strong>
        </About>
      )}
      {about?.kind === "todo" && (
        <About icon={ListTodo} label="Nicht dafür" onForget={onForget}>
          Zu erledigen: <strong>„{about.name}“</strong>
        </About>
      )}
      {about?.kind === "sequence" && (
        <About
          icon={CalendarRange}
          label="Nicht für diese Unterrichtssequenz"
          onForget={onForget}
        >
          Für die Unterrichtssequenz <strong>„{about.name}“</strong>
        </About>
      )}
      {from && <FromElsewhere {...from} />}
      <MessageField
        place={place}
        hidden={notice !== null}
        drafts={drafts}
        attached={attached}
        speech={speech}
        unsent={unsent}
        marked={marked}
        placeholder={isSubstitution
          ? "Sie üben gerade Längengrade. Das Buch haben alle dabei."
          : about?.kind === "todo"
          ? "Was brauche ich dafür?"
          : about
          ? "Sie sollen viel selbst ausprobieren. Was schlägst du vor?"
          : prepares
          ? "Das Thema ist Kapitel 1.8. Was schlägst du vor?"
          : ABOUT[kind].example}
        suggestion={from ? undefined : task?.suggestion ?? (prepares && {
          label: `Vorschlag für diese ${thing}`,
          text: `Mach mir einen Vorschlag für diese ${thing}.`,
        })}
        below={
          <>
            {classChoice && classChoice.classes.length > 0 && (
              <ClassMenu
                label={labelsOf(classChoice.classes).label}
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
          if (!task || text === task.suggestion.text) return begin(message);
          return begin({ ...message, text: `${task.opening}\n${text}` });
        }}
      >
        {problem && <p role="alert">{problem}</p>}
      </MessageField>
      <div className="about">
        {classChoice && classId === null && (
          <p>
            {classChoice.classes.length > 0
              ? "Ohne Klasse kümmert sich der Agent um alle Klassen und Bereiche: Sag ihm, was ansteht, " +
                "und er ändert Termine, Schuljahrespläne und was zu erledigen ist. Dafür geht an die KI, " +
                "was davon in der App steht, auch deine Stunden. An Dateien kommt er nur, wenn du sie " +
                "hier hinzufügst. Du kannst den Chat später zuordnen."
              : "Der Agent trägt ein, welche Termine du hast und was zu erledigen ist. An Dateien kommt " +
                "er nur, wenn du sie hier hinzufügst. Mit „Neue Klasse“ wählst du einen Ordner für ihn " +
                "aus."}
          </p>
        )}
        <PlanInUse
          service={serviceOf(next)}
          freeGemini={access.freeGemini}
          onProblem={setLinkProblem}
        />
      </div>
      {children}
    </div>
  );
}
