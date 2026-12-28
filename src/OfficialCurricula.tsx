import { Check, Download, List, LoaderCircle, Search as SearchIcon } from "lucide-react";
import { type ReactNode, useState } from "react";
import {
  commands,
  type CurriculumProblem,
  type Level,
  type OfficialList,
  type OfficialProblem,
  type Search,
} from "./bindings.ts";
import { Wrong } from "./Dialog.tsx";
import { ask } from "./problems.ts";
import { useAction } from "./useAction.ts";

/** What the teacher reads when the site of their state gave no list or no document. */
export function explainOfficial(problem: OfficialProblem): string {
  const byHand = "Öffne sie im Browser und füge die Datei selbst hinzu.";
  switch (problem) {
    case "byHand":
      return "Für diese Schulart findet die App den Lehrplan nicht selbst. Füge die Datei selbst hinzu.";
    case "incomplete":
      return "Gib oben zuerst Schulart und Fach an.";
    case "busy":
      return "Die App sucht oder lädt gerade schon einen Lehrplan. Warte, bis sie fertig ist.";
    case "offline":
      return "Die Seite deines Bundeslandes antwortet nicht. Prüfe das Internet und versuche es noch einmal, oder " +
        "füge die Datei selbst hinzu.";
    case "refused":
      return `Die Seite deines Bundeslandes lässt die App gerade nicht zu. ${byHand}`;
    case "changed":
      return "Die Seite deines Bundeslandes hat sich geändert, und die App findet sich dort nicht mehr zurecht. " +
        byHand;
    case "noSubject":
      return "Auf der Seite deines Bundeslandes steht dieses Fach nicht. Vielleicht heißt es dort anders: Ändere " +
        "oben das Fach, oder füge die Datei selbst hinzu.";
    case "outdated":
      return "Die Liste gilt nicht mehr, weil sich seitdem etwas geändert hat. Suche noch einmal.";
    case "noPdf":
      return `Statt des Lehrplans hat die Seite deines Bundeslandes etwas anderes geschickt. ${byHand}`;
  }
}

type Props = {
  classId: number;
  level: Level;
  /** Goes on after "Gilt jetzt", for example "in dieser Klasse". */
  countsFor: string;
  search: Exclude<Search, "byHand">;
  /** The name of the state. */
  of: string;
  /** What the last search has found. */
  list: OfficialList | null;
  /** The app loads a document, maybe one of another list. Until then it cannot search. */
  isLoading: boolean;
  /** Nothing if it is not from this list. */
  chosen: ChosenDocument | null;
  /** The documents of this list that were loaded and count for the class now. */
  inUse: number[];
  canLoad: boolean;
  explain: (problem: CurriculumProblem) => string;
  onList: (list: OfficialList | null) => void;
  /** The teacher has chosen a document of this list. */
  onLoad: (list: OfficialList, document: number) => void;
};

/** The document that was chosen last. */
type ChosenDocument = {
  number: number;
  /** How far it is, or why it could not be loaded. */
  progress: ReactNode;
};

/**
 * Looks for a curriculum on the site of the state and shows what fits. The page gives it a new key for another level or another
 * kind of class and keeps the list for this key, so a late answer is never shown for something else.
 */
export function OfficialCurricula(
  {
    classId,
    level,
    countsFor,
    search,
    of,
    list,
    isLoading,
    chosen,
    inUse,
    canLoad,
    explain,
    onList,
    onLoad,
  }: Props,
) {
  const { busy, problem, run } = useAction();
  const [showsAll, setShowsAll] = useState(false);
  if (search === "incomplete") {
    return (
      <p className="hint">
        Gib oben Schulart und Fach an. Dann findet die App den Lehrplan auf der Seite von {of}{" "}
        selbst.
      </p>
    );
  }
  const find = () =>
    run(async () => {
      onList(null);
      setShowsAll(false);
      const result = await ask(commands.findOfficialCurricula(classId, level), explain);
      if ("message" in result) return result.message;
      onList(result.data);
      return null;
    });
  // The numbers of the documents count for the whole list.
  const documents = list?.documents.map((document, number) => ({ ...document, number })) ?? [];
  const fitting = documents.filter(({ fits }) => fits);
  // The chosen one stays, because its row says what became of it.
  const shown = documents.filter(({ fits, number }) =>
    showsAll || fits || number === chosen?.number
  );
  return (
    <div className="official" aria-busy={busy}>
      <button
        type="button"
        className="primary"
        disabled={busy || isLoading}
        onClick={() => void find()}
      >
        <SearchIcon />Auf der Seite von {of} suchen
      </button>
      {busy && <p role="status">Die App liest die Liste von {of} …</p>}
      <Wrong message={problem} />
      {list && (
        <>
          <p role="status">
            {fitting.length > 0
              ? "Das passt zu dieser Klasse. Die App wählt nicht für dich: Nimm den Lehrplan, der für diese " +
                "Jahrgangsstufe gilt."
              : list.outOfReach.length > 0
              ? `In der Liste von ${list.host} steht nichts, was die App für diese Klasse laden kann.`
              : `In der Liste von ${list.host} steht nichts, was zu Schulart, Jahrgangsstufe und Fach passt. ` +
                "Vielleicht heißt das Fach dort anders."}
          </p>
          <ul aria-label="Gefundene Lehrpläne">
            {shown.map(({ title, about, number }) => {
              const isChosen = number === chosen?.number;
              const loads = isChosen && isLoading;
              return (
                <li key={number} aria-label={title}>
                  <span>
                    <strong>{title}</strong>
                    {about.map((text) => <small key={text}>{text}</small>)}
                  </span>
                  {!loads && inUse.includes(number)
                    ? (
                      <span role="status" className="in-use">
                        <Check />Gilt jetzt {countsFor}
                      </span>
                    )
                    : (
                      <button
                        type="button"
                        className={loads ? "loading" : undefined}
                        disabled={!canLoad}
                        aria-label={`${loads ? "Lädt" : "Laden"}: ${title}`}
                        onClick={() => onLoad(list, number)}
                      >
                        {loads
                          ? (
                            <>
                              <LoaderCircle />Lädt …
                            </>
                          )
                          : (
                            <>
                              <Download />Laden
                            </>
                          )}
                      </button>
                    )}
                  {isChosen && chosen.progress}
                </li>
              );
            })}
          </ul>
          {list.outOfReach.length > 0 && (
            <div className="hint">
              <p>
                Das passt auch, aber die App kann es nicht laden. Füge es selbst hinzu, wenn es für
                diese Klasse gilt:
              </p>
              <ul aria-label="Kann die App nicht laden">
                {list.outOfReach.map((title, number) => <li key={number}>{title}</li>)}
              </ul>
            </div>
          )}
          {!showsAll && documents.length > fitting.length && (
            <button
              type="button"
              onClick={() => setShowsAll(true)}
            >
              <List />Alle {documents.length} Dokumente dieser Liste zeigen
            </button>
          )}
        </>
      )}
    </div>
  );
}
