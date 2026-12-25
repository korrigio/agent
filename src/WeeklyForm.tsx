import { CalendarDays, Check, CopyPlus, Trash2 } from "lucide-react";
import { useId, useState } from "react";
import type {
  Class_Serialize as Class,
  Letter,
  WeeklyDetails_Serialize as WeeklyDetails,
  WeeklyLesson_Serialize as WeeklyLesson,
  Weeks,
} from "./bindings.ts";
import { ClassMenu } from "./ClassMenu.tsx";
import { inWords, WEEKDAYS } from "./days.ts";
import { Dialog, Wrong } from "./Dialog.tsx";
import { ListMenu } from "./ListMenu.tsx";
import { Option } from "./ModelMenu.tsx";

/** The app refuses a longer room and a higher number, see `src-tauri/src/calendar/timetable.rs`. */
const MAX_ROOM = 40;
const MAX_NUMBER = 15;

const DAYS = WEEKDAYS.map((name, index) => ({ value: index + 1, name, icon: CalendarDays }));
const WEEKS: Record<Weeks, string> = {
  every: "Jede Woche",
  a: "Nur in Woche A",
  b: "Nur in Woche B",
};

/** What the teacher has to correct about the times, or nothing. */
export function wrongWithTimes({ begins, ends }: { begins: string; ends: string }): string | null {
  if (begins === "" || ends === "") return "Gib an, wann die Stunde beginnt und endet.";
  if (ends <= begins) return "Das Ende muss nach dem Beginn liegen.";
  return null;
}

type Times = { begins: string; ends: string; room: string };

/** The fields for when and where a lesson is. */
export function TimesAndRoom({ of, onChange }: {
  of: Times;
  onChange: (changed: Partial<Times>) => void;
}) {
  return (
    <>
      <label>
        Beginn
        <input
          type="time"
          value={of.begins}
          onChange={(event) => onChange({ begins: event.target.value })}
        />
      </label>
      <label>
        Ende
        <input
          type="time"
          value={of.ends}
          onChange={(event) => onChange({ ends: event.target.value })}
        />
      </label>
      <label>
        Raum, wenn du magst
        <input
          value={of.room}
          maxLength={MAX_ROOM}
          onChange={(event) => onChange({ room: event.target.value })}
        />
      </label>
    </>
  );
}

/** When the lesson with this number is, as the teacher has entered it for another day. */
const timesOf = (number: number | null, weekly: WeeklyLesson[]) => {
  const known = weekly.filter(({ details }) => number !== null && details.number === number).at(-1);
  return known && { begins: known.details.begins, ends: known.details.ends };
};

/** A lesson of the normal week that the teacher enters or changes. */
export function WeeklyForm(
  { details, classes, weekly, week, problem, busy, onSave, onDelete, onClose }: {
    /** What it begins with. Without a class the teacher has to choose one. */
    details: Omit<WeeklyDetails, "class"> & { class: number | null };
    classes: Class[];
    /** All lessons that are there, which know the times of their numbers. */
    weekly: WeeklyLesson[];
    /** The shown week with its letter. Nothing if the weeks did not alternate until now. */
    week: { monday: string; letter: Letter } | null;
    problem: string | null;
    busy: boolean;
    /** `onStored` follows when it worked. */
    onSave: (details: WeeklyDetails, onStored: () => void) => void;
    /** Nothing for a new lesson. */
    onDelete: (() => void) | null;
    onClose: () => void;
  },
) {
  const [draft, setDraft] = useState(details);
  const [wrong, setWrong] = useState<string | null>(null);
  const [deleting, setDeleting] = useState(false);
  /** The lesson before was stored, and nothing was entered for the next one yet. */
  const [isStored, setIsStored] = useState(false);
  const group = useId();
  const change = (changed: Partial<typeof draft>) => {
    setWrong(null);
    setIsStored(false);
    setDraft((now) => ({ ...now, ...changed }));
  };
  const save = (onStored: () => void) => {
    const { class: of, ...rest } = draft;
    const { number } = draft;
    const isNumber = number === null ||
      (Number.isInteger(number) && number >= 1 && number <= MAX_NUMBER);
    const reason = of === null
      ? "Wähle die Klasse."
      : isNumber
      ? wrongWithTimes(draft)
      : `Die Nummer der Stunde liegt zwischen 1 und ${MAX_NUMBER}.`;
    setWrong(reason);
    if (of !== null && reason === null) onSave({ ...rest, class: of }, onStored);
  };
  /** The next lesson of the same class on another day or right after this one. */
  const next = () => {
    const number = draft.number === null || draft.number === MAX_NUMBER ? null : draft.number + 1;
    setDraft({ ...draft, number, ...timesOf(number, weekly) ?? { begins: "", ends: "" } });
    setIsStored(true);
  };
  const isNew = onDelete === null;
  return (
    <Dialog title={isNew ? "Neue Stunde" : "Stunde im Stundenplan ändern"} onClose={onClose}>
      <form
        onSubmit={(event) => {
          event.preventDefault();
          save(onClose);
        }}
      >
        {!isNew && <p>Die Änderung gilt für jede Woche.</p>}
        <ClassMenu
          label="Klasse:"
          classes={classes}
          classId={draft.class}
          none="Klasse wählen"
          onChoose={(chosen) => change({ class: chosen })}
        />
        <ListMenu
          label="Wochentag:"
          options={DAYS}
          chosen={draft.weekday}
          none={DAYS[0]}
          onChoose={(weekday) => change({ weekday })}
        />
        <div className="fields">
          <label>
            Welche Stunde, wenn du magst
            <input
              type="number"
              min={1}
              max={MAX_NUMBER}
              value={draft.number ?? ""}
              placeholder="3"
              onChange={(event) => {
                const number = Number(event.target.value) || null;
                change({ number, ...timesOf(number, weekly) });
              }}
            />
          </label>
          <TimesAndRoom of={draft} onChange={change} />
        </div>
        {draft.number !== null && (
          <small>Die App merkt sich, wann die {draft.number}. Stunde ist.</small>
        )}
        <div className="options">
          <fieldset>
            <legend>Wochen</legend>
            {(Object.keys(WEEKS) as Weeks[]).map((weeks) => (
              <Option
                key={weeks}
                group={group}
                name={WEEKS[weeks]}
                isChosen={weeks === draft.weeks}
                onChoose={() => change({ weeks })}
              />
            ))}
          </fieldset>
          {draft.weeks !== "every" && (
            <small>
              {week === null
                ? "Die Woche von heute wird dann Woche A. Das kannst du in der Wochenansicht tauschen."
                : `Die Woche ab dem ${
                  inWords(week.monday)
                } ist Woche ${week.letter.toUpperCase()}.`}
            </small>
          )}
        </div>
        <Wrong message={wrong ?? problem} />
        {isStored && !wrong && !problem && (
          <p role="status">Eingetragen. Jetzt kommt die nächste Stunde.</p>
        )}
        {deleting && onDelete
          ? (
            <div role="alert">
              <p>Soll diese Stunde aus jeder Woche verschwinden, auch aus den vergangenen?</p>
              <div className="actions">
                <button type="button" className="danger" onClick={onDelete} disabled={busy}>
                  <Trash2 />Stunde löschen
                </button>
                <button type="button" onClick={() => setDeleting(false)} autoFocus>Behalten</button>
              </div>
            </div>
          )
          : (
            <div className="actions">
              <button type="submit" className="primary" disabled={busy}>
                <Check />Speichern
              </button>
              {isNew && (
                <button type="button" onClick={() => save(next)} disabled={busy}>
                  <CopyPlus />Speichern und weitere
                </button>
              )}
              <button type="button" onClick={onClose}>Abbrechen</button>
              {onDelete && (
                <button type="button" onClick={() => setDeleting(true)} disabled={busy}>
                  <Trash2 />Löschen …
                </button>
              )}
            </div>
          )}
      </form>
    </Dialog>
  );
}
