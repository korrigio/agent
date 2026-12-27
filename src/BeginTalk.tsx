import { MessagesSquare } from "lucide-react";
import { useState } from "react";
import type { Choice } from "./bindings.ts";
import type { Talking } from "./Conversation.tsx";
import { startingChoice } from "./models.ts";
import { useBegin } from "./useBegin.ts";

/** What a talk needs. There is at least one connected service. */
export type TalkProps = {
  /** The model and thoroughness that the settings have for new chats. */
  wanted: Choice | null | undefined;
  onBegun: (chat: number) => void;
} & Pick<Talking, "access" | "noticed" | "unsent">;

/** The teacher sees these as their own first message. How the talk goes on is in `src-tauri/src/agent/instructions.md`. */
const ABOUT_TEACHER = "Lern mich kennen: Stell mir ein paar Fragen zu mir und meinem Unterricht.";
const ABOUT_CLASS = "Lern diese Klasse kennen: Stell mir ein paar Fragen zu ihr.";

/** Begins a chat in which the agent asks what it should know about the teacher or about a class. */
export function BeginTalk({ classId, wanted, onBegun, onDecline, ...talking }: {
  /** Without a class the talk is about the teacher. */
  classId: number | null;
  /** Where the app offers the talk by itself. */
  onDecline?: () => void;
} & TalkProps) {
  const [busy, setBusy] = useState(false);
  const choice = startingChoice(wanted, talking.access);
  const { begin, notice, problem } = useBegin({
    place: `talk about ${classId}`,
    classId,
    choice,
    onBegun,
    ...talking,
  });
  const start = async () => {
    setBusy(true);
    const text = classId === null ? ABOUT_TEACHER : ABOUT_CLASS;
    await begin({ text, places: [], files: [] });
    setBusy(false);
  };
  if (notice) return notice;
  return (
    <>
      {problem && <p role="alert">{problem}</p>}
      <div className="actions">
        <button type="button" className="primary" onClick={start} disabled={busy}>
          <MessagesSquare />Gespräch beginnen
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
