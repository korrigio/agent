import { Check, Folder, FolderPlus, Trash2 } from "lucide-react";
import { useState } from "react";
import type { LinkedFolder_Serialize as LinkedFolder } from "./bindings.ts";
import { DeleteQuestion } from "./DeleteQuestion.tsx";
import { FolderAdvice } from "./FolderAdvice.tsx";

/** The app cuts off a longer name, see `MAX_NAME` in `src-tauri/src/files/classes.rs`. */
const MAX_NAME = 100;

/** The name and the folders of a class. A new class is only asked for its name. */
export function EditClass({ name, folders, naming, busy, ...actions }: {
  name: string;
  folders: LinkedFolder[];
  naming: boolean;
  busy: boolean;
  onRename: (name: string) => void;
  onLink: () => void;
  onUnlink: (folder: string) => void;
  onRemove: () => void;
}) {
  const { onRename, onLink, onUnlink, onRemove } = actions;
  const [draft, setDraft] = useState(name);
  const [removing, setRemoving] = useState(false);
  return (
    <div className="edit">
      <form
        onSubmit={(event) => {
          event.preventDefault();
          onRename(draft);
        }}
      >
        <label>
          {naming ? "Wie heißt die Klasse?" : "Name der Klasse"}
          <input
            value={draft}
            placeholder="8b Geografie"
            maxLength={MAX_NAME}
            autoFocus={naming}
            onFocus={(event) => event.target.select()}
            onChange={(event) => setDraft(event.target.value)}
          />
        </label>
        <button type="submit" className="primary" disabled={busy || draft.trim() === ""}>
          <Check />Name speichern
        </button>
      </form>
      {!naming && (
        <>
          <section aria-label="Ordner">
            <h2>Ordner dieser Klasse</h2>
            <p>Der Agent arbeitet nur in diesen Ordnern.</p>
            <ul>
              {folders.map((folder) => (
                <li key={folder.name}>
                  <Folder />
                  <div>
                    {folder.name}
                    <small>{folder.location}</small>
                  </div>
                  {folders.length > 1 && (
                    <button
                      type="button"
                      aria-label={`Ordner ${folder.name} aus der Klasse nehmen`}
                      title="Die Dateien bleiben, wo sie sind."
                      onClick={() => onUnlink(folder.name)}
                      disabled={busy}
                    >
                      Herausnehmen
                    </button>
                  )}
                </li>
              ))}
            </ul>
            <FolderAdvice />
            <button type="button" onClick={onLink} disabled={busy}>
              <FolderPlus />Ordner hinzufügen
            </button>
          </section>
          {removing
            ? (
              <DeleteQuestion
                name="Klasse entfernen"
                busy={busy}
                onDelete={onRemove}
                onKeep={() => setRemoving(false)}
              >
                Die Klasse verschwindet aus der App, ihre Termine und Stunden verschwinden aus dem
                Kalender, und der Agent vergisst, was er sich zu ihr gemerkt hat. Auch weg sind ihre
                Pläne für das Schuljahr, was du über ihre Stunden geschrieben hast und welche Chats
                und Dateien zu welcher Stunde gehören. Ihre Chats findest du dann unter „Ohne
                Klasse“. Deine Dateien bleiben, wo sie sind.
              </DeleteQuestion>
            )
            : (
              <button type="button" onClick={() => setRemoving(true)} disabled={busy}>
                <Trash2 />Klasse entfernen …
              </button>
            )}
        </>
      )}
    </div>
  );
}
