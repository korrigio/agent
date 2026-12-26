import { Download, List, Search as SearchIcon } from "lucide-react";
import { useState } from "react";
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

/**
 * Looks for a curriculum on the site of the state and shows what fits. The page gives it a new key for another level or another
 * kind of class, so a late answer is never shown for something else.
 */
export function OfficialCurricula({ classId, level, search, of, canLoad, explain, onLoad }: {
  classId: number;
  level: Level;
  search: Exclude<Search, "byHand">;
  /** The name of the state. */
  of: string;
  canLoad: boolean;
  explain: (problem: CurriculumProblem) => string;
  /** The teacher has chosen a document of this list. */
  onLoad: (list: OfficialList, document: number) => void;
}) {
  const { busy, problem, run } = useAction();
  const [list, setList] = useState<OfficialList | null>(null);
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
      setList(null);
      setShowsAll(false);
      const result = await ask(commands.findOfficialCurricula(classId, level), explain);
      if ("message" in result) return result.message;
      setList(result.data);
      return null;
    });
  // The numbers of the documents count for the whole list.
  const documents = list?.documents.map((document, number) => ({ ...document, number })) ?? [];
  const fitting = documents.filter(({ fits }) => fits);
  const shown = showsAll ? documents : fitting;
  return (
    <div className="official" aria-busy={busy}>
      <button type="button" className="primary" disabled={busy} onClick={() => void find()}>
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
            {shown.map(({ title, about, number }) => (
              <li key={number} aria-label={title}>
                <span>
                  <strong>{title}</strong>
                  {about.map((text) => <small key={text}>{text}</small>)}
                </span>
                <button
                  type="button"
                  disabled={!canLoad}
                  aria-label={`Laden: ${title}`}
                  onClick={() => onLoad(list, number)}
                >
                  <Download />Laden
                </button>
              </li>
            ))}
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
