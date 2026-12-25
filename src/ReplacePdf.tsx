import { FileDown } from "lucide-react";
import type { ForeignPdf } from "./bindings.ts";
import { Dialog } from "./Dialog.tsx";
import { nameOf } from "./Files.tsx";

/** Asks before a PDF is replaced that the app has not made from this document. */
export function ReplacePdf({ foreign, onReplace, onKeep }: {
  foreign: ForeignPdf;
  onReplace: () => void;
  onKeep: () => void;
}) {
  return (
    <Dialog title="Vorhandenes PDF ersetzen?" onClose={onKeep}>
      <div className="question">
        <p>
          Neben dem Dokument liegt schon „{nameOf(foreign.path)}“. Dieses PDF hat die App nicht aus
          diesem Dokument gemacht, oder jemand hat es danach geändert.
        </p>
        <p>
          Wenn du es ersetzt, findest du die alte Fassung in der Liste der Dateien unter „Verlauf“.
        </p>
        <div className="actions">
          {/* The dialog gives the keyboard to the first one, which changes nothing. */}
          <button type="button" onClick={onKeep}>Behalten</button>
          <button type="button" onClick={onReplace}>
            <FileDown />Ersetzen
          </button>
        </div>
      </div>
    </Dialog>
  );
}
