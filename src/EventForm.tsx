import { Check, Trash2 } from "lucide-react";
import { type FormEvent, useId, useState } from "react";
import type {
  ChatEntry_Serialize as ChatEntry,
  Class_Serialize as Class,
  EventDetails_Serialize as EventDetails,
  EventKind,
} from "./bindings.ts";
import { isArea } from "./classKind.ts";
import { ClassMenu, labelsOf } from "./ClassMenu.tsx";
import { isDay, plusDays, YEARS } from "./days.ts";
import { DeleteQuestion } from "./DeleteQuestion.tsx";
import { Dialog, Wrong } from "./Dialog.tsx";
import { Option } from "./ModelMenu.tsx";
import type { Ways } from "./Prepared.tsx";
import { PreparationOf, useSituation } from "./Situation.tsx";

/** The app refuses longer ones, and dates of more days, see `src-tauri/src/calendar/mod.rs`. */
const MAX_TITLE = 100;
const MAX_NOTE = 500;
const MAX_DAYS = 366;

const KINDS: Record<EventKind, string> = {
  exam: "Prüfung",
  other: "Anderer Termin",
  noLessons: "Kein Unterricht",
};

const isInArea = (details: EventDetails, classes: Class[]) =>
  classes.some((one) => one.id === details.class && isArea(one));
/** An area has no exams and no lessons, so its dates have only one kind. The app refuses the others. */
const fitting = (details: EventDetails, classes: Class[]): EventDetails =>
  isInArea(details, classes) ? { ...details, kind: "other" } : details;

/** What the teacher has to correct, or nothing. */
function wrongWith({ title, first, last, begins, ends }: EventDetails): string | null {
  if (title.trim() === "") return "Gib dem Termin einen Titel.";
  if (!isDay(first)) return "Wähle den Tag des Termins.";
  if (!isDay(last)) return "Der letzte Tag ist kein Datum.";
  if (last < first) return "Der letzte Tag liegt vor dem ersten.";
  if (last >= plusDays(first, MAX_DAYS)) return "Ein Termin dauert höchstens ein Jahr.";
  if (ends !== null && begins === null) return "Gib auch an, wann der Termin beginnt.";
  if (ends !== null && begins !== null && first === last && ends <= begins) {
    return "Das Ende muss nach dem Beginn liegen.";
  }
  return null;
}

/** A date that the teacher enters or changes, over the page of the calendar. */
export function EventForm(
  {
    id,
    details,
    chats,
    news,
    classes,
    problem,
    busy,
    onChanged,
    onSave,
    onDelete,
    onClose,
    ...ways
  }: {
    /** Nothing for a new date. */
    id: number | null;
    /** What it begins with. */
    details: EventDetails;
    chats: ChatEntry[];
    /** Another one means that something about an exam can be different. */
    news: unknown;
    classes: Class[];
    /** Why the app has not stored or deleted it. */
    problem: string | null;
    busy: boolean;
    /** Something was changed that the calendar shows too. */
    onChanged: () => void;
    onSave: (details: EventDetails) => void;
    /** Nothing for a new date. */
    onDelete: (() => void) | null;
    onClose: () => void;
  } & Ways,
) {
  const isPrepared = id !== null && details.kind === "exam" && details.class !== null;
  const { situation, problem: situationProblem, ...changing } = useSituation({
    part: isPrepared ? { kind: "date", id } : null,
    day: details.first,
    news,
    onChanged,
  });
  const [draft, setDraft] = useState(() => fitting(details, classes));
  /** The field for the last day is empty as long as it is only one. */
  const [last, setLast] = useState(details.last === details.first ? "" : details.last);
  const [wrong, setWrong] = useState<string | null>(null);
  const [deleting, setDeleting] = useState(false);
  const kinds = useId();

  const change = (changed: Partial<EventDetails>) => {
    setWrong(null);
    setDraft((now) => fitting({ ...now, ...changed }, classes));
  };
  const save = (event: FormEvent) => {
    event.preventDefault();
    const complete = { ...draft, last: last || draft.first };
    const reason = wrongWith(complete);
    setWrong(reason);
    if (reason === null) onSave(complete);
  };
  const message = wrong ?? problem;
  const hasKinds = !isInArea(draft, classes);
  const isStored = JSON.stringify({ ...draft, last: last || draft.first }) ===
    JSON.stringify(details);
  return (
    <Dialog title={onDelete ? "Termin ändern" : "Neuer Termin"} onClose={onClose}>
      {isPrepared && (
        <div className="about-lesson">
          <Wrong message={situationProblem} />
          {situation && (
            <PreparationOf
              situation={situation}
              chats={chats}
              hasUnsaved={!isStored}
              {...changing}
              {...ways}
            />
          )}
        </div>
      )}
      <form onSubmit={save}>
        <label>
          Titel
          <input
            value={draft.title}
            placeholder={hasKinds ? "Schulaufgabe Globus" : "Infoabend zur Kurswahl"}
            maxLength={MAX_TITLE}
            autoFocus
            onChange={(event) => change({ title: event.target.value })}
          />
        </label>
        {hasKinds && (
          <div className="options">
            <fieldset>
              <legend>Art</legend>
              {(Object.keys(KINDS) as EventKind[]).map((kind) => (
                <Option
                  key={kind}
                  group={kinds}
                  name={KINDS[kind]}
                  isChosen={kind === draft.kind}
                  onChoose={() => change({ kind })}
                />
              ))}
            </fieldset>
          </div>
        )}
        <ClassMenu
          label={labelsOf(classes).label}
          classes={classes}
          classId={draft.class}
          none="Ohne Klasse"
          canBeNone
          onChoose={(chosen) => change({ class: chosen })}
        />
        {draft.kind === "noLessons" && (
          <small>
            In dieser Zeit fallen die Stunden{" "}
            {draft.class === null ? "aller Klassen" : "der Klasse"}{" "}
            aus, die du selbst eingetragen hast. Stunden aus einem Stundenplan-Programm bleiben, wie
            sie dort stehen.
          </small>
        )}
        {draft.class === null && (
          <small>Einen Termin ohne Klasse kennt der Agent nur in einem Chat ohne Klasse.</small>
        )}
        <div className="fields">
          <label>
            Tag
            <input
              type="date"
              {...YEARS}
              value={draft.first}
              onChange={(event) => change({ first: event.target.value })}
            />
          </label>
          <label>
            Bis, bei mehreren Tagen
            <input
              type="date"
              {...YEARS}
              value={last}
              onChange={(event) => {
                setWrong(null);
                setLast(event.target.value);
              }}
            />
          </label>
          <label>
            Beginn, wenn du magst
            <input
              type="time"
              value={draft.begins ?? ""}
              onChange={(event) => change({ begins: event.target.value || null })}
            />
          </label>
          <label>
            Ende, wenn du magst
            <input
              type="time"
              value={draft.ends ?? ""}
              onChange={(event) => change({ ends: event.target.value || null })}
            />
          </label>
        </div>
        <label>
          Notiz
          <textarea
            value={draft.note}
            placeholder={hasKinds ? "Zum Beispiel die Themen der Prüfung" : "Zum Beispiel der Raum"}
            maxLength={MAX_NOTE}
            rows={3}
            onChange={(event) => change({ note: event.target.value })}
          />
        </label>
        <Wrong message={message} />
        {deleting && onDelete
          ? (
            <DeleteQuestion
              name="Termin löschen"
              busy={busy}
              onDelete={onDelete}
              onKeep={() => setDeleting(false)}
            >
              Soll dieser Termin aus dem Kalender verschwinden?
            </DeleteQuestion>
          )
          : (
            <div className="actions">
              <button type="submit" className="primary" disabled={busy}>
                <Check />Speichern
              </button>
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
