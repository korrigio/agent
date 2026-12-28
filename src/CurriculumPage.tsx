import {
  Check,
  ExternalLink,
  FilePlus2,
  GraduationCap,
  MapPin,
  Pencil,
  School,
  Trash2,
  Users,
} from "lucide-react";
import {
  type FormEvent,
  type ReactNode,
  useCallback,
  useEffect,
  useId,
  useRef,
  useState,
} from "react";
import {
  type ClassCurricula_Serialize as ClassCurricula,
  commands,
  type Curriculum_Serialize as Curriculum,
  type CurriculumProblem,
  type FederalState,
  type Level,
  type OfficialList,
} from "./bindings.ts";
import { inWords } from "./days.ts";
import { DeleteQuestion } from "./DeleteQuestion.tsx";
import { Wrong } from "./Dialog.tsx";
import { STATES } from "./Holidays.tsx";
import { IconButton } from "./IconButton.tsx";
import { type Choosable, ListMenu } from "./ListMenu.tsx";
import { Option } from "./ModelMenu.tsx";
import { explainOfficial, OfficialCurricula } from "./OfficialCurricula.tsx";
import { ask, explain, explainAi, FAILED, openPage } from "./problems.ts";
import { schoolsIn } from "./schools.ts";
import { useAction, useChanges, useLatest } from "./useAction.ts";
import { useDrops } from "./useDrops.ts";
import { useUnfinished } from "./useUnfinished.ts";

/** The app cuts off longer ones and takes no more of them, see `src-tauri/src/agent/curricula.rs`. */
const MAX_TITLE = 100;
const MAX_CURRICULA = 20;
/** Longer is no name for a subject, see `MAX_NAME` in `src-tauri/src/agent/store.rs`. */
const MAX_SUBJECT = 60;
/** The years of secondary schools. */
const YEARS = [5, 6, 7, 8, 9, 10, 11, 12, 13];
/** In some states the upper level begins with this year, in the others after it. */
const EITHER_YEAR = 10;

const LEVELS: Record<Level, string> = {
  lower: "Sekundarstufe I",
  upper: "Oberstufe",
};
const ALL_LEVELS = Object.keys(LEVELS) as Level[];

/** Nothing when the year does not say it. Only then the teacher is asked. */
function levelOf(year: number | null): Level | null {
  if (year === null || year === EITHER_YEAR) return null;
  return year < EITHER_YEAR ? "lower" : "upper";
}

/** What the teacher reads when a file did not become a curriculum. */
function explainRefusal(problem: CurriculumProblem): string {
  switch (problem.kind) {
    case "wrongKind":
      return "Diese Art von Datei geht hier nicht. Nimm ein PDF, eine Datei aus Word oder eine Textdatei.";
    case "several":
      return "Füge immer nur eine Datei hinzu.";
    case "tooLarge":
      return "Diese Datei ist zu groß. Sie darf höchstens 50 MB und 1000 Seiten haben.";
    case "tooMany":
      return `Mehr als ${MAX_CURRICULA} Lehrpläne passen nicht in die App. Lösche unten zuerst einen anderen.`;
    case "locked":
      return "Ein Passwort schützt diese Datei. Lade den Lehrplan noch einmal von der Seite deines " +
        "Bundeslandes herunter.";
    case "damaged":
      return "Die App kann diese Datei nicht lesen. Vielleicht ist sie beschädigt. Lade sie noch einmal herunter.";
    case "empty":
      return "In dieser Datei steht nichts.";
    case "unreadable":
      return "Der Computer gibt diese Datei nicht her. Speichere sie zuerst bei dir.";
    case "official":
      return explainOfficial(problem.detail);
    case "app":
      return explain(problem.detail);
    default:
      return FAILED;
  }
}

/** From where it is, for which school and subject, and since when the app has it. */
const about = ({ state, school, subject, added }: Curriculum) =>
  [state && STATES[state], school, subject, `hinzugefügt am ${inWords(added)}`]
    .filter(Boolean).join(", ");

/** Reads what is known of a class, and again after every change. */
function useCurricula(classId: number) {
  const [known, setKnown] = useState<ClassCurricula | null>(null);
  /** Why it may be out of date. */
  const [listProblem, setListProblem] = useState<string | null>(null);
  const action = useAction();
  const begin = useLatest();
  const renew = useCallback(async () => {
    const isLast = begin();
    const result = await ask(commands.readCurricula(classId), explain);
    if (!isLast()) return;
    if ("message" in result) return setListProblem(result.message);
    setListProblem(null);
    setKnown(result.data);
  }, [classId, begin]);
  const change = useChanges(action, renew, null);
  return { known, action, renew, change, problem: action.problem ?? listProblem };
}

/** Asks once before a new school year whether everything is still right. On other pages of the class it leads to this one. */
function Due({ busy, onConfirm, onLook }: {
  busy: boolean;
  onConfirm: () => void;
  onLook?: () => void;
}) {
  return (
    <div role="status" className="due">
      <p>Ein neues Schuljahr: Stimmen Jahrgangsstufe und Lehrplan dieser Klasse noch?</p>
      <div className="actions">
        <button type="button" disabled={busy} onClick={onConfirm}>
          <Check />Stimmt noch
        </button>
        {onLook && (
          <button type="button" onClick={onLook}>
            <GraduationCap />Ansehen
          </button>
        )}
      </div>
    </div>
  );
}

/** The question about the new school year for a page that shows nothing else about curricula. */
export function NewSchoolYear({ classId, onLook }: { classId: number; onLook: () => void }) {
  const { known, action, change, problem } = useCurricula(classId);
  // Why it cannot be read stands on the page itself. Here nobody has asked for it.
  if (!known?.isDue) return null;
  return (
    <>
      {problem && <p role="alert">{problem}</p>}
      <Due
        busy={action.busy}
        onConfirm={() => void change(() => commands.confirmCurricula(classId))}
        onLook={onLook}
      />
    </>
  );
}

/** What the teacher is writing about a curriculum. */
type Draft = { id: number; title: string; subject: string; isNew: boolean };

type Chosen = {
  list: OfficialList;
  document: number;
  /** Its refusal stood in its row, so it does not appear again somewhere else when the row goes. */
  isRefusalSeen: boolean;
};

/** What kind of class it is, which curriculum counts for it, and all that the app has. */
export function CurriculumPage({ classId, classNames, state, onSettings }: {
  classId: number;
  classNames: Map<number, string>;
  /** The state that is chosen for the holidays. */
  state: FederalState | null;
  /** Leads to the choice of the state. */
  onSettings: () => void;
}) {
  const { known, action, renew, change, problem } = useCurricula(classId);
  const { busy, run } = action;
  /** Reading a long file takes a while, and the teacher can go on meanwhile. How it goes stands in the row of the document, or below the steps. */
  const adding = useAction();
  /** What the search has found, and for which key of `OfficialCurricula`. */
  const [found, setFound] = useState<{ key: string; list: OfficialList } | null>(null);
  /** The document of a state that was chosen last. Nothing if a file of the teacher came after it. */
  const [chosen, setChosen] = useState<Chosen | null>(null);
  /** Which curricula came from documents of the states since this page is open. */
  const [loaded, setLoaded] = useState<{ list: number; document: number; id: number }[]>([]);
  /** For what the next curriculum shall count, if the year does not say it. Nothing until the teacher has chosen it. */
  const [chosenLevel, setLevel] = useState<Level | null>(null);
  const [draft, setDraft] = useState<Draft | null>(null);
  /** The one that the teacher may want to delete. */
  const [deleting, setDeleting] = useState<number | null>(null);
  /** The teacher's file that was just added. Its form opens, because the names of files often say nothing. */
  const [added, setAdded] = useState<number | null>(null);
  useUnfinished(added !== null);
  useEffect(() => {
    const one = known?.all.find(({ id }) => id === added);
    if (!one || draft) return;
    setDraft({ id: one.id, title: one.title, subject: one.subject, isNew: true });
    setAdded(null);
  }, [known, added, draft]);

  const knownLevel = levelOf(known?.year ?? null);
  const level = knownLevel ?? chosenLevel ?? "lower";
  const isFull = (known?.all.length ?? 0) >= MAX_CURRICULA;
  const canLoad = known !== null && !adding.busy && !isFull;
  /** The form of a file opens, so first the teacher finishes what they are writing about another one. */
  const canAdd = canLoad && draft === null;
  const addWith = (
    from: Chosen | null,
    command: () => ReturnType<typeof commands.addCurriculum>,
    onAdded: (id: number) => void,
  ) =>
    adding.run(async () => {
      setChosen(from);
      const result = await ask(command(), explainRefusal);
      if ("message" in result) return result.message;
      const { data } = result;
      if (data === null) return null;
      onAdded(data);
      await renew();
      return null;
    });
  const add = (isDropped: boolean) =>
    addWith(null, () => commands.addCurriculum(classId, level, isDropped), (id) => {
      if (!known?.all.some((one) => one.id === id)) setAdded(id);
    });
  const load = (list: OfficialList, document: number) =>
    addWith(
      { list, document, isRefusalSeen: false },
      () => commands.addOfficialCurriculum(classId, level, list.number, document),
      (id) => setLoaded((all) => [...all, { list: list.number, document, id }]),
    );
  const drops = useDrops(canAdd, () => void add(true));

  const search = (level === "lower" ? known?.lowerSearch : known?.upperSearch) ?? "byHand";
  const searchKey = [classId, level, state, known?.school, known?.year, known?.subject].join("|");
  const canSearch = state !== null && search !== "byHand";
  const list = canSearch && found?.key === searchKey ? found.list : null;
  /** Otherwise the teacher has gone on to another level, for example, and its row is not there. */
  const isInList = chosen !== null && chosen.list.number === list?.number;
  const isSeenNow = isInList && !adding.busy && adding.problem !== null;
  useEffect(() => {
    if (isSeenNow) setChosen((one) => one && { ...one, isRefusalSeen: true });
  }, [isSeenNow]);

  const message = problem ?? drops.problem;
  if (!known) return <Wrong message={message} />;

  const openSource = (address: string) =>
    run(async () => {
      const result = await ask(commands.openLink(address), explainAi);
      return "message" in result ? result.message : null;
    });
  /** The other classes in which it counts. */
  const othersOf = ({ classes }: Curriculum) =>
    classes.filter((id) => id !== classId)
      .map((id) => classNames.get(id) ?? "einer anderen Klasse").join(", ");
  const assign = (of: Level, id: number | null) =>
    change(() => commands.useCurriculum(classId, of, id));
  const inUse = (of: Level) => known.all.find(({ id }) => id === known[of]);
  const replaced = inUse(level);
  const whatItReplaces = replaced &&
    `„${replaced.title}“ in dieser Klasse. Für andere Klassen ändert sich nichts.`;
  /** One for the other level stays visible as long as it counts, because the agent uses it as well. */
  const shown = ALL_LEVELS.filter((of) => knownLevel === null || of === level || inUse(of));
  /** Otherwise the teacher does not have to know that there are two. */
  const namesLevel = shown.length > 1;
  /** Each one stands at one place only, so that the teacher sees at once which one counts here. */
  const further = known.all.filter(({ id }) => ALL_LEVELS.every((of) => known[of] !== id));
  const useName = namesLevel ? `Für die ${LEVELS[level]} verwenden` : "In dieser Klasse verwenden";
  /** What stands in the row of a curriculum: what it is, or its form, or the question before it is deleted. */
  const entry = (one: Curriculum, levelName: string | null, where: string, action: ReactNode) =>
    draft?.id === one.id
      ? (
        <Form
          draft={draft}
          busy={busy}
          onChange={setDraft}
          onSave={() =>
            void change(
              () => commands.changeCurriculum(draft.id, draft.title, draft.subject),
              () => setDraft(null),
            )}
          onCancel={() => setDraft(null)}
        />
      )
      : deleting === one.id
      ? (
        <DeleteQuestion
          name="Lehrplan löschen"
          busy={busy}
          onDelete={() =>
            void change(
              () => commands.deleteCurriculum(one.id),
              () => setDeleting(null),
            )}
          onKeep={() => setDeleting(null)}
        >
          Die App löscht ihre Kopie. Deine eigene Datei bleibt.
          {othersOf(one) && ` Er gilt dann auch nicht mehr in: ${othersOf(one)}.`}
        </DeleteQuestion>
      )
      : (
        <>
          <span>
            {levelName && <small>{levelName}</small>}
            <strong>{one.title}</strong>
            <small>{about(one)}</small>
            {where && <small>{where}</small>}
            {one.address && (
              <button
                type="button"
                className="link"
                onClick={() => void openSource(one.address!)}
              >
                Geladen von {new URL(one.address).hostname}
              </button>
            )}
            {!one.hasText && (
              <small>
                Seine Seiten sind nur Bilder. Der Agent kann nicht darin suchen und sieht sich
                einzelne Seiten an. Besser ist die Fassung von der Seite deines Bundeslandes.
              </small>
            )}
          </span>
          {action}
          <IconButton
            icon={Pencil}
            name="Ändern"
            label={`Ändern: ${one.title}`}
            disabled={busy || draft !== null}
            onClick={() => {
              setDeleting(null);
              setDraft({
                id: one.id,
                title: one.title,
                subject: one.subject,
                isNew: false,
              });
            }}
          />
          <IconButton
            icon={Trash2}
            name="Löschen"
            label={`Löschen: ${one.title}`}
            disabled={busy}
            onClick={() => setDeleting(one.id)}
          />
        </>
      );
  /** How far the adding is, or why it was refused. */
  const progress = adding.busy
    ? (
      <p role="status">
        {chosen === null
          ? "Die App liest den Lehrplan. Bei vielen Seiten dauert das bis zu einer Minute …"
          : `Die App lädt den Lehrplan von ${chosen.list.host} und liest ihn dann. Bei vielen Seiten dauert das ` +
            "bis zu zwei Minuten …"}
      </p>
    )
    : <Wrong message={adding.problem} />;

  return (
    <div className="notes curriculum" aria-busy={busy || adding.busy}>
      <h2>Lehrplan</h2>
      <p>
        Der Agent sieht hier nach, was im Lehrplan steht, bevor er plant, und nennt dir die Stelle.
        Ohne Lehrplan sucht er im Internet oder verlässt sich auf das, was er weiß.
      </p>
      {known.isDue && (
        <Due
          busy={busy}
          onConfirm={() => void change(() => commands.confirmCurricula(classId))}
        />
      )}
      <Wrong message={message} />
      <AboutClass
        key={known.subject}
        known={known}
        state={state}
        busy={busy}
        onSettings={onSettings}
        onDescribe={(school, year) =>
          void change(() => commands.describeClass(classId, school, year))}
        onSubject={(subject) => void change(() => commands.setSubject(classId, subject))}
      />
      <section aria-label="In dieser Klasse gilt">
        <h3>In dieser Klasse gilt</h3>
        <ul>
          {shown.map((of) => {
            const one = inUse(of);
            const takeOut = (
              <button
                type="button"
                disabled={busy}
                onClick={() => void assign(of, null)}
              >
                Herausnehmen
              </button>
            );
            // Counts one for both levels, only its first row can change or delete it: there is one form for it.
            const isRepeated = of === "upper" && one?.id === known.lower;
            return (
              <li key={of} aria-label={namesLevel ? LEVELS[of] : undefined}>
                {one && !isRepeated
                  ? entry(
                    one,
                    namesLevel ? LEVELS[of] : null,
                    othersOf(one) && `Gilt auch in: ${othersOf(one)}`,
                    takeOut,
                  )
                  : (
                    <>
                      <span>
                        {namesLevel && <small>{LEVELS[of]}</small>}
                        {one
                          ? <strong>{one.title}</strong>
                          : <span className="hint">Kein Lehrplan</span>}
                      </span>
                      {one && takeOut}
                    </>
                  )}
              </li>
            );
          })}
        </ul>
      </section>
      <section aria-label="Lehrplan hinzufügen">
        <h3>Lehrplan hinzufügen</h3>
        {knownLevel === null && <LevelChoice level={level} onChoose={setLevel} />}
        {canSearch && (
          <>
            <OfficialCurricula
              key={searchKey}
              classId={classId}
              level={level}
              countsFor={namesLevel ? `für die ${LEVELS[level]}` : "in dieser Klasse"}
              search={search}
              of={STATES[state]}
              list={list}
              isLoading={adding.busy && chosen !== null}
              chosen={isInList ? { number: chosen.document, progress } : null}
              inUse={loaded.filter((one) => one.list === list?.number && one.id === known[level])
                .map(({ document }) => document)}
              canLoad={canLoad}
              explain={explainRefusal}
              onList={(list) => setFound(list && { key: searchKey, list })}
              onLoad={(list, document) => void load(list, document)}
            />
            <p>Oder füge die Datei selbst hinzu:</p>
          </>
        )}
        <ol>
          <li>
            <span>
              Lade den Lehrplan von der Seite deines Bundeslandes herunter. Steht er dort nur als
              Webseite, drucke sie im Browser als PDF.
            </span>
            {state === null
              ? (
                <button type="button" onClick={onSettings}>
                  <MapPin />Bundesland wählen
                </button>
              )
              : (
                <button
                  type="button"
                  disabled={busy}
                  onClick={() => void run(() => openPage({ curricula: state }))}
                >
                  <ExternalLink />Seite für {STATES[state]} öffnen
                </button>
              )}
          </li>
          <li>
            <span>
              Wähle die Datei aus oder ziehe sie hierher. Am besten ist ein PDF, Word und Text gehen
              auch.
            </span>
            <button
              type="button"
              disabled={!canAdd}
              onClick={() => void add(false)}
            >
              <FilePlus2 />Datei auswählen
            </button>
          </li>
        </ol>
        {!isInList && (adding.busy || !chosen?.isRefusalSeen) && progress}
        <p className="hint">
          {isFull
            ? explainRefusal({ kind: "tooMany" })
            : replaced
            ? `Er ersetzt ${whatItReplaces}`
            : "Die App behält eine Kopie. Manche Länder haben gerade einen alten und einen neuen " +
              "Lehrplan: Nimm den, der für diese Jahrgangsstufe gilt."}
        </p>
      </section>
      {further.length > 0 && (
        <section aria-label="Weitere Lehrpläne in der App">
          <h3>Weitere Lehrpläne in der App</h3>
          {replaced && (
            <p className="hint">
              Mit „{useName}“ ersetzt du {whatItReplaces}
            </p>
          )}
          <ul>
            {further.map((one) => (
              <li key={one.id} aria-label={one.title}>
                {entry(
                  one,
                  null,
                  othersOf(one) ? `Gilt in: ${othersOf(one)}` : "Gilt in keiner Klasse",
                  <button
                    type="button"
                    disabled={busy}
                    aria-label={`${useName}: ${one.title}`}
                    onClick={() => void assign(level, one.id)}
                  >
                    {useName}
                  </button>,
                )}
              </li>
            ))}
          </ul>
        </section>
      )}
      {drops.isOver && <div className="drop-here">Loslassen, um den Lehrplan hinzuzufügen</div>}
    </div>
  );
}

function LevelChoice({ level, onChoose }: { level: Level; onChoose: (level: Level) => void }) {
  const group = useId();
  return (
    <div className="options" role="radiogroup" aria-label="Für welche Stufe?">
      {ALL_LEVELS.map((one) => (
        <Option
          key={one}
          group={group}
          name={LEVELS[one]}
          about={one === "lower" ? "bis zur 9. oder 10. Klasse" : "danach"}
          isChosen={one === level}
          onChoose={() => onChoose(one)}
        />
      ))}
    </div>
  );
}

/** What the agent should know about the class. All of it can be left out. */
function AboutClass({ known, state, busy, onSettings, onDescribe, onSubject }: {
  known: ClassCurricula;
  state: FederalState | null;
  busy: boolean;
  onSettings: () => void;
  onDescribe: (school: string, year: number | null) => void;
  onSubject: (subject: string) => void;
}) {
  const [subject, setSubject] = useState(known.subject ?? "");
  const isWriting = subject.trim() !== (known.subject ?? "");
  useUnfinished(isWriting);
  // The teacher can have chosen another state since.
  const names = schoolsIn(state);
  if (known.school && !names.includes(known.school)) names.push(known.school);
  const noSchool: Choosable<string> = {
    value: "",
    name: "Keine Angabe",
    icon: School,
    isApart: true,
  };
  const schools = [
    noSchool,
    ...names.map((name) => ({ value: name, name, icon: School })),
  ];
  const noYear: Choosable<number | null> = {
    value: null,
    name: "Keine Angabe",
    icon: Users,
    isApart: true,
  };
  const years = [
    noYear,
    ...YEARS.map((year) => ({ value: year, name: `${year}. Klasse`, icon: Users })),
  ];
  const save = (event: FormEvent) => {
    event.preventDefault();
    onSubject(subject);
  };
  const row = useId();
  return (
    <section aria-label="Diese Klasse">
      <h3>Diese Klasse</h3>
      <dl>
        <dt>Bundesland</dt>
        <dd>
          <span>{state === null ? "Noch nicht gewählt" : STATES[state]}</span>
          <button type="button" className="link" onClick={onSettings}>
            In den Einstellungen {state === null ? "wählen" : "ändern"}
          </button>
        </dd>
        <dt>Schulart</dt>
        <dd>
          <ListMenu
            label="Schulart:"
            options={schools}
            chosen={known.school}
            none={noSchool}
            onChoose={(school) => onDescribe(school, known.year)}
          />
        </dd>
        <dt>Jahrgangsstufe</dt>
        <dd>
          <ListMenu
            label="Jahrgangsstufe:"
            options={years}
            chosen={known.year}
            none={noYear}
            onChoose={(year) => onDescribe(known.school, year)}
          />
        </dd>
        <dt>
          <label htmlFor={row}>Fach</label>
        </dt>
        <dd>
          <form onSubmit={save}>
            <input
              id={row}
              value={subject}
              maxLength={MAX_SUBJECT}
              placeholder="Zum Beispiel Geografie"
              onChange={(event) => setSubject(event.target.value)}
            />
            {isWriting && (
              <button type="submit" className="primary" disabled={busy}>
                <Check />Speichern
              </button>
            )}
          </form>
        </dd>
      </dl>
    </section>
  );
}

function Form({ draft, busy, onChange, onSave, onCancel }: {
  draft: Draft;
  busy: boolean;
  onChange: (draft: Draft) => void;
  onSave: () => void;
  onCancel: () => void;
}) {
  const save = (event: FormEvent) => {
    event.preventDefault();
    onSave();
  };
  useUnfinished(true);
  // That of a new one can lie below the edge.
  const form = useRef<HTMLFormElement>(null);
  const news = useId();
  const title = useRef<HTMLInputElement>(null);
  useEffect(() => {
    form.current?.scrollIntoView({ block: "nearest" });
    // The beginning of a long title says what it is, and the browser would show its end.
    title.current?.setSelectionRange(0, 0);
    if (title.current) title.current.scrollLeft = 0;
  }, []);
  return (
    <form className="line-editor" ref={form} onSubmit={save}>
      {draft.isNew && (
        <p id={news}>Der Lehrplan ist hinzugefügt. Du kannst den Titel noch ändern.</p>
      )}
      <label>
        Titel
        <input
          ref={title}
          value={draft.title}
          maxLength={MAX_TITLE}
          autoFocus
          aria-describedby={draft.isNew ? news : undefined}
          onChange={(event) => onChange({ ...draft, title: event.target.value })}
        />
      </label>
      <label>
        Fach
        <input
          value={draft.subject}
          maxLength={MAX_SUBJECT}
          onChange={(event) => onChange({ ...draft, subject: event.target.value })}
        />
      </label>
      <button type="submit" className="primary" disabled={busy || draft.title.trim() === ""}>
        <Check />Speichern
      </button>
      <button type="button" onClick={onCancel}>Abbrechen</button>
    </form>
  );
}
