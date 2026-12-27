import { FolderPlus } from "lucide-react";
import { Dialog } from "./Dialog.tsx";

/** Which folder is right for a class. The same words stand everywhere before the teacher chooses a new one. */
export const WHICH_FOLDER =
  "Wähle einen Ordner nur mit Unterrichtsmaterial, ohne Klassenlisten, Noten oder Schülerarbeiten. " +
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

/** The step before the choice of the system where the page itself has no room for the advice. */
export function FolderDialog({ onChoose, onClose }: {
  onChoose: () => void;
  onClose: () => void;
}) {
  return (
    <Dialog title="Ordner für die neue Klasse" onClose={onClose}>
      <div className="question">
        <FolderAdvice />
        <div className="actions">
          <button type="button" className="primary" onClick={onChoose}>
            <FolderPlus />Ordner auswählen
          </button>
          <button type="button" onClick={onClose}>Abbrechen</button>
        </div>
      </div>
    </Dialog>
  );
}
