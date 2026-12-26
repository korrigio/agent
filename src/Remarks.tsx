import { NotebookPen, Pencil, Trash2 } from "lucide-react";
import { useCallback, useState } from "react";
import { commands, type Occasion_Serialize as Occasion, type Remark } from "./bindings.ts";
import { inShort } from "./days.ts";
import { IconButton } from "./IconButton.tsx";
import { LineEditor } from "./LineEditor.tsx";
import { ask, explain } from "./problems.ts";
import { useAction, useChanges, useLatest } from "./useAction.ts";

/** The app cuts off a longer sentence, see `src-tauri/src/calendar/prepared.rs`. */
export const MAX_REMARK = 300;
/** So many are visible at first. */
const FIRST = 10;
/** Shows the teacher how such a sentence can be. */
export const EXAMPLE = "Aufgabe 3 fehlt noch, die Gruppenarbeit war gut.";

/** An empty one about a lesson. Exams, which can be without a class or a time, are not asked about. */
export function newRemark({ parts, class: of, first, begins }: Occasion): Remark | null {
  if (of === null || begins === null) return null;
  return { lesson: parts[0], class: of, day: first, begins, text: "" };
}

/** How the lessons of a class went, in the words of the teacher. They are in the calendar, so the memory works without them. */
export function Remarks({ classId }: { classId: number }) {
  const [remarks, setRemarks] = useState<Remark[] | null>(null);
  const [draft, setDraft] = useState<Remark | null>(null);
  const [all, setAll] = useState(false);
  /** Why the sentences may be out of date. */
  const [listProblem, setListProblem] = useState<string | null>(null);
  const action = useAction();
  const { busy, problem } = action;

  const begin = useLatest();
  const renew = useCallback(async () => {
    const isLast = begin();
    const result = await ask(commands.readRemarks(classId), explain);
    if (!isLast()) return;
    if ("message" in result) return setListProblem(result.message);
    setListProblem(null);
    setRemarks(result.data);
  }, [classId, begin]);
  // Only the teacher changes them.
  const change = useChanges(action, renew, null);

  const message = problem ?? listProblem;
  const shown = (remarks ?? []).slice(0, all ? undefined : FIRST);
  const hidden = (remarks?.length ?? 0) - shown.length;
  return (
    <section aria-labelledby="remarks">
      <div className="notes-head">
        <h3 id="remarks">
          <NotebookPen />
          <span>Wie die Stunden liefen</span>
        </h3>
      </div>
      {message && <p role="alert">{message}</p>}
      {remarks && (
        <p className="hint">
          {remarks.length === 0
            ? "Nach einer Stunde kannst du auf der Startseite oder im Kalender in einem Satz sagen, wie " +
              "es lief. Der Satz steht dann hier, und der Agent baut darauf auf."
            : "Das hast du nach den Stunden geschrieben. Der Agent kennt die letzten fünf Sätze und " +
              "kann frühere nachlesen. Er ändert sie nicht."}
        </p>
      )}
      <ul>
        {shown.map((remark) => {
          const when = inShort(remark.day);
          const key = JSON.stringify(remark.lesson);
          return (
            <li key={key}>
              {draft && JSON.stringify(draft.lesson) === key
                ? (
                  <LineEditor
                    label={`Wie lief es am ${when}?`}
                    text={draft.text}
                    maxLength={MAX_REMARK}
                    busy={busy}
                    onChange={(text) => setDraft({ ...draft, text })}
                    onSave={() => change(() => commands.writeRemark(draft), () => setDraft(null))}
                    onCancel={() => setDraft(null)}
                  />
                )
                : (
                  <>
                    <span>
                      <small>{when}:</small> {remark.text}
                    </span>
                    <IconButton
                      icon={Pencil}
                      name="Ändern"
                      label={`Ändern: ${remark.text}`}
                      disabled={busy || draft !== null}
                      onClick={() => setDraft(remark)}
                    />
                    <IconButton
                      icon={Trash2}
                      name="Löschen"
                      label={`Löschen: ${remark.text}`}
                      disabled={busy}
                      onClick={() => change(() => commands.deleteRemark(remark.lesson))}
                    />
                  </>
                )}
            </li>
          );
        })}
      </ul>
      {hidden > 0 && (
        <button type="button" onClick={() => setAll(true)}>
          {hidden === 1 ? "1 früheren Satz zeigen" : `${hidden} frühere Sätze zeigen`}
        </button>
      )}
    </section>
  );
}
