import {
  type AiProblem,
  type BackupProblem_Serialize as BackupProblem,
  commands,
  type DictationProblem,
  type FeedbackProblem,
  type LessonProblem,
  type LoadProblem,
  type Page,
  type Pause,
  type Problem,
  type ReadingProblem,
  type Refusal,
  type Refused,
  type Unshown,
  type UpdateProblem,
} from "./bindings.ts";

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

/** Opens a web page in the browser. Returns why it did not open, or nothing. */
export async function openPage(page: Page): Promise<string | null> {
  const result = await ask(commands.openPage(page), explainAi);
  return "message" in result ? result.message : null;
}

/** Opens a file in its program or shows it in its folder. Returns why this did not work, or nothing. */
export async function openFile(classId: number, path: string): Promise<string | null> {
  const result = await ask(commands.openFile(classId, path), explain);
  return "message" in result ? result.message : null;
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
    case "tooLarge":
      return `${quote(problem.files)} zu groß. Die App kann nur Dateien bis 256 MB speichern.`;
    case "noSpace":
      return "Dafür ist auf dem Laufwerk nicht genug Platz. Lösche etwas und versuche es noch einmal.";
    case "unfinished":
      return "Eine Änderung ist noch nicht abgeschlossen. Schließe deine Dateien in " +
        "anderen Programmen. Fehlt ein Laufwerk, dann verbinde es wieder. Versuche es danach noch " +
        "einmal.";
    case "folderUnreadable":
      return `${problem.files.length === 1 ? "Dieser Ordner lässt" : "Diese Ordner lassen"} sich ` +
        `nicht öffnen: ${names(problem.files)}. Schließe ein fehlendes Laufwerk an ` +
        "und versuche es noch einmal.";
    case "folderOverlaps":
      return `Dieser Ordner überschneidet sich mit ${names(problem.files)}. ` +
        "Wähle einen anderen Ordner.";
    case "otherFolder":
      return `In diesem Ordner liegt keine der Dateien, die der Agent in ${names(problem.files)} ` +
        "schon bearbeitet hat. Wähle den Ordner, in dem sie jetzt liegen.";
    case "noFolderBeside":
      return `Neben ${names(problem.files)} kann die App keinen Ordner anlegen. Wähle hier einen ` +
        "Ordner, den eine der Klassen schon hat.";
    case "noNewFolder":
      return "Die App kann in deinen Dokumenten keinen Ordner anlegen. Lege selbst einen an und wähle ihn " +
        "mit „Ordner auswählen“.";
    case "alreadyRunning":
      return "Korrigio Agent ist schon geöffnet. Benutze das andere Fenster.";
    case "agentWorks":
      return "Der Agent arbeitet hier gerade. Warte, bis er fertig ist, oder halte ihn an.";
    case "notesFull":
      return "Hier ist kein Platz mehr für eine neue Zeile. Ändere oder lösche zuerst eine andere.";
    case "chatFull":
      return "Dieser Chat hat keinen Platz mehr dafür. Nimm Dateien aus der Nachricht oder beginne " +
        "einen neuen Chat.";
    // See `MAX_FILES` in `src-tauri/src/agent/added.rs` and `MAX_PLACES` in `src/places.ts`.
    case "messageFull":
      return "Eine Nachricht kann höchstens 10 Dateien und 10 markierte Stellen haben. Nimm einige " +
        "heraus und schick sie danach.";
    case "calendarUnavailable":
      return "Der Kalender lässt sich gerade nicht öffnen. Starte die App noch einmal. Alles andere " +
        "funktioniert ohne ihn.";
    case "eventChanged":
      return "Dieser Termin wurde inzwischen geändert oder gelöscht. Es wurde nichts überschrieben. " +
        "Sieh im Kalender nach.";
    case "eventInvalid":
      return "So geht der Termin nicht. Prüfe den Titel, die Tage und die Uhrzeiten.";
    case "todoChanged":
      return "Dieser Eintrag wurde inzwischen geändert oder gelöscht. Es wurde nichts überschrieben. Die Liste " +
        "zeigt ihn jetzt so, wie er ist.";
    case "todoInvalid":
      return "So geht das nicht. Schreib in einer Zeile mit höchstens 200 Zeichen, was zu erledigen ist, und prüfe " +
        "den Tag und die Stunde.";
    case "lessonGone":
      return "Diese Stunde gibt es im Stundenplan nicht mehr. Es wurde nichts geändert.";
    case "lessonInvalid":
      return "So geht die Stunde nicht. Prüfe den Tag, die Uhrzeiten und den Raum.";
    case "planChanged":
      return "Der Plan wurde inzwischen geändert, zum Beispiel in einem Chat. Hier steht er jetzt so, wie er " +
        "ist. Versuche es noch einmal.";
    case "planInvalid":
      return "So geht der Plan nicht. Prüfe den Titel und die Zahl der Stunden.";
    case "noClipboard":
      return "Die Zwischenablage lässt sich gerade nicht lesen. Speichere das Bild als Datei und " +
        "füge es mit der Büroklammer hinzu.";
    case "historyUnavailable":
      return "Die gespeicherten Fassungen und Chats lassen sich nicht laden. Starte die App noch " +
        "einmal. Hilft das nicht, dann hole sie in den Einstellungen aus einer Sicherung zurück.";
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

/** Why files were not added, as a sentence after their names. The limits are in `src-tauri/src/agent/added.rs`. */
const REFUSALS: Record<Refusal, string> = {
  tooMany: "In eine Nachricht passen höchstens 10 Dateien.",
  tooLarge: "Das ist zu groß. Eine Datei darf höchstens 50 MB haben.",
  tooLargeTogether: "Alle Dateien eines Chats zusammen dürfen höchstens 100 MB haben.",
  folder: "Das ist ein Ordner. Füge die Dateien darin einzeln hinzu.",
  empty: "Darin steht nichts.",
  heic: "Das Format HEIC kann die App nicht lesen. Speichere das Foto als JPG und füge es noch " +
    "einmal hinzu. Am iPhone stellst du unter „Kamera“ und „Formate“ auf „Maximale " +
    "Kompatibilität“, dann sind neue Fotos JPG.",
  recording: "Videos und Tonaufnahmen kann der Agent nicht ansehen oder anhören.",
  locked: "Ein Passwort schützt den Inhalt. Entferne es und füge die Datei noch einmal hinzu.",
  damaged: "Der Inhalt lässt sich nicht lesen. Vielleicht ist er beschädigt.",
  unreadable: "Der Computer gibt den Inhalt nicht her. Speichere die Datei zuerst bei dir.",
  lesson: "Das ist Material von Kollegen aus Korrigio Agent. Öffne es auf der Startseite mit " +
    "„Material von Kollegen öffnen“.",
  keepsNames: "Aus dieser Art von Datei kann die App den Namen des Verfassers nicht entfernen. " +
    "Speichere sie zum Beispiel als Word-Datei (.docx) oder als PDF.",
};

/** What the teacher reads about files that were not added, each reason once. */
export function explainRefused(refused: Refused[]): string[] {
  const reasons = [...new Set(refused.map(({ reason }) => reason))];
  return reasons.map((reason) => {
    const files = refused.filter((one) => one.reason === reason).map(({ name }) => name);
    return `Nicht hinzugefügt: ${names(files)}. ${REFUSALS[reason]}`;
  });
}

export const FAILED = "Das hat nicht geklappt. Versuche es noch einmal.";

/** After an answer was not copied, whatever the reason. */
export const NOT_COPIED =
  "Das Kopieren hat nicht geklappt. Versuche es noch einmal, oder markiere den " +
  "Text mit der Maus und kopiere ihn so.";

/** „a“ ist … or „a“ und „b“ sind … */
function quote(files: string[]): string {
  return `${names(files)} ${files.length === 1 ? "ist" : "sind"}`;
}

const names = (files: string[]) =>
  new Intl.ListFormat("de").format(files.map((file) => `„${file}“`));

const AI_PROBLEMS: Record<AiProblem, string> = {
  keyStore: "Der Passwortspeicher deines Computers lässt sich nicht öffnen. Dort bewahrt " +
    "Korrigio Agent deinen Zugang auf. Entsperre ihn und versuche es noch einmal.",
  unreachable:
    "Die KI ist nicht erreichbar. Prüfe deine Internetverbindung und bei einem eigenen " +
    "Modell, ob der Server läuft. Versuche es dann noch einmal.",
  overloaded: "Der KI-Dienst ist gerade gestört oder überlastet. Versuche es in ein paar Minuten " +
    "noch einmal.",
  rateLimited: "Das waren zu viele Anfragen in kurzer Zeit. Versuche es in ein paar Minuten noch " +
    "einmal.",
  limitReached: "Das Limit deines KI-Zugangs ist erreicht.",
  creditsUsedUp:
    "Dein Guthaben beim KI-Dienst ist aufgebraucht. Lade es auf und versuche es dann " +
    "noch einmal.",
  keyRejected:
    "Der KI-Dienst nimmt diesen Schlüssel nicht an. Kopiere ihn noch einmal oder erstelle " +
    "einen neuen.",
  billingNeeded:
    "Google verlangt für diesen Schlüssel eine Abrechnung. Richte sie bei Google ein " +
    "und verbinde den Schlüssel dann noch einmal.",
  notEligible:
    "Dieses Konto lässt sich hier nicht nutzen. Du brauchst ein bezahltes Abo, zum Beispiel " +
    "ChatGPT Plus oder SuperGrok, und musst bei der Anmeldung die Nutzung erlauben.",
  signInAgain: "Deine Anmeldung beim KI-Dienst ist abgelaufen. Melde dich in den Einstellungen " +
    "noch einmal an.",
  signInFailed: "Die Anmeldung ist nicht abgeschlossen. Versuche es noch einmal.",
  otherAccount: "Das ist ein anderes Konto als vorher. Trenne zuerst das alte Konto und " +
    "melde dich dann neu an.",
  notConnected: "Es ist keine KI verbunden. Verbinde deinen Zugang in den Einstellungen.",
  noBrowser: "Der Browser lässt sich nicht öffnen. Starte ihn selbst und versuche es noch einmal.",
  modelUnavailable: "Dein KI-Zugang enthält dieses Modell nicht.",
  effortUnavailable:
    "Dein KI-Zugang erlaubt diese Gründlichkeit mit diesem Modell nicht. Wähle eine andere.",
  searchUnavailable: "Die Suche im Internet ist mit deinem KI-Zugang nicht verfügbar.",
  searchNotInPlan: "Der kostenlose Zugang von Google kann nicht im Internet suchen.",
  addressInvalid:
    "Unter dieser Adresse antwortet kein passender Server. Prüfe sie. Oft endet sie auf „/v1“.",
  noToolCalls:
    "Dieses Modell kann keine Werkzeuge benutzen. Ohne sie kann der Agent keine Dateien lesen " +
    "oder erstellen. Nimm ein Modell mit „Tool Calling“ und schalte es auf deinem Server ein, falls nötig.",
  contextTooSmall:
    "Das Modell liest zu wenig auf einmal. Stelle auf deinem Server eine Kontextlänge von " +
    "mindestens 32.000 Token ein und versuche es noch einmal.",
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

/** Where the teacher allows the microphone. */
function allowMicrophone(): string {
  const { userAgent } = navigator;
  if (userAgent.includes("Windows")) {
    return "Öffne in den Einstellungen von Windows „Datenschutz und Sicherheit“ und „Mikrofon“ und " +
      "erlaube dort Desktop-Apps den Zugriff.";
  }
  if (userAgent.includes("Mac")) {
    return "Öffne in den Systemeinstellungen „Datenschutz & Sicherheit“ und „Mikrofon“ und schalte " +
      "Korrigio Agent dort ein.";
  }
  return "Erlaube ihr das Mikrofon in den Einstellungen deines Computers.";
}

const DICTATION_PROBLEMS: Record<DictationProblem, string> = {
  noModel: "Die Spracherkennung ist noch nicht geladen.",
  noMicrophone: "Die App findet kein Mikrofon. Schließe eines an oder wähle es in den " +
    "Klangeinstellungen deines Computers aus.",
  notAllowed: "Die App darf dein Mikrofon nicht benutzen. ",
  nothingHeard:
    "Es war nichts zu hören. Prüfe in den Klangeinstellungen deines Computers, ob das " +
    "richtige Mikrofon ausgewählt ist.",
  microphoneLost:
    "Die Verbindung zum Mikrofon ist abgebrochen. Der Text geht bis zu dieser Stelle.",
  timeOver:
    "Eine Aufnahme dauert höchstens 15 Minuten. Der Text geht bis zu dieser Stelle. Klicke " +
    "noch einmal auf das Mikrofon, um weiterzusprechen.",
  incomplete: "Ein Teil deiner Aufnahme ließ sich nicht aufschreiben. An dieser Stelle steht […].",
  failed: "Deine Aufnahme ließ sich nicht aufschreiben. Versuche es noch einmal.",
};

/** What the teacher reads when speaking did not work. The longest time is in `src-tauri/src/speech/record.rs`. */
export function explainDictation(problem: DictationProblem): string {
  const text = DICTATION_PROBLEMS[problem] ?? FAILED;
  return problem === "notAllowed" ? text + allowMicrophone() : text;
}

const READING_PROBLEMS: Record<ReadingProblem, string> = {
  noVoice: "Die Stimme ist noch nicht geladen.",
  noLoudspeaker:
    "Die App findet keinen Lautsprecher. Schließe einen an oder wähle ihn in den Klangeinstellungen deines " +
    "Computers aus.",
  failed: "Die Antwort ließ sich nicht vorlesen. Versuche es noch einmal.",
};

/** What the teacher reads when an answer was not read to its end. */
export const explainReading = (problem: ReadingProblem) => READING_PROBLEMS[problem] ?? FAILED;

const FEEDBACK_PROBLEMS: Record<FeedbackProblem, string> = {
  tooShort: "Schreib bitte mindestens 10 Zeichen.",
  tooLong: "Deine Nachricht ist zu lang. Sie darf höchstens 5000 Zeichen haben.",
  emailInvalid: "Diese E-Mail-Adresse stimmt so nicht. Prüfe sie oder lass das Feld leer.",
  offline: "Die Verbindung hat nicht geklappt. Prüfe deine Internetverbindung und sende die " +
    "Nachricht noch einmal. Sie kommt dadurch nicht doppelt an.",
  tooMany: "Es sind gerade zu viele Nachrichten angekommen. Versuche es später oder morgen noch " +
    "einmal. Dein Text bleibt hier stehen, bis du die App schließt.",
  refused: "Der Server hat die Nachricht so nicht angenommen. Ändere den Text oder nimm das Bild " +
    "heraus und versuche es noch einmal.",
  unavailable:
    "Der Server nimmt gerade keine Nachrichten an. Versuche es später noch einmal. Dein " +
    "Text bleibt hier stehen, bis du die App schließt.",
  pictureTooLarge: "Dieses Bild ist zu groß. Nimm ein kleineres oder einen Screenshot.",
  notAPicture: "Das ist kein Bild, das die App lesen kann. Nimm eines als PNG oder JPEG.",
  unreadable: "Dieses Bild lässt sich nicht öffnen. Wähle ein anderes.",
  noClipboard:
    "Die Zwischenablage lässt sich gerade nicht lesen. Speichere das Bild als Datei und " +
    "wähle es dann aus.",
  noScreenshot:
    "Der Screenshot hat nicht geklappt. Mach selbst einen mit deinem Computer und wähle " +
    "ihn als Bild aus.",
  failed: FAILED,
};

/** What the teacher reads when a message to Felix was not sent or a picture was not added to it. */
export const explainFeedback = (problem: FeedbackProblem) => FEEDBACK_PROBLEMS[problem] ?? FAILED;

const LOAD_PROBLEMS: Record<LoadProblem, string> = {
  unreachable:
    "Die Verbindung ist abgebrochen. Prüfe deine Internetverbindung. Was schon geladen " +
    "ist, bleibt erhalten.",
  changed: "Es ist etwas anderes angekommen als erwartet. Die App hat es gelöscht. Versuche es " +
    "später noch einmal.",
  diskFull: "Auf deinem Computer ist nicht genug Platz. Lösche etwas und versuche es noch einmal.",
  // The teacher stopped it and needs no explanation.
  stopped: "",
  failed: FAILED,
};

/** What the teacher reads when what they need to speak or to listen was not loaded. */
export const explainLoading = (problem: LoadProblem): string => LOAD_PROBLEMS[problem] ?? FAILED;

/** What the teacher reads when a backup was not saved or not restored. */
export function explainUpdate(problem: UpdateProblem): string {
  switch (problem.kind) {
    case "offline":
      return "Die neue Version lässt sich gerade nicht laden. Prüfe deine Internetverbindung und versuche es " +
        "noch einmal.";
    case "damaged":
      return "Die geladene Datei ist nicht die echte neue Version. Sie wurde nicht installiert. Versuche es später " +
        "noch einmal.";
    case "notInstalled":
      return "Die neue Version ließ sich nicht installieren. Du kannst mit dieser hier weiterarbeiten und es " +
        "später noch einmal versuchen.";
    case "app":
      return problem.detail.kind === "agentWorks"
        ? "Der Agent arbeitet gerade in einem Chat. Warte, bis er fertig ist, oder halte ihn an."
        : explain(problem.detail);
    default:
      return FAILED;
  }
}

export function explainBackup(problem: BackupProblem): string {
  switch (problem.kind) {
    case "noSpace":
      return "Dafür ist auf dem Laufwerk nicht genug Platz, oder es nimmt so große Dateien nicht an. Es " +
        "wurde nichts geändert. Schaffe Platz oder nimm ein anderes Laufwerk.";
    case "badPlace":
      return problem.detail === null
        ? "Das ist der eigene Ordner der App. Wähle einen anderen Ort für die Sicherung."
        : `Dieser Ordner gehört zu „${problem.detail}“. Dort könnten der Agent und alle, die den ` +
          "Ordner mitbenutzen, deine Chats lesen. Wähle einen anderen Ort für die Sicherung.";
    case "foreign":
      return "Diese Datei ist keine Sicherung von Korrigio Agent. Der Name einer Sicherung endet auf " +
        "„.korrigio“.";
    case "damaged":
      return "Diese Sicherung ist unvollständig oder beschädigt. Es wurde nichts geändert. Kopiere sie noch " +
        "einmal von dort, wo du sie gespeichert hast, oder nimm eine andere.";
    case "newer":
      return "Diese Sicherung stammt von einer neueren Version von Korrigio Agent. Installiere zuerst die " +
        "neueste Version und versuche es dann noch einmal.";
    case "app":
      return problem.detail.kind === "agentWorks"
        ? "Der Agent arbeitet gerade in einem Chat. Warte, bis er fertig ist, oder halte ihn an."
        : explain(problem.detail);
    default:
      return FAILED;
  }
}

/** What the teacher reads when the file of a colleague was not opened. */
export function explainLesson(problem: LessonProblem): string {
  switch (problem.kind) {
    case "foreign":
      return "Diese Datei kommt nicht aus Korrigio Agent, oder sie ist beschädigt. Ist es ein Ordner, " +
        "dann mach zuerst wieder eine ZIP-Datei daraus.";
    case "damaged":
      return "Diese ZIP-Datei ist unvollständig, oder jemand hat sie verändert. Lass sie dir noch einmal " +
        "schicken.";
    case "newer":
      return "Diese Datei stammt von einer neueren Version von Korrigio Agent. Installiere zuerst die " +
        "neueste Version und versuche es dann noch einmal.";
    case "tooLarge":
      return "Diese Datei ist zu groß. Der Inhalt darf zusammen höchstens 100 MB haben.";
    case "several":
      return "Das sind mehrere Dateien. Öffne eine nach der anderen.";
    case "files":
      return explainRefused(problem.detail).join(" ");
    case "app":
      return explain(problem.detail);
    default:
      return FAILED;
  }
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
