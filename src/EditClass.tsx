import { Check, Folder, FolderPlus, FolderSymlink, Trash2 } from "lucide-react";
import { useId, useState } from "react";
import type { ClassKind, Colour, LinkedFolder_Serialize as LinkedFolder } from "./bindings.ts";
import { COLOURS, Dot } from "./ClassDot.tsx";
import { DeleteQuestion } from "./DeleteQuestion.tsx";
import { FolderAdvice } from "./FolderAdvice.tsx";
import { isWhollyShared, sharing } from "./Files.tsx";

/** The app cuts off a longer name, see `MAX_NAME` in `src-tauri/src/files/classes.rs`. */
const MAX_NAME = 100;

/** Whole sentences and their parts, because the article changes with the word. */
const TEXTS: Record<ClassKind, {
  whichName: string;
  name: string;
  example: string;
  colour: string;
  folders: string;
  unlink: (folder: string) => string;
  remove: string;
  removed: string;
}> = {
  class: {
    whichName: "Wie heißt die Klasse?",
    name: "Name der Klasse",
    example: "8b Geografie",
    colour: "Farbe der Klasse",
    folders: "Ordner dieser Klasse",
    unlink: (folder) => `Ordner ${folder} aus der Klasse nehmen`,
    remove: "Klasse entfernen",
    removed: "Die Klasse verschwindet aus der App, ihre Termine und Stunden und was für sie zu " +
      "erledigen ist, verschwinden aus dem Kalender, und der Agent vergisst, was er sich zu ihr gemerkt hat. Auch weg sind ihre Pläne für das " +
      "Schuljahr, was du über ihre Stunden geschrieben hast und welche Chats und Dateien zu welcher " +
      "Stunde gehören. Ihre Chats findest du dann unter „Ohne Klasse“. Deine Dateien bleiben, wo sie sind.",
  },
  area: {
    whichName: "Wie heißt der Bereich?",
    name: "Name des Bereichs",
    example: "Oberstufenkoordination",
    colour: "Farbe des Bereichs",
    folders: "Ordner dieses Bereichs",
    unlink: (folder) => `Ordner ${folder} aus dem Bereich nehmen`,
    remove: "Bereich entfernen",
    removed:
      "Der Bereich verschwindet aus der App, seine Termine und was für ihn zu erledigen ist, " +
      "verschwinden aus dem Kalender, und der " +
      "Agent vergisst, was er sich zu ihm gemerkt hat. Seine Chats findest du dann unter „Ohne " +
      "Klasse“. Deine Dateien bleiben, wo sie sind.",
  },
};

/** The name, the colour and the folders of a class. A new class is only asked for its name. */
export function EditClass({ kind, name, colour, folders, naming, busy, onShare, ...actions }: {
  kind: ClassKind;
  name: string;
  colour: Colour;
  folders: LinkedFolder[];
  naming: boolean;
  busy: boolean;
  onRename: (name: string) => void;
  onColour: (colour: Colour) => void;
  onLink: () => void;
  /** Nothing while there is no other class. */
  onShare: (() => void) | null;
  onUnlink: (folder: string) => void;
  onRemove: () => void;
}) {
  const texts = TEXTS[kind];
  const { onRename, onColour, onLink, onUnlink, onRemove } = actions;
  const [draft, setDraft] = useState(name);
  const group = useId();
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
          {naming ? texts.whichName : texts.name}
          <input
            value={draft}
            placeholder={texts.example}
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
          {/* Directly in a flex box, WebKit leaves room for the legend a second time. */}
          <div>
            <fieldset className="colours">
              <legend>{texts.colour}: {COLOURS[colour]}</legend>
              {(Object.keys(COLOURS) as Colour[]).map((one) => (
                <label key={one} title={COLOURS[one]}>
                  <input
                    type="radio"
                    name={group}
                    aria-label={COLOURS[one]}
                    checked={one === colour}
                    onChange={() =>
                      onColour(one)}
                  />
                  <Dot colour={one} />
                </label>
              ))}
            </fieldset>
          </div>
          <section aria-label="Ordner">
            <h2>{texts.folders}</h2>
            <p>Der Agent arbeitet nur in diesen Ordnern.</p>
            <ul>
              {folders.map((folder) => (
                <li key={folder.name}>
                  <Folder />
                  <div>
                    {folder.name}
                    <small>{folder.location}</small>
                    <Shared folder={folder} />
                  </div>
                  {folders.length > 1 && (
                    <button
                      type="button"
                      aria-label={texts.unlink(folder.name)}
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
            {kind === "class" && folders.every(isWhollyShared) && (
              <p>
                Diese Klasse hat keinen Ordner für sich allein. Was nur für sie ist, zum Beispiel
                eine Prüfung, legt der Agent in einen Unterordner mit ihrem Namen. Du kannst ihr
                auch einen eigenen Ordner hinzufügen.
              </p>
            )}
            <FolderAdvice />
            <button type="button" onClick={onLink} disabled={busy}>
              <FolderPlus />Ordner hinzufügen
            </button>
            {kind === "class" && (
              <>
                <h2>Parallelklasse</h2>
                <p>
                  Zwei Klassen können dasselbe Material benutzen.
                  {!onShare && " Lege dafür zuerst die andere Klasse an."}
                </p>
                {onShare && (
                  <button type="button" onClick={onShare} disabled={busy}>
                    <FolderSymlink />Mit Parallelklasse teilen
                  </button>
                )}
              </>
            )}
          </section>
          {removing
            ? (
              <DeleteQuestion
                name={texts.remove}
                busy={busy}
                onDelete={onRemove}
                onKeep={() => setRemoving(false)}
              >
                {texts.removed}
              </DeleteQuestion>
            )
            : (
              <button type="button" onClick={() => setRemoving(true)} disabled={busy}>
                <Trash2 />
                {texts.remove} …
              </button>
            )}
        </>
      )}
    </div>
  );
}

function Shared({ folder }: { folder: LinkedFolder }) {
  const shared = sharing(folder);
  return shared && <small className="shared">{shared}</small>;
}
