import { Check, Trash2 } from "lucide-react";
import { type FormEvent, useState } from "react";
import type { SequenceDetails } from "./bindings.ts";
import { Dialog, Wrong } from "./Dialog.tsx";
import { useUnfinished } from "./useUnfinished.ts";

/** The app refuses more, see `src-tauri/src/calendar/year.rs`. */
export const MAX_SEQUENCES = 40;
const MAX_LESSONS = 200;
const MAX_TITLE = 100;
const MAX_SECTION = 200;
const MAX_NOTE = 300;

/** A whole number of lessons that a sequence can have, or nothing. */
export function lessonsFrom(text: string): number | null {
  const count = /^\d{1,3}$/.test(text.trim()) ? Number(text) : 0;
  return count >= 1 && count <= MAX_LESSONS ? count : null;
}

/** A teaching sequence in the plan of a school year, a new one or one that is there. */
export function SequenceForm({ details, busy, problem, onSave, onDelete, onClose }: {
  /** Nothing for a new one. */
  details: SequenceDetails | null;
  busy: boolean;
  problem: string | null;
  onSave: (details: SequenceDetails) => void;
  onDelete: () => void;
  onClose: () => void;
}) {
  const [title, setTitle] = useState(details?.title ?? "");
  const [lessons, setLessons] = useState(details ? `${details.lessons}` : "");
  const [section, setSection] = useState(details?.section ?? "");
  const [note, setNote] = useState(details?.note ?? "");
  const [wrong, setWrong] = useState<string | null>(null);
  useUnfinished(true);
  const save = (event: FormEvent) => {
    event.preventDefault();
    const count = lessonsFrom(lessons);
    const reason = title.trim() === ""
      ? "Schreib, worum es in der Unterrichtssequenz geht."
      : count === null
      ? `Schreib eine Zahl von 1 bis ${MAX_LESSONS} für die Stunden.`
      : null;
    setWrong(reason);
    if (reason === null) onSave({ title, lessons: count!, section, note });
  };
  return (
    <Dialog
      title={details ? "Unterrichtssequenz ändern" : "Neue Unterrichtssequenz"}
      onClose={onClose}
    >
      <form onSubmit={save}>
        <label>
          Titel
          <input
            value={title}
            maxLength={MAX_TITLE}
            placeholder="Zum Beispiel Klimazonen"
            autoFocus
            onChange={(event) => setTitle(event.target.value)}
          />
        </label>
        <label>
          Stunden
          <input
            value={lessons}
            inputMode="numeric"
            maxLength={3}
            onChange={(event) => setLessons(event.target.value)}
          />
        </label>
        <label>
          Stelle im Lehrplan
          <input
            value={section}
            maxLength={MAX_SECTION}
            placeholder="Kann leer bleiben"
            onChange={(event) => setSection(event.target.value)}
          />
        </label>
        <label>
          Notiz
          <input
            value={note}
            maxLength={MAX_NOTE}
            placeholder="Kann leer bleiben"
            onChange={(event) => setNote(event.target.value)}
          />
        </label>
        <Wrong message={wrong ?? problem} />
        <div className="actions">
          <button type="submit" className="primary" disabled={busy}>
            <Check />Speichern
          </button>
          <button type="button" onClick={onClose}>Abbrechen</button>
          {details && (
            <button
              type="button"
              className="danger"
              disabled={busy}
              onClick={() => {
                setWrong(null);
                onDelete();
              }}
            >
              <Trash2 />Löschen
            </button>
          )}
        </div>
      </form>
    </Dialog>
  );
}
