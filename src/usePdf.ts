import { useState } from "react";
import { commands, type ForeignPdf } from "./bindings.ts";
import { nameOf } from "./Files.tsx";
import { ask, explain, explainUnshown } from "./problems.ts";
import type { useAction } from "./useAction.ts";

/** Saves the shown document as a PDF beside it, or opens its PDF for printing. */
export function usePdf(
  { classId, path, run, onTried }: {
    classId: number;
    path: string;
    run: ReturnType<typeof useAction>["run"];
    /** Something can be different now, also when it did not work. */
    onTried: () => Promise<void>;
  },
) {
  /** What the teacher learns after it worked. */
  const [done, setDone] = useState<string | null>(null);
  /** Another PDF that has the name. The teacher decides whether it is replaced. */
  const [foreign, setForeign] = useState<ForeignPdf | null>(null);

  const save = (replaces: string | null = null) =>
    run(async () => {
      setDone(null);
      setForeign(null);
      const result = await ask(commands.savePdf(classId, path, replaces), explain);
      await onTried();
      if ("message" in result) return result.message;
      const { kind, value } = result.data;
      if (kind === "nothing") return explainUnshown(value);
      if (kind === "foreign") setForeign(value);
      else {
        setDone(
          `Neben dem Dokument liegt jetzt „${
            nameOf(value)
          }“. In der Liste aller Dateien kannst du ` +
            "das rückgängig machen.",
        );
      }
      return null;
    });
  const print = () =>
    run(async () => {
      setDone(null);
      const result = await ask(commands.openToPrint(classId, path), explain);
      if ("message" in result) return result.message;
      if (result.data) return explainUnshown(result.data);
      setDone("Das PDF öffnet sich in deinem PDF-Programm. Dort kannst du es drucken.");
      return null;
    });
  return { save, print, done, foreign, keep: () => setForeign(null) };
}
