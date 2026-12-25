import { FolderSearch, FolderX } from "lucide-react";
import { useCallback, useEffect, useState } from "react";
import { type Class_Serialize as Class, commands, type MissingFolder } from "./bindings.ts";
import { ask, explain } from "./problems.ts";
import { changeAnd, useAction, useLatest } from "./useAction.ts";

/** The classes with a folder that is not where it was, for example on another computer. The teacher chooses it once. */
export function MissingFolders({ classes, onFound }: {
  /** A new list means that something can have changed. */
  classes: Class[];
  /** Reads the list of the classes again. */
  onFound: () => Promise<void>;
}) {
  const [missing, setMissing] = useState<MissingFolder[]>([]);
  const { busy, problem, run } = useAction();
  const begin = useLatest();
  const look = useCallback(async () => {
    const isLast = begin();
    const result = await ask(commands.missingFolders(), explain);
    if (!isLast()) return;
    // If it is not known, the panel with the files of a class still says it.
    setMissing("data" in result ? result.data : []);
  }, [begin]);
  useEffect(() => void look(), [classes, look]);
  const change = changeAnd(run, async () => {
    await onFound();
    await look();
  });
  if (missing.length === 0) return null;
  return (
    <section className="missing-folders" aria-labelledby="missing-folders" aria-busy={busy}>
      <h2 id="missing-folders">
        {missing.length === 1 ? "Ein Ordner fehlt" : `${missing.length} Ordner fehlen`}
      </h2>
      <p>
        Schließe das Laufwerk an, falls ein Ordner darauf liegt. Liegt er jetzt woanders, dann wähle
        ihn neu aus. Die früheren Fassungen der Dateien bleiben erhalten.
      </p>
      {problem && <p role="alert">{problem}</p>}
      <ul>
        {missing.map((folder) => (
          <li key={`${folder.class} ${folder.name}`}>
            <FolderX />
            <div>
              {folder.className}
              <small>Bisher: {folder.location}</small>
            </div>
            <button
              type="button"
              disabled={busy}
              aria-label={`Ordner ${folder.name} der Klasse ${folder.className} auswählen`}
              onClick={() => change(() => commands.findFolder(folder.class, folder.name))}
            >
              <FolderSearch />Auswählen
            </button>
          </li>
        ))}
      </ul>
    </section>
  );
}
