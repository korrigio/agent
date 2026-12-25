import { Check, Trash2 } from "lucide-react";
import { type FormEvent, useId, useLayoutEffect, useRef, useState } from "react";
import type {
  Class_Serialize as Class,
  EventDetails_Serialize as EventDetails,
  EventKind,
} from "./bindings.ts";
import { ClassMenu } from "./ClassMenu.tsx";
import { isDay, plusDays } from "./days.ts";
import { Option } from "./ModelMenu.tsx";

/** The app refuses longer ones, and dates of more days, see `src-tauri/src/calendar/mod.rs`. */
const MAX_TITLE = 100;
const MAX_NOTE = 500;
const MAX_DAYS = 366;
/** The years that the app accepts, see `src-tauri/src/calendar/day.rs`. */
const YEARS = { min: "2000-01-01", max: "2099-12-31" };

const KINDS: Record<EventKind, string> = { exam: "Prüfung", other: "Anderer Termin" };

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

/** In a small window it would stand below the edge. */
const bringIntoView = (element: Element | null) => {
  element?.scrollIntoView({ block: "nearest" });
};

/** A date that the teacher enters or changes, over the page of the calendar. */
export function EventForm({ details, classes, problem, busy, onSave, onDelete, onClose }: {
  /** What it begins with. */
  details: EventDetails;
  classes: Class[];
  /** Why the app has not stored or deleted it. */
  problem: string | null;
  busy: boolean;
  onSave: (details: EventDetails) => void;
  /** Nothing for a new date. */
  onDelete: (() => void) | null;
  onClose: () => void;
}) {
  const [draft, setDraft] = useState(details);
  /** The field for the last day is empty as long as it is only one. */
  const [last, setLast] = useState(details.last === details.first ? "" : details.last);
  const [wrong, setWrong] = useState<string | null>(null);
  const [deleting, setDeleting] = useState(false);
  const box = useRef<HTMLDialogElement>(null);
  const heading = useId();
  const kinds = useId();

  // Closing it also gives the keyboard back to where it was before.
  useLayoutEffect(() => {
    const dialog = box.current;
    dialog?.showModal();
    return () => dialog?.close();
  }, []);

  const change = (changed: Partial<EventDetails>) => {
    setWrong(null);
    setDraft((now) => ({ ...now, ...changed }));
  };
  const save = (event: FormEvent) => {
    event.preventDefault();
    const complete = { ...draft, last: last || draft.first };
    const reason = wrongWith(complete);
    setWrong(reason);
    if (reason === null) onSave(complete);
  };
  const message = wrong ?? problem;
  return (
    <dialog
      ref={box}
      className="event-form"
      aria-labelledby={heading}
      onCancel={(event) => {
        // It goes away together with what belongs to it.
        event.preventDefault();
        onClose();
      }}
    >
      <form onSubmit={save}>
        <h2 id={heading}>{onDelete ? "Termin ändern" : "Neuer Termin"}</h2>
        <label>
          Titel
          <input
            value={draft.title}
            placeholder="Schulaufgabe Globus"
            maxLength={MAX_TITLE}
            autoFocus
            onChange={(event) => change({ title: event.target.value })}
          />
        </label>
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
        <ClassMenu
          label="Klasse:"
          classes={classes}
          classId={draft.class}
          none="Ohne Klasse"
          canBeNone
          onChoose={(chosen) => change({ class: chosen })}
        />
        {draft.class === null && <small>Einen Termin ohne Klasse sieht der Agent nicht.</small>}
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
            placeholder="Zum Beispiel die Themen der Prüfung"
            maxLength={MAX_NOTE}
            rows={3}
            onChange={(event) => change({ note: event.target.value })}
          />
        </label>
        {message && <p role="alert" key={message} ref={bringIntoView}>{message}</p>}
        {deleting && onDelete
          ? (
            <div role="alert">
              <p>Soll dieser Termin aus dem Kalender verschwinden?</p>
              <div className="actions">
                <button type="button" className="danger" onClick={onDelete} disabled={busy}>
                  <Trash2 />Termin löschen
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
              <button type="button" onClick={onClose}>Abbrechen</button>
              {onDelete && (
                <button type="button" onClick={() => setDeleting(true)} disabled={busy}>
                  <Trash2 />Löschen …
                </button>
              )}
            </div>
          )}
      </form>
    </dialog>
  );
}
