import { type LucideIcon, MessagesSquare } from "lucide-react";
import { useState } from "react";
import type { Choice, ClassKind } from "./bindings.ts";
import type { Talking } from "./Conversation.tsx";
import { startingChoice } from "./models.ts";
import { useBegin } from "./useBegin.ts";
import { useUnfinished } from "./useUnfinished.ts";

/** What a talk needs. There is at least one connected service. */
export type TalkProps = {
  /** The model and thoroughness that the settings have for new chats. */
  wanted: Choice | null | undefined;
  onBegun: (chat: number) => void;
} & Pick<Talking, "access" | "noticed" | "unsent">;

/** The teacher sees these as their own first message. How the talk goes on is in `instructions.md`, `class.md` and `area.md` in `src-tauri/src/agent/`. */
const ABOUT_TEACHER = "Lern mich kennen: Stell mir ein paar Fragen zu mir und meinem Unterricht.";
const ABOUT: Record<ClassKind, string> = {
  class: "Lern diese Klasse kennen: Stell mir ein paar Fragen zu ihr.",
  area: "Lern diesen Bereich kennen: Stell mir ein paar Fragen dazu.",
};

/** Begins a chat in which the agent asks what it should know about the teacher or about a class. */
export function BeginTalk({ classId, kind = "class", ...rest }: {
  /** Without a class the talk is about the teacher. */
  classId: number | null;
  /** What this class is. */
  kind?: ClassKind;
  /** Where the app offers the talk by itself. */
  onDecline?: () => void;
} & TalkProps) {
  return (
    <BeginChat
      place={`talk about ${classId}`}
      classId={classId}
      icon={MessagesSquare}
      name="Gespräch beginnen"
      text={classId === null ? ABOUT_TEACHER : ABOUT[kind]}
      {...rest}
    />
  );
}

/** A button that begins a chat with a message that is always the same. */
export function BeginChat(
  { place, classId, icon: Icon, name, text, wanted, onBegun, onDecline, ...talking }: {
    /** Where the message waits when it could not be sent. */
    place: string;
    classId: number | null;
    icon: LucideIcon;
    name: string;
    /** The message of the teacher. */
    text: string;
    onDecline?: () => void;
  } & TalkProps,
) {
  const [busy, setBusy] = useState(false);
  useUnfinished(busy);
  const choice = startingChoice(wanted, talking.access);
  const { begin, notice, problem } = useBegin({
    place,
    classId,
    choice,
    onBegun,
    ...talking,
  });
  const start = async () => {
    setBusy(true);
    await begin({ text, places: [], files: [] });
    setBusy(false);
  };
  if (notice) return notice;
  return (
    <>
      {problem && <p role="alert">{problem}</p>}
      <div className="actions">
        <button type="button" className="primary" onClick={start} disabled={busy}>
          <Icon />
          {name}
        </button>
        {onDecline && (
          <button type="button" onClick={onDecline} disabled={busy}>
            Jetzt nicht
          </button>
        )}
      </div>
    </>
  );
}
