import { BookOpen, ChevronRight, type LucideIcon, Pencil, Plus, Trash2 } from "lucide-react";
import { type ReactNode, useCallback, useState } from "react";
import { BeginTalk, type TalkProps } from "./BeginTalk.tsx";
import {
  type ChatEntry_Serialize as ChatEntry,
  type ClassKind,
  commands,
  type Note,
  type Place,
  type Section,
} from "./bindings.ts";
import { WORDS } from "./classKind.ts";
import { IconButton } from "./IconButton.tsx";
import { LineEditor } from "./LineEditor.tsx";
import { iconOf, keyOf, titleOf } from "./notePlaces.ts";
import { ask, explain } from "./problems.ts";
import { Remarks } from "./Remarks.tsx";
import { useAction, useChanges, useLatest } from "./useAction.ts";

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
  subject: "Zum Beispiel das Schulbuch. Der Lehrplan hat eine eigene Seite, unter „Lehrplan“.",
  class: "Zum Beispiel wie die Klasse ist und was sie schon gemacht hat. Prüfungstermine gehören " +
    "in den Kalender.",
  series: "Zum Beispiel Ziele und die Stunden bisher.",
};

const HINTS_IN_AREA: Partial<typeof HINTS> = {
  class:
    "Zum Beispiel was zu dieser Aufgabe gehört, mit wem du arbeitest und was jedes Jahr wiederkommt. " +
    "Termine gehören in den Kalender.",
  series: "Zum Beispiel das Ziel und was schon erledigt ist.",
};

type Series = Extract<Place, { kind: "series" }>;

/** A class with its Unterrichtssequenzen or an area with its projects, in the order of the bar. */
type OfClass = { id: number; own: Section | null; series: (Section & { place: Series })[] };

function byClass(sections: Section[], classNames: Map<number, string>): OfClass[] {
  const all = new Map<number, OfClass>();
  for (const { place, notes } of sections) {
    if (!("class" in place)) continue;
    const known = all.get(place.class) ?? { id: place.class, own: null, series: [] };
    all.set(place.class, known);
    if (place.kind === "class") known.own = { place, notes };
    else known.series.push({ place, notes });
  }
  const order = [...classNames.keys()];
  // One that was just removed, while the teacher writes there, comes last.
  const rank = ({ id }: OfClass) => order.includes(id) ? order.indexOf(id) : order.length;
  return [...all.values()].sort((a, b) => rank(a) - rank(b));
}

/** How much is in a row, so that a closed one says it as well. */
function amount(lines: number, series = 0, kind: ClassKind = "class"): string {
  const { one, many } = WORDS[kind].part;
  const parts = [
    lines > 0 && (lines === 1 ? "1 Zeile" : `${lines} Zeilen`),
    series > 0 && (series === 1 ? `1 ${one}` : `${series} ${many}`),
  ];
  return parts.filter((part) => part !== false).join(", ") || "noch leer";
}

/** The name of a part, and what can be done with all of it. */
function Head({ icon: Icon, name, children }: {
  icon: LucideIcon;
  name: string;
  children?: ReactNode;
}) {
  return (
    <div className="notes-head">
      <h3>
        <Icon />
        <span>{name}</span>
      </h3>
      {children}
    </div>
  );
}

/** A subject or a class in the settings. Once it is there, only the teacher opens and closes it. */
function Row({ name, amount, isWriting, startsOpen, children }: {
  name: string;
  amount: string;
  /** The teacher writes a line in it. Said also when it is closed, because no other line can be changed meanwhile. */
  isWriting: boolean;
  startsOpen: boolean;
  children: ReactNode;
}) {
  const [isOpen, setIsOpen] = useState(startsOpen);
  return (
    <details open={isOpen} onToggle={({ currentTarget }) => setIsOpen(currentTarget.open)}>
      <summary>
        <ChevronRight />
        <strong>{name}</strong>
        <span>{isWriting ? "Du schreibst hier gerade" : amount}</span>
      </summary>
      <div>{children}</div>
    </details>
  );
}

/** What the agent remembers: for one class everything that its chats know, or all there is. */
export function Notes({ classId, classNames, areas, chats, talk }: {
  classId: number | null;
  classNames: Map<number, string>;
  /** Which of them are areas. */
  areas: ReadonlySet<number>;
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

  const begin = useLatest();
  const renew = useCallback(async () => {
    const isLast = begin();
    const result = await ask(commands.readNotes(classId), explain);
    if (!isLast()) return;
    if ("message" in result) return setListProblem(result.message);
    setListProblem(null);
    setSections(result.data);
  }, [classId, begin]);

  const change = useChanges(action, renew, chats);

  const message = problem ?? listProblem;
  if (!sections) return message && <p role="alert">{message}</p>;

  const nameOf = (id: number) => classNames.get(id) ?? "Klasse";
  const kindOf = (id: number | null): ClassKind => id !== null && areas.has(id) ? "area" : "class";
  const kindAt = (place: Place) => kindOf("class" in place ? place.class : null);
  /** Of the class on this page. */
  const kind = kindOf(classId);
  const title = (place: Place) => {
    const nameOfClass = "class" in place ? nameOf(place.class) : "";
    const own = titleOf(place, nameOfClass, kindAt(place));
    return classId === null && place.kind === "series" ? `${nameOfClass}: ${own}` : own;
  };

  const write = ({ place, replaces, text }: Draft) =>
    change(() => commands.writeNote(place, replaces, text), () => setDraft(null));
  const editor = draft && (
    <LineEditor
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
  const subjectEditor = classId !== null && kind === "class" && (subject !== null || !hasSubject) &&
    (
      <LineEditor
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
  const isDraftIn = (section: Section) => place === keyOf(section.place);

  /** The lines of one place, and where the teacher adds one. */
  const linesOf = (section: Section) => {
    const isDraftHere = isDraftIn(section);
    const isChange = (note: Note) => isDraftHere && draft?.replaces === note.id;
    return (
      <>
        {section.notes.length === 0 && (
          <p className="hint">
            {(kindAt(section.place) === "area" && HINTS_IN_AREA[section.place.kind]) ||
              HINTS[section.place.kind]}
          </p>
        )}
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
      </>
    );
  };

  const sectionOf = (section: Section) => {
    const isSubject = section.place.kind === "subject";
    return (
      <section key={keyOf(section.place)} aria-label={title(section.place)}>
        <Head icon={iconOf(section.place, kindAt(section.place))} name={title(section.place)}>
          {classId !== null && isSubject && subject === null && (
            <button
              type="button"
              onClick={() => setSubject("")}
            >
              Anderes Fach
            </button>
          )}
        </Head>
        {isSubject && subjectEditor}
        {linesOf(section)}
      </section>
    );
  };

  const subjects = shown.flatMap((section) =>
    section.place.kind === "subject" ? [{ name: section.place.name, section }] : []
  );
  const all = byClass(shown, classNames);
  /** The classes or the areas in the settings. */
  const allOf = (kind: ClassKind) => {
    const { all: name, icon } = WORDS[kind];
    const rows = all.filter(({ id }) => kindOf(id) === kind);
    return rows.length > 0 && (
      <section aria-label={name}>
        <Head icon={icon} name={name} />
        {rows.map(({ id, own, series }) => (
          <Row
            key={id}
            name={nameOf(id)}
            amount={amount(own?.notes.length ?? 0, series.length, kind)}
            isWriting={[own, ...series].some((one) => one !== null && isDraftIn(one))}
            startsOpen={rows.length === 1}
          >
            {own && linesOf(own)}
            {series.map((section) => (
              <section key={section.place.name} aria-label={title(section.place)}>
                <h4>{titleOf(section.place, nameOf(id), kind)}</h4>
                {linesOf(section)}
              </section>
            ))}
          </Row>
        ))}
      </section>
    );
  };
  return (
    <div className="notes">
      {/* In the settings, the heading of the point stands above it. */}
      {classId !== null && <h2>Was sich der Agent merkt</h2>}
      <p>
        {classId === null
          ? areas.size > 0
            ? "Jeder Chat kennt, was hier über dich steht, und dazu seine Klasse mit ihrem Fach oder seinen Bereich."
            : "Jeder Chat kennt, was hier über dich, seine Klasse und ihr Fach steht."
          : `Das weiß der Agent in jedem Chat ${WORDS[kind].ofThis}.`}{" "}
        Er hält es selbst aktuell. Du kannst jede Zeile ändern oder löschen. Zeilen von dir ändert
        er nicht, und was du löschst, merkt er sich nicht wieder.
      </p>
      {message && <p role="alert">{message}</p>}
      {talk && (
        <section aria-label="Kennenlernen">
          <p>
            {classId === null
              ? "Du musst das nicht selbst ausfüllen: Der Agent kann dir ein paar kurze Fragen stellen."
              : "Du musst das nicht selbst ausfüllen: Der Agent kann dir ein paar kurze Fragen " +
                (kind === "area" ? "zu diesem Bereich stellen." : "zu dieser Klasse stellen.")}{" "}
            Am Ende zeigt er dir, was er sich merken möchte.
          </p>
          <BeginTalk classId={classId} kind={kind} {...talk} />
        </section>
      )}
      {classId !== null ? shown.map(sectionOf) : (
        <>
          {shown.filter(({ place }) => place.kind === "teacher").map(sectionOf)}
          {subjects.length > 0 && (
            <section aria-label="Fächer">
              <Head icon={BookOpen} name="Fächer" />
              {subjects.map(({ name, section }) => (
                <Row
                  key={name}
                  name={name}
                  amount={amount(section.notes.length)}
                  isWriting={isDraftIn(section)}
                  startsOpen={subjects.length === 1}
                >
                  {linesOf(section)}
                </Row>
              ))}
            </section>
          )}
          {allOf("class")}
          {allOf("area")}
        </>
      )}
      {!hasSubject && subjectEditor}
      {classId !== null && kind === "class" && <Remarks classId={classId} />}
    </div>
  );
}
