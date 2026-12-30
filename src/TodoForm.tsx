import {
  CalendarDays,
  CalendarOff,
  Check,
  GraduationCap,
  MessageSquarePlus,
  Trash2,
} from "lucide-react";
import { type FormEvent, useCallback, useEffect, useId, useState } from "react";
import {
  type Class_Serialize as Class,
  commands,
  type Due_Serialize as Due,
  type Occasion_Serialize as Occasion,
  type Part,
  type TodoDetails_Serialize as TodoDetails,
} from "./bindings.ts";
import { isArea } from "./classKind.ts";
import { ClassMenu, labelsOf } from "./ClassMenu.tsx";
import { inShort, isDay, whenOf, YEARS } from "./days.ts";
import { DeleteQuestion } from "./DeleteQuestion.tsx";
import { Dialog, Wrong } from "./Dialog.tsx";
import { ListMenu } from "./ListMenu.tsx";
import { Option } from "./ModelMenu.tsx";
import { useReading } from "./useAction.ts";

/** Characters. The app refuses more, see `src-tauri/src/calendar/todos.rs`. */
const MAX_TEXT = 200;

/** Until when it has to be done. */
type Until = "never" | "day" | "lesson";
const UNTIL: Record<Until, string> = {
  never: "Kein Tag",
  day: "An einem Tag",
  lesson: "Zu einer Stunde",
};

const untilOf = (due: Due | null): Until =>
  due === null ? "never" : due.lesson === null ? "day" : "lesson";

/** Something to do that the teacher enters or changes. */
export function TodoForm(
  { isNew, details, today, classes, problem, busy, onSave, onDelete, onAbout, onClose }: {
    isNew: boolean;
    /** What it begins with. */
    details: TodoDetails;
    today: string;
    classes: Class[];
    /** Why the app has not stored or deleted it. */
    problem: string | null;
    busy: boolean;
    onSave: (details: TodoDetails) => void;
    onDelete: () => void;
    /** Begins a chat about it. */
    onAbout: () => void;
    onClose: () => void;
  },
) {
  const [draft, setDraft] = useState(details);
  const [until, setUntil] = useState(() => untilOf(details.due));
  /** The last day that was there, for the way back from another choice. */
  const [lastDay, setLastDay] = useState(details.due?.day ?? today);
  const [wrong, setWrong] = useState<string | null>(null);
  const [deleting, setDeleting] = useState(false);
  const group = useId();
  const { class: classId, due } = draft;

  const change = (changed: Partial<TodoDetails>) => {
    setWrong(null);
    if (changed.due) setLastDay(changed.due.day);
    setDraft((now) => ({ ...now, ...changed }));
  };
  const choose = (next: Until) => {
    setUntil(next);
    change({ due: next === "day" ? { day: lastDay, lesson: null } : null });
  };
  const hasLessons = classes.some((one) => one.id === classId && !isArea(one));
  const save = (event: FormEvent) => {
    event.preventDefault();
    const reason = draft.text.trim() === ""
      ? "Schreib, was zu erledigen ist."
      : until === "day" && !isDay(due?.day ?? "")
      ? "Wähle den Tag."
      : until === "lesson" && due === null
      ? "Wähle die Stunde."
      : null;
    setWrong(reason);
    if (reason === null) onSave(draft);
  };
  const isStored = JSON.stringify(draft) === JSON.stringify(details);
  return (
    <Dialog title={isNew ? "Was ist zu erledigen?" : "Zu erledigen"} onClose={onClose}>
      <form onSubmit={save} className="todo-form">
        <label>
          In einer Zeile
          <input
            value={draft.text}
            placeholder="Arbeitsblätter kopieren"
            maxLength={MAX_TEXT}
            autoFocus
            onChange={(event) => change({ text: event.target.value })}
          />
        </label>
        <ClassMenu
          label={labelsOf(classes).label}
          classes={classes}
          classId={classId}
          none="Ohne Klasse"
          canBeNone
          onChoose={(chosen) => {
            if (chosen === classId) return;
            // It was a lesson of the other class. Its day still says until when.
            const day = until === "lesson" ? due?.day : null;
            if (until === "lesson") setUntil(day ? "day" : "never");
            change({ class: chosen, ...(day && { due: { day, lesson: null } }) });
          }}
        />
        <div className="options">
          <fieldset>
            <legend>Bis wann?</legend>
            {(Object.keys(UNTIL) as Until[]).filter((one) => one !== "lesson" || hasLessons)
              .map((one) => (
                <Option
                  key={one}
                  group={group}
                  name={UNTIL[one]}
                  isChosen={one === until}
                  onChoose={() => choose(one)}
                />
              ))}
          </fieldset>
        </div>
        {until === "day" && (
          <label>
            Tag
            <input
              type="date"
              {...YEARS}
              value={due?.day ?? ""}
              onChange={(event) => change({ due: { day: event.target.value, lesson: null } })}
            />
          </label>
        )}
        {until === "lesson" && classId !== null && (
          <LessonMenu
            key={classId}
            classId={classId}
            due={due}
            onChoose={(due) => change({ due })}
          />
        )}
        {!isNew && (
          <label className="finished">
            <input
              type="checkbox"
              checked={draft.done !== null}
              onChange={({ target }) =>
                change({ done: target.checked ? details.done ?? today : null })}
            />
            Erledigt
          </label>
        )}
        <Wrong message={wrong ?? problem} />
        {deleting
          ? (
            <DeleteQuestion
              name="Löschen"
              busy={busy}
              onDelete={onDelete}
              onKeep={() => setDeleting(false)}
            >
              Soll das aus der Liste verschwinden?
            </DeleteQuestion>
          )
          : (
            <div className="actions">
              <button type="submit" className="primary" disabled={busy}>
                <Check />Speichern
              </button>
              <button type="button" onClick={onClose}>Abbrechen</button>
              {!isNew && (
                <>
                  <button type="button" onClick={onAbout} disabled={busy || !isStored}>
                    <MessageSquarePlus />Chat dazu beginnen
                  </button>
                  <button type="button" onClick={() => setDeleting(true)} disabled={busy}>
                    <Trash2 />Löschen …
                  </button>
                </>
              )}
            </div>
          )}
      </form>
    </Dialog>
  );
}

const keyOf = (part: Part) => JSON.stringify(part);

/** The next lessons of the class. The chosen one is there in any case, also when it is not in the timetable any more. */
function LessonMenu({ classId, due, onChoose }: {
  classId: number;
  due: Due | null;
  onChoose: (due: Due) => void;
}) {
  const question = useCallback(() => commands.readLessonsAhead(classId), [classId]);
  const { answer, problem, renew } = useReading(question);
  useEffect(() => void renew(), [renew]);
  const lessons = answer ?? [];
  const chosen = due?.lesson ?? null;
  /** Any part of a double lesson can be the chosen one. */
  const partOf = ({ parts }: Occasion) =>
    parts.find((part) => chosen && keyOf(part) === keyOf(chosen)) ?? parts[0];
  const options = lessons.map((lesson) => ({
    value: keyOf(partOf(lesson)),
    name: whenOf(lesson),
    icon: GraduationCap,
  }));
  if (due && chosen && !options.some(({ value }) => value === keyOf(chosen))) {
    options.unshift({ value: keyOf(chosen), name: inShort(due.day), icon: CalendarOff });
  }
  if (problem) return <Wrong message={problem} />;
  if (answer && options.length === 0) {
    return <p className="hint">Im Kalender steht keine nächste Stunde dieser Klasse.</p>;
  }
  return (
    <ListMenu
      label="Stunde:"
      options={options}
      chosen={chosen && keyOf(chosen)}
      none={{ name: "Stunde wählen", icon: CalendarDays }}
      onChoose={(value) => {
        const lesson = lessons.find((one) => keyOf(partOf(one)) === value);
        if (lesson) onChoose({ day: lesson.first, lesson: partOf(lesson) });
      }}
    />
  );
}
