import type { Problem } from "./bindings.ts";

/** What the teacher reads when something was not done. */
export function explain(problem: Problem): string {
  switch (problem.kind) {
    case "open":
      return `${quote(problem.files)} noch in einem anderen Programm geöffnet. Speichere ` +
        "und schließe die Datei und versuche es dann noch einmal. Sie ist gar nicht geöffnet? Dann öffne und " +
        "schließe sie einmal.";
    case "changed":
      return `${quote(problem.files)} gerade geändert worden. Es wurde nichts überschrieben. ` +
        "Versuche es noch einmal.";
    case "nameTaken":
      return `${quote(problem.files)} schon im Ordner vorhanden. Es wurde nichts überschrieben. ` +
        "Benenne die vorhandene Datei um und versuche es dann noch einmal.";
    case "missing":
      return `${quote(problem.files)} nicht mehr an der alten Stelle. Es wurde nichts geändert.`;
    case "unfinished":
      return "Eine Änderung ist noch nicht abgeschlossen. Schließe die Dateien aus diesem Ordner " +
        "in anderen Programmen und versuche es noch einmal.";
    case "folderUnreadable":
      return "Der Ordner lässt sich nicht öffnen. Schließe das Laufwerk an oder wähle einen " +
        "anderen Ordner.";
    case "alreadyRunning":
      return "Korrigio Agent ist schon geöffnet. Benutze das andere Fenster.";
    case "historyUnavailable":
      return "Die gespeicherten Fassungen lassen sich nicht laden. Starte die App noch einmal.";
    case "noProgram":
      return "Für diese Datei gibt es auf deinem Computer kein passendes Programm.";
    // Also for what Tauri itself refuses, which is not one of the app's own problems.
    default:
      return FAILED;
  }
}

export const FAILED = "Das hat nicht geklappt. Versuche es noch einmal.";

/** „a“ ist … or „a“ und „b“ sind … */
function quote(files: string[]): string {
  const names = files.map((file) => `„${file}“`);
  return `${new Intl.ListFormat("de").format(names)} ${files.length === 1 ? "ist" : "sind"}`;
}
