import { CalendarCheck, Paperclip } from "lucide-react";
import { useId, useMemo, useState } from "react";
import {
  type ChatEntry_Serialize as ChatEntry,
  commands,
  type Part,
  type Situation_Serialize as Situation,
} from "./bindings.ts";
import { ChooseFile } from "./ChooseFile.tsx";
import { whenOf } from "./days.ts";
import { chatsOf, Finished, Prepared, type Ways, type WaysOfLesson } from "./Prepared.tsx";
import { useAction, useChanges, useReading } from "./useAction.ts";

/** Where the teacher stands with this exam or with this lesson, which is on this day. Without a part there is nothing to read. */
export function useSituation({ part, day, news, onChanged }: {
  part: Part | null;
  day: string;
  /** Another one means that something can be different. */
  news: unknown;
  /** The teacher has changed something here. */
  onChanged: () => void;
}) {
  const key = JSON.stringify(part);
  const question = useMemo(() => {
    const part: Part | null = JSON.parse(key);
    return part && (() => commands.readSituation(part, day));
  }, [key, day]);
  const { answer: situation, problem: readProblem, renew } = useReading(question);
  const action = useAction();
  const changeAndRead = useChanges(action, renew, news);
  const change: typeof changeAndRead = (command, onDone = () => {}) =>
    changeAndRead(command, () => {
      onDone();
      onChanged();
    });
  return { situation, problem: action.problem ?? readProblem, busy: action.busy, change };
}

/** What there is for a lesson or an exam, and what the teacher can do about it. */
export function PreparationOf(
  { situation, chats, busy, hasUnsaved = false, change, onSubstitute, ...ways }:
    & {
      situation: Situation;
      chats: ChatEntry[];
      /** Something on this page is not stored yet, so the teacher does not leave it from here. */
      hasUnsaved?: boolean;
    }
    & Pick<ReturnType<typeof useSituation>, "busy" | "change">
    & Ways
    & Partial<Pick<WaysOfLesson, "onSubstitute">>,
) {
  const [choosing, setChoosing] = useState(false);
  const heading = useId();
  const { preparation, isOver } = situation;
  const { occasion, chosen, files } = preparation;
  const { class: classId, parts, isFinished } = occasion;
  const own = chatsOf(preparation, chats);
  const isComing = !isOver && occasion.state !== "cancelled";
  if (classId === null) return null;
  if (!isComing && own.length + chosen.length + files.length === 0) return null;
  const thing = occasion.title === null ? "Stunde" : "Prüfung";
  const choose = (path: string, isWanted: boolean) =>
    change(() => commands.chooseFile(classId, parts, path, isWanted), () => setChoosing(false));
  return (
    <section aria-labelledby={heading}>
      <h3 id={heading}>Für diese {thing}</h3>
      {parts.length > 1 && <p>{whenOf(occasion)}</p>}
      <Prepared
        preparation={preparation}
        chats={chats}
        disabled={hasUnsaved}
        onOpenChat={ways.onOpenChat}
        onOpenFile={ways.onOpenFile}
        onTakeOff={(path) => void choose(path, false)}
      />
      {hasUnsaved && (
        <p className="hint">Speichere zuerst, was du geändert hast. Dann kommst du hier weiter.</p>
      )}
      {isComing && (
        <div className="actions">
          {own.length === 0 && !isFinished && (
            <button
              type="button"
              className="primary"
              disabled={hasUnsaved}
              onClick={() => ways.onPrepare(occasion)}
            >
              <CalendarCheck />
              {thing} vorbereiten
            </button>
          )}
          {!choosing && (
            <button type="button" onClick={() => setChoosing(true)}>
              <Paperclip />Datei hinzufügen
            </button>
          )}
          <Finished
            isFinished={isFinished}
            busy={busy}
            about={heading}
            onChange={(isFinished) =>
              void change(() => commands.setFinished(classId, parts, isFinished))}
          />
          {onSubstitute && (
            <button
              type="button"
              className="link"
              title="Material, mit dem eine Kollegin oder ein Kollege ohne dich zurechtkommt"
              onClick={() => onSubstitute(occasion)}
            >
              Vertretung vorbereiten
            </button>
          )}
        </div>
      )}
      {isComing && choosing && (
        <ChooseFile
          classId={classId}
          taken={chosen.map(({ path }) => path)}
          busy={busy}
          onChoose={(path) => void choose(path, true)}
          onClose={() => setChoosing(false)}
        />
      )}
    </section>
  );
}
