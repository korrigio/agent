import type { AiProblem, Pause, Problem, Unshown } from "./bindings.ts";

type Answer<T, P> = Promise<{ status: "ok"; data: T } | { status: "error"; error: P }>;

/**
 * The result of a command, or the message for the teacher. What is asked again and again gives the message that is known
 * already, so that a problem is only logged once.
 */
export async function ask<T, P>(
  answer: Answer<T, P>,
  explain: (problem: P) => string,
  known: string | null = null,
): Promise<{ data: T } | { message: string }> {
  const failed = (error: unknown, message: string) => {
    if (message !== known) console.error(error);
    return { message };
  };
  try {
    const result = await answer;
    if (result.status === "ok") return { data: result.data };
    return failed(result.error, explain(result.error));
  } catch (error) {
    return failed(error, FAILED);
  }
}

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
      return "Eine Änderung ist noch nicht abgeschlossen. Schließe die Dateien dieser Klasse in " +
        "anderen Programmen. Fehlt ein Laufwerk, dann verbinde es wieder. Versuche es danach noch " +
        "einmal.";
    case "folderUnreadable":
      return `${problem.files.length === 1 ? "Dieser Ordner lässt" : "Diese Ordner lassen"} sich ` +
        `nicht öffnen: ${names(problem.files)}. Schließe ein fehlendes Laufwerk an ` +
        "und versuche es noch einmal.";
    case "folderOverlaps":
      return `Dieser Ordner überschneidet sich mit ${names(problem.files)} aus dieser Klasse. ` +
        "Wähle einen anderen Ordner.";
    case "alreadyRunning":
      return "Korrigio Agent ist schon geöffnet. Benutze das andere Fenster.";
    case "agentWorks":
      return "Der Agent arbeitet hier gerade. Warte, bis er fertig ist, oder halte ihn an.";
    case "notesFull":
      return "Hier ist kein Platz mehr für eine neue Zeile. Ändere oder lösche zuerst eine andere.";
    case "historyUnavailable":
      return "Die gespeicherten Fassungen und Chats lassen sich nicht laden. Starte die App noch " +
        "einmal.";
    case "noProgram":
      return "Für diese Datei gibt es auf deinem Computer kein passendes Programm.";
    // Also for what Tauri itself refuses, which is not one of the app's own problems.
    default:
      return FAILED;
  }
}

const UNSHOWN: Record<Unshown, string> = {
  unknownKind: "Diese Art von Datei lässt sich hier nicht zeigen.",
  locked: "Diese Datei ist mit einem Passwort geschützt und lässt sich hier nicht zeigen.",
  damaged: "Diese Datei lässt sich hier nicht zeigen. Vielleicht ist sie beschädigt.",
  tooLarge: "Diese Datei ist zu groß, um sie hier zu zeigen.",
  appFault: "Die App kann diese Datei gerade nicht zeigen.",
};

/** What the teacher reads in place of a document. */
export const explainUnshown = (reason: Unshown) => UNSHOWN[reason];

export const FAILED = "Das hat nicht geklappt. Versuche es noch einmal.";

/** „a“ ist … or „a“ und „b“ sind … */
function quote(files: string[]): string {
  return `${names(files)} ${files.length === 1 ? "ist" : "sind"}`;
}

const names = (files: string[]) =>
  new Intl.ListFormat("de").format(files.map((file) => `„${file}“`));

const AI_PROBLEMS: Record<AiProblem, string> = {
  keyStore: "Der Passwortspeicher deines Computers lässt sich nicht öffnen. Dort bewahrt " +
    "Korrigio Agent deinen Zugang auf. Entsperre ihn und versuche es noch einmal.",
  unreachable: "Der KI-Dienst ist nicht erreichbar. Prüfe deine Internetverbindung und versuche " +
    "es noch einmal.",
  overloaded: "Der KI-Dienst ist gerade gestört oder überlastet. Versuche es in ein paar Minuten " +
    "noch einmal.",
  rateLimited: "Das waren zu viele Anfragen in kurzer Zeit. Versuche es in ein paar Minuten noch " +
    "einmal.",
  limitReached: "Das Limit deines KI-Zugangs ist erreicht.",
  creditsUsedUp: "Dein Guthaben bei Google ist aufgebraucht. Lade es auf und versuche es dann " +
    "noch einmal.",
  keyRejected: "Google nimmt diesen Schlüssel nicht an. Kopiere ihn noch einmal oder erstelle " +
    "einen neuen.",
  billingNeeded:
    "Google verlangt für diesen Schlüssel eine Abrechnung. Richte sie bei Google ein " +
    "und verbinde den Schlüssel dann noch einmal.",
  notEligible:
    "Dieses ChatGPT-Konto lässt sich hier nicht nutzen. Du brauchst ein bezahltes Abo, " +
    "zum Beispiel Plus oder Pro, und musst bei der Anmeldung die Nutzung erlauben.",
  signInAgain: "Deine Anmeldung bei ChatGPT ist abgelaufen. Melde dich in den Einstellungen " +
    "noch einmal an.",
  signInFailed: "Die Anmeldung ist nicht abgeschlossen. Versuche es noch einmal.",
  otherAccount: "Das ist ein anderes ChatGPT-Konto als vorher. Trenne zuerst das alte Konto und " +
    "melde dich dann neu an.",
  notConnected: "Es ist keine KI verbunden. Verbinde deinen Zugang in den Einstellungen.",
  noBrowser: "Der Browser lässt sich nicht öffnen. Starte ihn selbst und versuche es noch einmal.",
  modelUnavailable: "Dein KI-Zugang enthält dieses Modell nicht.",
  effortUnavailable:
    "Dein KI-Zugang erlaubt diese Gründlichkeit mit diesem Modell nicht. Wähle eine andere.",
  searchUnavailable: "Die Suche im Internet ist mit deinem KI-Zugang nicht verfügbar.",
  searchNotInPlan: "Der kostenlose Zugang von Google kann nicht im Internet suchen.",
  cutOff: "Die Antwort ist zu lang geworden und bricht ab.",
  tooLong: "Dieser Chat ist für die KI zu lang geworden. Beginne einen neuen Chat.",
  blocked: "Der KI-Dienst lehnt diese Anfrage wegen ihres Inhalts ab.",
  // The teacher stopped it and needs no explanation.
  cancelled: "",
  failed: FAILED,
};

/** What the teacher reads when something with an AI service did not work. */
export function explainAi(problem: AiProblem): string {
  // Tauri itself can refuse with something else.
  return AI_PROBLEMS[problem] ?? FAILED;
}

/** What the teacher reads when the agent stopped before it was finished. */
export function explainPause(pause: Pause): string {
  switch (pause.kind) {
    case "stopped":
      return "Angehalten. Lass den Agenten weitermachen oder schreib ihm etwas Neues.";
    case "interrupted":
      return "Die App war geschlossen, bevor der Agent fertig war. Seine Arbeit ist noch da.";
    case "tooManySteps":
      return "Der Agent arbeitet schon sehr lange an dieser Aufgabe. Lass ihn weitermachen oder " +
        "schreib ihm, was du anders möchtest.";
    case "ai":
      return explainAi(pause.problem) +
        (pause.problem === "limitReached"
          ? " Was noch übrig ist, siehst du beim KI-Dienst. Der Chat und deine Dateien sind " +
            "gespeichert."
          : "");
    case "files":
      return explain(pause.problem);
  }
}
