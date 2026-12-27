import { Replace } from "lucide-react";
import type { ReactNode } from "react";
import { Dialog } from "./Dialog.tsx";

/** Asks before a file in the folder of the class is replaced that the app does not know as its own. */
export function ReplaceQuestion({ title, onReplace, onKeep, children }: {
  title: string;
  onReplace: () => void;
  onKeep: () => void;
  /** Which file it is. */
  children: ReactNode;
}) {
  return (
    <Dialog title={title} onClose={onKeep}>
      <div className="question">
        <p>{children}</p>
        <p>
          Wenn du sie ersetzt, findest du die alte Fassung in der Liste der Dateien unter „Verlauf“.
        </p>
        <div className="actions">
          {/* The dialog gives the keyboard to the first one, which changes nothing. */}
          <button type="button" onClick={onKeep}>Behalten</button>
          <button type="button" onClick={onReplace}>
            <Replace />Ersetzen
          </button>
        </div>
      </div>
    </Dialog>
  );
}
