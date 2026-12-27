import type { ForeignPdf } from "./bindings.ts";
import { nameOf } from "./Files.tsx";
import { ReplaceQuestion } from "./ReplaceQuestion.tsx";

/** Asks before a PDF is replaced that the app has not made from this document. */
export function ReplacePdf({ foreign, ...ways }: {
  foreign: ForeignPdf;
  onReplace: () => void;
  onKeep: () => void;
}) {
  return (
    <ReplaceQuestion title="Vorhandenes PDF ersetzen?" {...ways}>
      Neben dem Dokument liegt schon die Datei „{nameOf(foreign.path)}“. Die App hat sie nicht aus
      diesem Dokument gemacht, oder jemand hat sie danach geändert.
    </ReplaceQuestion>
  );
}
