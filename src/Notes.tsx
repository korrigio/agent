import { Check, Pencil, Plus, Trash2 } from "lucide-react";
import { type FormEvent, useCallback, useState } from "react";
import { BeginTalk, type TalkProps } from "./BeginTalk.tsx";
import {
  type ChatEntry_Serialize as ChatEntry,
  commands,
  type Note,
  type Place,
  type Section,
} from "./bindings.ts";
import { IconButton } from "./IconButton.tsx";
import { ICONS, keyOf, titleOf } from "./notePlaces.ts";
import { ask, explain } from "./problems.ts";
import { useAction, useChanges } from "./useAction.ts";

/** The app cuts off a longer line and refuses more of them, see `src-tauri/src/agent/notes.rs`. */
const MAX_TEXT = 200;
const MAX_NOTES = 15;
/** Longer is no name for a subject, see `MAX_NAME` in `src-tauri/src/agent/store.rs`. */
const MAX_NAME = 60;

/** A line that the teacher is writing. */
type Draft = {
  place: Place;
  /** The line that it changes. */
  replaces: number | null;
  text: string;
};

const HINTS: Record<Place["kind"], string> = {
  teacher: "Zum Beispiel Schulart, Bundesland und wie du gern unterrichtest.",
  subject: "Zum Beispiel Lehrplan und Schulbuch.",
  class: "Zum Beispiel wie die Klasse ist und was sie schon gemacht hat. Prüfungstermine gehören " +
    "in den Kalender.",
  series: "Zum Beispiel Ziele und die Stunden bisher.",
};

/** What the agent remembers: for one class everything that its chats know, or all there is. */
export function Notes({ classId, classNames, chats, talk }: {
  classId: number | null;
  classNames: Map<number, string>;
  /** A new list can mean that the agent has remembered something. */
  chats: ChatEntry[] | null;
  /** Nothing without a connected AI. */
  talk: TalkProps | null;
}) {
  const [sections, setSections] = useState<Section[] | null>(null);
  const [draft, setDraft] = useState<Draft | null>(null);
  /** The name of the subject while the teacher writes it. */
  const [subject, setSubject] = useState<string | null>(null);
  /** Why the lines may be out of date. */
  const [listProblem, setListProblem] = useState<string | null>(null);

  const action = useAction();
  const { busy, problem } = action;

  const renew = useCallback(async () => {
    const result = await ask(commands.readNotes(classId), explain);
    if ("message" in result) return setListProblem(result.message);
    setListProblem(null);
    setSections(result.data);
  }, [classId]);

  const change = useChanges(action, renew, chats);

  const message = problem ?? listProblem;
  if (!sections) return message && <p role="alert">{message}</p>;

  const title = (place: Place) => {
    const nameOfClass = ("class" in place && classNames.get(place.class)) || "Klasse";
    const own = titleOf(place, nameOfClass);
    return classId === null && place.kind === "series" ? `${nameOfClass}: ${own}` : own;
  };

  const write = ({ place, replaces, text }: Draft) =>
    change(() => commands.writeNote(place, replaces, text), () => setDraft(null));
  const editor = draft && (
    <Editor
      label={draft.replaces === null ? "Neue Zeile" : "Zeile ändern"}
      text={draft.text}
      maxLength={MAX_TEXT}
      busy={busy}
      onChange={(text) => setDraft({ ...draft, text })}
      onSave={() => write(draft)}
      onCancel={() => setDraft(null)}
    />
  );
  const hasSubject = sections.some(({ place }) => place.kind === "subject");
  const subjectEditor = classId !== null && (subject !== null || !hasSubject) && (
    <Editor
      label="Welches Fach hat die Klasse?"
      text={subject ?? ""}
      maxLength={MAX_NAME}
      busy={busy}
      onChange={setSubject}
      onSave={() =>
        change(() => commands.setSubject(classId, subject ?? ""), () => setSubject(null))}
      onCancel={hasSubject ? () => setSubject(null) : null}
    />
  );

  // The agent can have deleted what the teacher is just changing. Their text stays all the same.
  const place = draft && keyOf(draft.place);
  const isShown = !draft || sections.some((section) => keyOf(section.place) === place);
  const shown = isShown ? sections : [...sections, { place: draft.place, notes: [] }];
  return (
    <div className="notes">
      {/* In the settings, the heading of the point stands above it. */}
      {classId !== null && <h2>Was sich der Agent merkt</h2>}
      <p>
        {classId === null
          ? "Jeder Chat kennt, was hier über dich, seine Klasse und ihr Fach steht."
          : "Das weiß der Agent in jedem Chat dieser Klasse."}{" "}
        Er hält es selbst aktuell. Du kannst jede Zeile ändern oder löschen. Zeilen von dir ändert
        er nicht, und was du löschst, merkt er sich nicht wieder.
      </p>
      {message && <p role="alert">{message}</p>}
      {talk && (
        <section aria-label="Kennenlernen">
          <p>
            {classId === null
              ? "Du musst das nicht selbst ausfüllen: Der Agent kann dir ein paar kurze Fragen stellen."
              : "Du musst das nicht selbst ausfüllen: Der Agent kann dir ein paar kurze Fragen zu dieser Klasse stellen."}
            {" "}
            Am Ende zeigt er dir, was er sich merken möchte.
          </p>
          <BeginTalk classId={classId} {...talk} />
        </section>
      )}
      {shown.map((section) => {
        const here = keyOf(section.place);
        const isDraftHere = place === here;
        const isChange = (note: Note) => isDraftHere && draft?.replaces === note.id;
        const Icon = ICONS[section.place.kind];
        const isSubject = section.place.kind === "subject";
        return (
          <section key={here} aria-label={title(section.place)}>
            <div className="notes-head">
              <h3>
                <Icon />
                <span>{title(section.place)}</span>
              </h3>
              {classId !== null && isSubject && subject === null && (
                <button
                  type="button"
                  onClick={() => setSubject("")}
                >
                  Anderes Fach
                </button>
              )}
            </div>
            {isSubject && subjectEditor}
            {section.notes.length === 0 && <p className="hint">{HINTS[section.place.kind]}</p>}
            <ul>
              {section.notes.map((note) => (
                <li key={note.id}>
                  {isChange(note) ? editor : (
                    <>
                      <span>
                        {note.text} {note.byTeacher && <small>von dir</small>}
                      </span>
                      <IconButton
                        icon={Pencil}
                        name="Ändern"
                        label={`Ändern: ${note.text}`}
                        disabled={busy || draft !== null}
                        onClick={() =>
                          setDraft({ place: section.place, replaces: note.id, text: note.text })}
                      />
                      <IconButton
                        icon={Trash2}
                        name="Löschen"
                        label={`Löschen: ${note.text}`}
                        disabled={busy}
                        onClick={() => change(() => commands.deleteNote(note.id))}
                      />
                    </>
                  )}
                </li>
              ))}
            </ul>
            {isDraftHere && !section.notes.some(isChange) && editor}
            {!isDraftHere && (section.notes.length < MAX_NOTES
              ? (
                <button
                  type="button"
                  aria-label={`Zeile ergänzen: ${title(section.place)}`}
                  disabled={busy || draft !== null}
                  onClick={() => setDraft({ place: section.place, replaces: null, text: "" })}
                >
                  <Plus />Zeile ergänzen
                </button>
              )
              : <p className="hint">Hier ist kein Platz mehr für eine neue Zeile.</p>)}
          </section>
        );
      })}
      {!hasSubject && subjectEditor}
    </div>
  );
}

/** One line that the teacher writes. */
function Editor({ label, text, maxLength, busy, onChange, onSave, onCancel }: {
  label: string;
  text: string;
  maxLength: number;
  busy: boolean;
  onChange: (text: string) => void;
  onSave: () => void;
  /** Nothing if there is nothing to go back to. */
  onCancel: (() => void) | null;
}) {
  const save = (event: FormEvent) => {
    event.preventDefault();
    onSave();
  };
  return (
    <form onSubmit={save}>
      <label>
        {label}
        <input
          value={text}
          maxLength={maxLength}
          autoFocus={onCancel !== null}
          onChange={(event) => onChange(event.target.value)}
        />
      </label>
      <button type="submit" className="primary" disabled={busy || text.trim() === ""}>
        <Check />Speichern
      </button>
      {onCancel && <button type="button" onClick={onCancel}>Abbrechen</button>}
    </form>
  );
}
