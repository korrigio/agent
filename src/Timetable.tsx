import { Check, EyeOff, FileInput, FolderPlus, Link2, RotateCw, Trash2, Users } from "lucide-react";
import { useState } from "react";
import {
  type Class_Serialize as Class,
  commands,
  type EntryKind_Serialize as EntryKind,
  type GoesTo,
  type TimetableProblem,
} from "./bindings.ts";
import { clock, inShort } from "./days.ts";
import { time } from "./Files.tsx";
import { type Choosable, ListMenu } from "./ListMenu.tsx";
import { ask, explain, FAILED } from "./problems.ts";
import { useAction } from "./useAction.ts";
import type { Timetable } from "./useTimetable.ts";

const PROBLEMS: Record<TimetableProblem, string> = {
  notALink: "Das ist kein Kalender-Link. Er beginnt mit „https://“ oder „webcal://“.",
  tooLong: "Dieser Link ist zu lang. Dein Computer kann ihn nicht sicher aufbewahren.",
  offline: "Dein Stundenplan-Programm ist gerade nicht erreichbar. Dafür braucht die App das " +
    "Internet.",
  refused:
    "Dein Stundenplan-Programm nimmt den Link nicht an. Vielleicht gilt er nicht mehr. Hol " +
    "dir dort einen neuen und ersetze ihn.",
  unusable: "Dein Stundenplan-Programm hat gerade ein Problem. Die App versucht es später noch " +
    "einmal.",
  notACalendar: "Darin steht kein Kalender. Prüfe, ob du den richtigen Link oder die richtige " +
    "Datei genommen hast.",
  tooLarge: "Dieser Kalender ist zu groß für einen Stundenplan.",
  noLink: "Auf diesem Computer fehlt der Link zu deinem Stundenplan. Füge ihn noch einmal ein.",
  keyStore: "Der Schlüsselbund deines Computers lässt sich nicht öffnen. Dort liegt der Link. " +
    "Entsperre ihn und versuche es noch einmal.",
  file: "Diese Datei lässt sich nicht öffnen.",
  calendar: explain({ kind: "calendarUnavailable" }),
};
/** Only another link helps. */
const NEEDS_LINK: (TimetableProblem | "unexpected")[] = ["refused", "noLink", "notACalendar"];
/** Also for what Tauri itself refuses, which is not one of the app's own problems. */
const explainTimetable = (problem: TimetableProblem | "unexpected") =>
  problem === "unexpected" ? FAILED : PROBLEMS[problem] ?? FAILED;

/** Why the link could not be read, and how old the lessons are that are shown all the same. */
export function TimetableFailed({ timetable, onSettings = null }: {
  timetable: Timetable;
  /** Goes to where the link can be replaced. Nothing if the teacher is there. */
  onSettings?: (() => void) | null;
}) {
  const { source, problem, isReading, onRead } = timetable;
  if (!source || !problem) return null;
  return (
    <div role="alert">
      <p>
        {explainTimetable(problem)} Du siehst den Stundenplan vom {time(source.read)} Uhr.
      </p>
      {(problem !== "noLink" || onSettings) && (
        <div className="actions">
          {problem !== "noLink" && (
            <button type="button" onClick={onRead} disabled={isReading}>
              <RotateCw />Noch einmal versuchen
            </button>
          )}
          {onSettings && NEEDS_LINK.includes(problem) && (
            <button type="button" onClick={onSettings}>
              <Link2 />
              {problem === "noLink" ? "Link einfügen" : "Link ersetzen"}
            </button>
          )}
        </div>
      )}
    </div>
  );
}

/** The teacher has not said yet to which class these entries belong. */
export const isUndecided = ({ goesTo }: EntryKind) => goesTo.kind === "open";

/** Where the lessons come from that the teacher does not enter by hand, and to which classes they belong. */
export function TimetablePoint({ timetable, classes, onNewClass }: {
  timetable: Timetable;
  classes: Class[];
  /** Lets the teacher make a class with its folder. Nothing if they did not. */
  onNewClass: () => Promise<{ data: number | null } | { message: string }>;
}) {
  const { source, sourceProblem, isKnown, isReading, onRead, onChanged } = timetable;
  const { busy, problem, setProblem, run } = useAction();
  const [link, setLink] = useState("");
  const [isReplacing, setIsReplacing] = useState(false);
  const [removing, setRemoving] = useState(false);

  const connect = () =>
    run(async () => {
      const result = await ask(commands.connectTimetable(link), explainTimetable);
      if ("message" in result) return result.message;
      setLink("");
      setIsReplacing(false);
      await onChanged();
      return null;
    });
  const choose = () =>
    run(async () => {
      const result = await ask(commands.importTimetable(), explainTimetable);
      if ("message" in result) return result.message;
      setIsReplacing(false);
      if (result.data) await onChanged();
      return null;
    });
  const remove = () =>
    run(async () => {
      const result = await ask(commands.removeTimetable(), explainTimetable);
      if ("message" in result) return result.message;
      setRemoving(false);
      await onChanged();
      return null;
    });

  // Without knowing whether there is one, nothing can be connected in its place.
  if (sourceProblem) {
    return (
      <div className="timetable">
        <h3>Stundenplan</h3>
        <p role="alert">{sourceProblem}</p>
      </div>
    );
  }
  if (!isKnown) return null;
  const isLink = source?.kind === "link";
  const isMissing = timetable.problem === "noLink";
  const isEntering = !source || isReplacing || isMissing;
  const form = isEntering && (
    <form
      onSubmit={(event) => {
        event.preventDefault();
        void connect();
      }}
    >
      <label>
        Kalender-Link
        <input
          value={link}
          placeholder="https://…"
          autoComplete="off"
          spellCheck={false}
          autoFocus={isReplacing}
          onChange={(event) => {
            setProblem(null);
            setLink(event.target.value);
          }}
        />
      </label>
      <p>
        <small>
          Der Link ist wie ein Passwort: Wer ihn hat, kann deinen Stundenplan lesen. Die App bewahrt
          ihn im Schlüsselbund deines Computers auf und gibt ihn nie an die KI weiter.
        </small>
      </p>
      <div className="actions">
        <button type="submit" className="primary" disabled={busy || link.trim() === ""}>
          <Link2 />
          {busy ? "Wird gelesen …" : "Verbinden"}
        </button>
        {isReplacing && (
          <button
            type="button"
            onClick={() => {
              setProblem(null);
              setIsReplacing(false);
            }}
          >
            Abbrechen
          </button>
        )}
      </div>
    </form>
  );
  return (
    <div className="timetable">
      <h3>Stundenplan</h3>
      {!source && (
        <p>
          Viele Stundenplan-Programme geben dir einen Kalender-Link, zum Beispiel WebUntis. Die App
          liest ihn mehrmals am Tag. So stehen auch Ausfälle und Verlegungen im Kalender. Ohne so
          einen Link trägst du deine Stunden in der Wochenansicht des Kalenders selbst ein.
        </p>
      )}
      {!source && form}
      {source && (
        <>
          <p className="connected">
            {isLink ? <Link2 /> : <FileInput />}
            <span>
              {isLink ? `Verbunden mit ${source.name}` : `Aus der Datei „${source.name}“`}
              <small>
                Stand: {time(source.read)} Uhr{!isLink &&
                  ". Die Datei wird nur einmal gelesen, Änderungen kommen nicht von selbst an."}
              </small>
            </span>
          </p>
          <TimetableFailed timetable={timetable} />
          {form}
          {source.others > 0 && (
            <p>
              <small>
                {source.others === 1
                  ? "Ein Eintrag geht über einen ganzen Tag oder in den nächsten Tag hinein. Er ist keine Stunde und wurde weggelassen."
                  : `${source.others} Einträge gehen über ganze Tage oder in den nächsten Tag hinein. Sie sind keine Stunden und wurden weggelassen.`}
              </small>
            </p>
          )}
          <Kinds
            key={source.kinds.map(({ name, goesTo }) => `${name} ${JSON.stringify(goesTo)}`).join()}
            kinds={source.kinds}
            classes={classes}
            onNewClass={onNewClass}
            onAssigned={onChanged}
          />
        </>
      )}
      {problem && <p role="alert">{problem}</p>}
      {removing
        ? (
          <div role="alert">
            <p>
              Alle Stunden daraus verschwinden aus dem Kalender, und die App vergisst, zu welchen
              Klassen sie gehören. Was du selbst eingetragen hast, bleibt.
            </p>
            <div className="actions">
              <button type="button" className="danger" onClick={remove} disabled={busy}>
                <Trash2 />Stundenplan entfernen
              </button>
              <button type="button" onClick={() => setRemoving(false)} autoFocus>Behalten</button>
            </div>
          </div>
        )
        : (
          <div className="actions">
            {isLink && !isEntering && (
              <>
                <button type="button" onClick={onRead} disabled={busy || isReading}>
                  <RotateCw />
                  {isReading ? "Wird gelesen …" : "Jetzt aktualisieren"}
                </button>
                <button type="button" onClick={() => setIsReplacing(true)}>
                  <Link2 />Link ersetzen …
                </button>
              </>
            )}
            {source && !isLink && !isEntering && (
              <button
                type="button"
                onClick={() => setIsReplacing(true)}
              >
                <Link2 />Kalender-Link eintragen …
              </button>
            )}
            <button type="button" onClick={choose} disabled={busy}>
              <FileInput />Kalender-Datei auswählen …
            </button>
            {source && (
              <button type="button" onClick={() => setRemoving(true)} disabled={busy}>
                <Trash2 />Entfernen …
              </button>
            )}
          </div>
        )}
      <details>
        <summary>Wo finde ich den Link in WebUntis?</summary>
        <ol>
          <li>Melde dich im Browser bei WebUntis an und öffne dein Profil.</li>
          <li>Wähle dort „Freigaben“.</li>
          <li>Klicke auf „Kalender publizieren“ und dann auf „iCal“.</li>
          <li>Kopiere die Adresse, die erscheint, und füge sie hier ein.</li>
        </ol>
        <p>
          Gibt es diese Knöpfe bei dir nicht, dann frag, wer an deiner Schule WebUntis betreut. In
          anderen Programmen heißt der Link meist „iCal“, „ICS“ oder „Kalender abonnieren“.
        </p>
      </details>
    </div>
  );
}

/** What stands in the menu of a kind. */
type Chosen = number | "nowhere" | "new" | null;
const toChosen = (goesTo: GoesTo): Chosen =>
  goesTo.kind === "class" ? goesTo.class : goesTo.kind === "nowhere" ? "nowhere" : null;
const fromChosen = (chosen: number | "nowhere"): GoesTo =>
  chosen === "nowhere" ? { kind: "nowhere" } : { kind: "class", class: chosen };

function Kinds({ kinds, classes, onNewClass, onAssigned }: {
  kinds: EntryKind[];
  classes: Class[];
  onNewClass: () => Promise<{ data: number | null } | { message: string }>;
  onAssigned: () => Promise<void>;
}) {
  /** What the teacher has chosen since they came here. */
  const [chosen, setChosen] = useState<ReadonlyMap<string, number | "nowhere">>(new Map());
  const { busy, problem, run } = useAction();
  if (kinds.length === 0) {
    return <p>In deinem Stundenplan stehen gerade keine Stunden ab heute.</p>;
  }
  const options: Choosable<Chosen>[] = [
    ...classes.map(({ id, name }) => ({ value: id, name, icon: Users })),
    { value: "new", name: "Neue Klasse anlegen …", icon: FolderPlus, isApart: true },
    { value: "nowhere", name: "Nicht zeigen", icon: EyeOff },
  ];
  const shown = ({ name, goesTo, suggested }: EntryKind) =>
    chosen.get(name) ?? toChosen(goesTo) ?? suggested;
  const changed = kinds.flatMap((kind) => {
    const now = shown(kind);
    return now === null || now === "new" || now === toChosen(kind.goesTo)
      ? []
      : [{ name: kind.name, goesTo: fromChosen(now) }];
  });
  const isOpen = kinds.some(isUndecided);
  const isSuggested = kinds.some((kind) => kind.suggested !== null && !chosen.has(kind.name));

  const choose = (name: string, value: Chosen) => {
    const set = (value: number | "nowhere") =>
      setChosen((known) => new Map(known).set(name, value));
    if (value === "new") {
      void run(async () => {
        const made = await onNewClass();
        if ("message" in made) return made.message;
        if (made.data !== null) set(made.data);
        return null;
      });
    } else if (value !== null) set(value);
  };
  const save = () =>
    run(async () => {
      const result = await ask(commands.assignKinds(changed), explain);
      if ("message" in result) return result.message;
      await onAssigned();
      return null;
    });
  return (
    <section aria-label="Klassen der Stunden" className="kinds">
      <h4>Zu welcher Klasse gehört was?</h4>
      {isOpen && (
        <p>
          {isSuggested && "Die App hat Klassen vorgeschlagen. Prüfe sie. "}
          Was zu keiner Klasse gehört, zum Beispiel eine Konferenz, kannst du ausblenden. Der Agent
          kennt nur Stunden, die eine Klasse haben.
        </p>
      )}
      <ul>
        {kinds.map((kind) => (
          <li key={kind.name}>
            <div>
              <strong>{kind.name}</strong>
              <small>{describe(kind)}</small>
            </div>
            <ListMenu<Chosen>
              label={`${kind.name}:`}
              options={options}
              chosen={shown(kind)}
              none={{ name: "Klasse wählen", icon: Users }}
              onChoose={(value) => choose(kind.name, value)}
            />
          </li>
        ))}
      </ul>
      {problem && <p role="alert">{problem}</p>}
      {changed.length > 0 && (
        <button type="button" className="primary" onClick={save} disabled={busy}>
          <Check />Zuordnung speichern
        </button>
      )}
    </section>
  );
}

function describe({ coming, next }: EntryKind): string {
  if (!next) return "Ab heute keine Stunde mehr";
  const when = `${inShort(next.day)}, ${clock(next.begins)} Uhr`;
  const where = next.room && `, ${next.room}`;
  return coming === 1
    ? `Eine Stunde: ${when}${where}`
    : `${coming} Stunden, zuerst ${when}${where}`;
}
