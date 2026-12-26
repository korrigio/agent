import { useMemo, useState } from "react";
import { FileIcon } from "./FileIcon.tsx";
import { Incomplete, pathOf, searchIn } from "./Files.tsx";
import { SearchField } from "./SearchField.tsx";
import { useClassFiles } from "./useClassFiles.ts";

/** So many files stand below the field. */
const SHOWN = 8;

/** The files of a class, from which the teacher chooses with a click. */
export function ChooseFile({ classId, taken, busy, onChoose, onClose }: {
  classId: number;
  /** These paths are chosen already. */
  taken: string[];
  busy: boolean;
  onChoose: (path: string) => void;
  onClose: () => void;
}) {
  const { listing, problem } = useClassFiles(classId);
  const [words, setWords] = useState("");
  const search = useMemo(() => searchIn(listing?.files ?? []), [listing]);
  const found = search(words).filter((file) => !taken.includes(pathOf(file)));
  return (
    <section className="choose-file" aria-label="Datei auswählen">
      <SearchField
        label="Dateien der Klasse suchen"
        placeholder="Datei suchen"
        words={words}
        onSearch={setWords}
      />
      {problem && <p role="alert">{problem}</p>}
      {listing && <Incomplete listing={listing} />}
      {listing && found.length === 0 && (
        <p role="status">
          {words.trim() ? "Keine Datei heißt so." : "In den Ordnern der Klasse ist keine Datei."}
        </p>
      )}
      <ul>
        {found.slice(0, SHOWN).map((file) => (
          <li key={pathOf(file)}>
            <button
              type="button"
              className="plain"
              disabled={busy}
              onClick={() => onChoose(pathOf(file))}
            >
              <FileIcon name={file.name} />
              <span>
                {file.name}
                <small>{file.folder}</small>
              </span>
            </button>
          </li>
        ))}
      </ul>
      {found.length > SHOWN && (
        <p role="status">Es gibt noch mehr. Schreib ein Wort aus dem Namen.</p>
      )}
      <div className="actions">
        <button type="button" onClick={onClose}>Auswahl schließen</button>
      </div>
    </section>
  );
}
