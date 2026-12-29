import {
  Check,
  ChevronRight,
  CircleMinus,
  Ellipsis,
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
  useCallback,
  useEffect,
  useId,
  useLayoutEffect,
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
import { ActionMenu, type Entry } from "./ActionMenu.tsx";
import { inWords } from "./days.ts";
import { DeleteQuestion } from "./DeleteQuestion.tsx";
import { Wrong } from "./Dialog.tsx";
import { STATES } from "./Holidays.tsx";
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
      return `Mehr als ${MAX_CURRICULA} Lehrpläne passen nicht in die App. Lösche zuerst einen anderen unter „Schon in der App“.`;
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

/**
 * The page has two states. As long as a curriculum counts for the class, it shows only that one, so that the teacher sees that
 * nothing is left to do. Otherwise, or when they want another one, it leads through the choice.
 */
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
  /** The teacher wants to choose one although nothing is missing. */
  const [wantsToChoose, setWantsToChoose] = useState(false);
  /** The details of the class are open below the curriculum that counts. */
  const [isDescribing, setDescribing] = useState(false);
  /** The list of what is already in the app. */
  const [isInAppOpen, setInAppOpen] = useState(false);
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
  const inUse = (of: Level) => known?.all.find(({ id }) => id === known[of]);
  /** Those that do not count for this class. */
  const further = known?.all.filter(({ id }) => ALL_LEVELS.every((of) => known[of] !== id)) ?? [];
  /** The teacher is writing about one of them or was asked whether it shall go. That must not disappear. */
  const isInAppNeeded = further.some(({ id }) => id === draft?.id || id === deleting);
  const isMissing = (knownLevel === null ? ALL_LEVELS : [knownLevel]).every((of) => !inUse(of));
  const isChoosing = isMissing || wantsToChoose || isInAppNeeded;
  /** The teacher can go on to the other level while a document is loading. */
  const latestLevel = useRef(level);
  useEffect(() => void (latestLevel.current = level), [level]);
  const finish = () => {
    setWantsToChoose(false);
    setDescribing(false);
  };
  const heading = useRef<HTMLHeadingElement>(null);
  const view = known && (isChoosing ? "choice" : "result");
  const lastView = useRef(view);
  // What was clicked is gone or hidden then, and the keyboard would begin at the top of the window.
  useLayoutEffect(() => {
    const isOther = lastView.current !== null && lastView.current !== view;
    lastView.current = view;
    const active = document.activeElement;
    const isLost = active === document.body || active?.closest("[hidden]");
    if (isOther && isLost) heading.current?.focus();
  }, [view]);
  const canLoad = known !== null && !adding.busy && !isFull;
  /** Only while the teacher chooses. The form of a file opens, so first they finish what they are writing about another one. */
  const canAdd = canLoad && draft === null && isChoosing;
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
      if (latestLevel.current === level) finish();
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
  const isInList = isChoosing && chosen !== null && chosen.list.number === list?.number;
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
  const replaced = inUse(level);
  /** One for the other level stays visible as long as it counts, because the agent uses it as well. */
  const relevant = ALL_LEVELS.filter((of) => knownLevel === null || of === level || inUse(of));
  /** Otherwise the teacher does not have to know that there are two. */
  const namesLevel = relevant.length > 1;
  /** Those for the same subject come first. */
  const isSameSubject = ({ subject }: Curriculum) =>
    subject.toLowerCase() === known.subject?.toLowerCase();
  const others = [
    ...further.filter(isSameSubject),
    ...further.filter((one) => !isSameSubject(one)),
  ];
  const useName = namesLevel ? `Für die ${LEVELS[level]} verwenden` : "In dieser Klasse verwenden";
  /** The page stays with this level, also when a document for the other one is loaded meanwhile. */
  const chooseLevel = (of: Level) => {
    setLevel(of);
    setWantsToChoose(true);
  };
  const leaveChoice = () => {
    setDeleting(null);
    // Otherwise an old refusal would stand there the next time.
    if (!adding.working.current) adding.setProblem(null);
    finish();
  };
  /** What stands in the place of a curriculum for a moment: its form, or the question before it is deleted. */
  const instead = (one: Curriculum) =>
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
      : null;
  const more = (one: Curriculum, entries: Entry[]) => (
    <ActionMenu label={`Mehr: ${one.title}`} className="more" edge="right" entries={entries}>
      <Ellipsis />
    </ActionMenu>
  );
  const changing = (one: Curriculum): Entry[] => [
    {
      key: "change",
      icon: Pencil,
      name: "Umbenennen",
      isDisabled: busy || draft !== null,
      onChoose: () => {
        setDeleting(null);
        setDraft({ id: one.id, title: one.title, subject: one.subject, isNew: false });
      },
    },
    {
      key: "delete",
      icon: Trash2,
      name: "Löschen",
      isDisabled: busy,
      isApart: true,
      onChoose: () => setDeleting(one.id),
    },
  ];
  const onlyPictures = (one: Curriculum) =>
    !one.hasText && (
      <small>
        Seine Seiten sind nur Bilder. Der Agent kann nicht darin suchen und sieht sich einzelne
        Seiten an. Besser ist die Fassung von der Seite deines Bundeslandes.
      </small>
    );
  /** While the teacher chooses, the one that will be replaced is only named. It stays if its form is open. */
  const cards = isChoosing
    ? relevant.filter((of) => inUse(of) && (of !== level || known[of] === draft?.id))
    : relevant;
  const card = (of: Level, at: number) => {
    const one = inUse(of);
    const name = namesLevel ? `${LEVELS[of]}: ` : "";
    /** Counts one for both levels, only its first card can change or delete it: there is one form for it. */
    const isRepeated = at > 0 && one !== undefined && one.id === known[cards[0]];
    /** One that is left from the lower years can only be taken out. */
    const canChoose = !isChoosing && (knownLevel === null || of === level);
    const chooseButton = canChoose && (
      <button
        type="button"
        disabled={busy || draft !== null}
        onClick={() => {
          setDeleting(null);
          chooseLevel(of);
        }}
      >
        {one ? "Anderen Lehrplan wählen" : "Lehrplan wählen"}
      </button>
    );
    if (!one) {
      return (
        <li key={of} aria-label={LEVELS[of]}>
          <span className="hint">{name}Kein Lehrplan</span>
          {chooseButton}
        </li>
      );
    }
    return (
      <li key={of} aria-label={namesLevel ? LEVELS[of] : undefined}>
        {(!isRepeated && instead(one)) || (
          <>
            <p className="in-use">
              <Check />
              {name}Der Agent nutzt diesen Lehrplan
            </p>
            <span>
              <strong>{one.title}</strong>
              {!isRepeated && (
                <>
                  {othersOf(one) && <small>Gilt auch in: {othersOf(one)}</small>}
                  {one.address
                    ? (
                      <button
                        type="button"
                        className="link"
                        onClick={() => void openSource(one.address!)}
                      >
                        Geladen von {new URL(one.address).hostname}
                      </button>
                    )
                    : <small>Hinzugefügt am {inWords(one.added)}</small>}
                  {onlyPictures(one)}
                </>
              )}
            </span>
            <div className="actions">
              {chooseButton || (
                <button
                  type="button"
                  disabled={busy}
                  onClick={() => void assign(of, null)}
                >
                  Herausnehmen
                </button>
              )}
              {!isChoosing &&
                (canChoose || !isRepeated) &&
                more(one, [
                  ...(canChoose
                    ? [{
                      key: "takeOut",
                      icon: CircleMinus,
                      name: "Herausnehmen",
                      isDisabled: busy,
                      onChoose: () => void assign(of, null),
                    }]
                    : []),
                  ...(isRepeated ? [] : changing(one)),
                ])}
            </div>
          </>
        )}
      </li>
    );
  };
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

  const progressElsewhere = !isInList && (adding.busy || !chosen?.isRefusalSeen) && progress;
  const aboutClass = (
    <AboutClass
      key={`class ${known.subject}`}
      known={known}
      state={state}
      busy={busy}
      isStep={isChoosing}
      isOpen={isDescribing}
      onOpen={setDescribing}
      onSettings={onSettings}
      onDescribe={(school, year) =>
        void change(() => commands.describeClass(classId, school, year))}
      onSubject={(subject) => void change(() => commands.setSubject(classId, subject))}
    />
  );
  const counting = cards.length > 0 && (
    <section key="counting" aria-label="In dieser Klasse gilt">
      {isChoosing && <h3>Der Agent nutzt außerdem</h3>}
      <ul className="cards">{cards.map(card)}</ul>
    </section>
  );
  /** It is only hidden after the choice, because a search can still be running in it. What became of that stands there the next time. */
  const choice = (
    <section key="choice" aria-label="Welcher Lehrplan gilt?" hidden={!isChoosing}>
      <h3>
        <span className="step">2</span>Welcher Lehrplan gilt?
      </h3>
      {knownLevel === null && <LevelChoice level={level} onChoose={chooseLevel} />}
      {canSearch && (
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
      )}
      {isChoosing && progressElsewhere}
      {isFull && <p className="hint">{explainRefusal({ kind: "tooMany" })}</p>}
      <div className="other-ways">
        {/* Without a search it is the only way, so it is open. */}
        <details open={!canSearch}>
          <summary>
            <ChevronRight />
            <strong>Eigene Datei hinzufügen</strong>
          </summary>
          <div>
            <ol>
              <li>
                <span>
                  Lade den Lehrplan von der Seite deines Bundeslandes herunter. Steht er dort nur
                  als Webseite, drucke sie im Browser als PDF.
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
                  Wähle die Datei aus oder ziehe sie hierher. Am besten ist ein PDF, Word und Text
                  gehen auch.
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
            <p className="hint">
              Die App behält eine Kopie. Manche Länder haben gerade einen alten und einen neuen
              Lehrplan: Nimm den, der für diese Jahrgangsstufe gilt.
            </p>
          </div>
        </details>
        {others.length > 0 && (
          <details
            open={isInAppOpen || isInAppNeeded}
            onToggle={({ currentTarget }) => {
              if (isInAppNeeded) currentTarget.open = true;
              setInAppOpen(currentTarget.open);
            }}
          >
            <summary>
              <ChevronRight />
              <strong>Schon in der App</strong>
              <span>{others.length}</span>
            </summary>
            <div>
              <ul aria-label="Schon in der App">
                {others.map((one) => (
                  <li key={one.id} aria-label={one.title}>
                    {instead(one) ?? (
                      <>
                        <span>
                          <strong>{one.title}</strong>
                          <small>{about(one)}</small>
                          <small>
                            {othersOf(one) ? `Gilt in: ${othersOf(one)}` : "Gilt in keiner Klasse"}
                          </small>
                          {onlyPictures(one)}
                        </span>
                        <button
                          type="button"
                          disabled={busy}
                          aria-label={`${useName}: ${one.title}`}
                          onClick={() =>
                            void change(
                              () => commands.useCurriculum(classId, level, one.id),
                              leaveChoice,
                            )}
                        >
                          {useName}
                        </button>
                        {more(one, [
                          ...(one.address
                            ? [{
                              key: "source",
                              icon: ExternalLink,
                              name: `Auf ${new URL(one.address).hostname} ansehen`,
                              onChoose: () => void openSource(one.address!),
                            }]
                            : []),
                          ...changing(one),
                        ])}
                      </>
                    )}
                  </li>
                ))}
              </ul>
            </div>
          </details>
        )}
      </div>
    </section>
  );

  return (
    <div className="notes curriculum" aria-busy={busy || adding.busy}>
      <h2 ref={heading} tabIndex={-1}>{isChoosing ? "Lehrplan wählen" : "Lehrplan"}</h2>
      {isMissing && (
        <p>
          Der Agent sieht im Lehrplan nach, bevor er plant, und nennt dir die Stelle. Ohne Lehrplan
          sucht er im Internet oder verlässt sich auf das, was er weiß.
        </p>
      )}
      {isChoosing && !isMissing && (
        <div className="replacing">
          {replaced && (
            <p className="hint">
              Der neue ersetzt „{replaced.title}“ in dieser Klasse. Für andere Klassen ändert sich
              nichts.
            </p>
          )}
          {/* What the teacher is writing has its own button for that. */}
          <button type="button" disabled={draft !== null} onClick={leaveChoice}>Abbrechen</button>
        </div>
      )}
      {known.isDue && (
        <Due
          busy={busy}
          onConfirm={() => void change(() => commands.confirmCurricula(classId))}
        />
      )}
      <Wrong message={message} />
      {!isChoosing && progressElsewhere}
      {/* The keys keep what the teacher is writing about the class when the parts change places. */}
      {isChoosing ? [aboutClass, choice, counting] : [counting, aboutClass, choice]}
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
function AboutClass(
  { known, state, busy, isStep, isOpen, onOpen, onSettings, onDescribe, onSubject }: {
    known: ClassCurricula;
    state: FederalState | null;
    busy: boolean;
    /** It is the first step of the choice. Otherwise it is one line that can be opened. */
    isStep: boolean;
    isOpen: boolean;
    onOpen: (isOpen: boolean) => void;
    onSettings: () => void;
    onDescribe: (school: string, year: number | null) => void;
    onSubject: (subject: string) => void;
  },
) {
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
  /** What the teacher has not saved yet must not disappear. */
  const isShown = isStep || isOpen || isWriting;
  const inOneLine = [
    state && STATES[state],
    known.school,
    known.year && `${known.year}. Klasse`,
    known.subject,
  ].filter(Boolean).join(", ");
  return (
    <section aria-label="Diese Klasse" className={isShown ? undefined : "in-one-line"}>
      {isShown && (
        <h3>
          {isStep
            ? (
              <>
                <span className="step">1</span>Welche Klasse ist das?
              </>
            )
            : "Diese Klasse"}
        </h3>
      )}
      {isShown
        ? (
          <dl>
            <div>
              <dt>Bundesland</dt>
              <dd>
                <span>{state === null ? "Noch nicht gewählt" : STATES[state]}</span>
                <button
                  type="button"
                  className="link"
                  aria-label={`Bundesland in den Einstellungen ${
                    state === null ? "wählen" : "ändern"
                  }`}
                  onClick={onSettings}
                >
                  {state === null ? "Wählen" : "Ändern"}
                </button>
              </dd>
            </div>
            <div>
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
            </div>
            <div>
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
            </div>
            <div>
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
            </div>
          </dl>
        )
        : <p className="hint">{inOneLine || "Noch keine Angaben zu dieser Klasse"}</p>}
      {!isStep && !isWriting && (
        <button
          type="button"
          className={isShown ? undefined : "link"}
          aria-label={isShown ? undefined : "Angaben zur Klasse ändern"}
          onClick={() => onOpen(!isShown)}
        >
          {isShown ? "Fertig" : "Ändern"}
        </button>
      )}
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
