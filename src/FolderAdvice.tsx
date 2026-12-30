import { FolderOpen, FolderPlus } from "lucide-react";
import { useState } from "react";
import type { ClassKind } from "./bindings.ts";
import { MAX_NAME, WORDS } from "./classKind.ts";
import { Dialog } from "./Dialog.tsx";

/** Which folder is right for a class or an area. The same words stand everywhere before the teacher chooses a new one. */
export const WHICH_FOLDER =
  "Wähle einen Ordner nur mit deinem Material, ohne Klassenlisten, Noten oder Schülerarbeiten. " +
  "Der Agent kann alles darin öffnen, auch die Unterordner.";

/** Stands where a folder is chosen, before the choice of the system opens. */
export function FolderAdvice() {
  return (
    <>
      <p>{WHICH_FOLDER}</p>
      <p>
        Liegt bei dir alles in einem Ordner? Dann wähle darin den Unterordner mit dem Material, oder
        lege einen neuen Ordner an und kopiere das Material hinein.
      </p>
    </>
  );
}

/** One that the teacher has, or a new one that the app makes for a class with this name. */
export type FolderChoice = "existing" | { className: string };

/** The two ways to the folder of a new class. */
export function FolderChoices({ kind, busy = false, onChoose }: {
  /** What gets the folder. */
  kind: ClassKind;
  busy?: boolean;
  onChoose: (choice: FolderChoice) => void;
}) {
  const [name, setName] = useState("");
  return (
    <div className="folder-choices">
      <p>In diesem Ordner erstellt und bearbeitet der Agent deine Dateien.</p>
      <section>
        <h3>Ich habe schon einen Ordner</h3>
        <FolderAdvice />
        <button
          type="button"
          className="primary"
          onClick={() => onChoose("existing")}
          disabled={busy}
        >
          <FolderOpen />Ordner auswählen
        </button>
      </section>
      <section>
        <h3>Ich habe noch keinen</h3>
        {/* The place is `PLACE_FOR_FOLDERS` in `src-tauri/src/window.rs`. */}
        <p>Die App legt in deinen Dokumenten unter „Korrigio Agent“ einen leeren Ordner an.</p>
        <form
          onSubmit={(event) => {
            event.preventDefault();
            onChoose({ className: name });
          }}
        >
          <label>
            {WORDS[kind].whichName}
            <input
              value={name}
              placeholder={WORDS[kind].example}
              maxLength={MAX_NAME}
              onChange={(event) => setName(event.target.value)}
            />
          </label>
          <button type="submit" disabled={busy || name.trim() === ""}>
            <FolderPlus />Neuen Ordner anlegen
          </button>
        </form>
      </section>
    </div>
  );
}

const TITLES: Record<ClassKind, string> = {
  class: "Ordner für die neue Klasse",
  area: "Ordner für den neuen Bereich",
};

/** The step before a new class where the page itself has no room for the choice. */
export function FolderDialog({ kind, onChoose, onClose }: {
  /** What gets the folder. */
  kind: ClassKind;
  onChoose: (choice: FolderChoice) => void;
  onClose: () => void;
}) {
  return (
    <Dialog title={TITLES[kind]} onClose={onClose}>
      <div className="question">
        <FolderChoices kind={kind} onChoose={onChoose} />
        <div className="actions">
          <button type="button" onClick={onClose}>Abbrechen</button>
        </div>
      </div>
    </Dialog>
  );
}
