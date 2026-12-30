import {
  ChevronRight,
  CircleCheck,
  FolderOpen,
  FolderPlus,
  type LucideIcon,
  Send,
  Undo2,
} from "lucide-react";
import { type ReactNode, useState } from "react";
import { ABOUT_AGENTS, AboutAgents } from "./AboutAgents.tsx";
import { Accounts, type AccountsProps, FROM_ALL_CLASSES, WITH } from "./Accounts.tsx";
import { RestoreBackup } from "./Backup.tsx";
import { BeginTalk, type TalkProps } from "./BeginTalk.tsx";
import type { Class_Serialize as Class, Service } from "./bindings.ts";
import { FolderAdvice } from "./FolderAdvice.tsx";
import type { Backup } from "./useBackup.ts";

/** Says who gets what the teacher writes and has. */
export const WHERE_CONTENT_GOES =
  "Die KI läuft bei OpenAI (ChatGPT), bei Google (Gemini) oder auf dem Server, den du für ein eigenes Modell einträgst. " +
  "Sie bekommt alles, was der Agent für seine Arbeit braucht. " +
  "Dazu gehören deine Nachrichten, die Dateien und Fotos, die er ansieht, kurze Stellen aus deinen Dateien, wenn er darin sucht, was in anderen Chats der Klasse oder des Bereichs steht, wenn er dort nachsieht, was er sich über dich und die Klasse oder den Bereich gemerkt hat, " +
  "die Termine daraus, was du dafür zu erledigen hast, die Stunden der Klasse mit dem, was du über sie schreibst, dein Plan für ihr Schuljahr, " +
  "der Name einer anderen Klasse oder eines Bereichs mit demselben Ordner, und seine Suchanfragen im Internet. " +
  FROM_ALL_CLASSES;

export type Fact = { icon: LucideIcon; title: string; text: string };

/** What a teacher has to know before the agent begins: what it can reach, what can be undone and where their content goes. */
const FACTS: Fact[] = [
  {
    icon: FolderOpen,
    title: "Der Agent arbeitet nur in deinen Ordnern",
    text:
      "Für jede Klasse und jeden Bereich wählst du einen Ordner. Dort und in den Unterordnern liest er dein Material, und " +
      "dort speichert er neue Dateien. Andere Ordner kann er nicht öffnen. Klassenlisten, Noten und " +
      "Schülerarbeiten gehören deshalb nicht in diesen Ordner.",
  },
  {
    icon: Undo2,
    title: "Du kannst jede Änderung zurücknehmen",
    text:
      "Die App hebt frühere Fassungen deiner Dateien 400 Tage lang auf. Gefällt dir eine Änderung " +
      "des Agenten nicht, dann machst du sie rückgängig.",
  },
  {
    icon: Send,
    title: "Deine Inhalte gehen an die KI, die du verbindest",
    text: WHERE_CONTENT_GOES,
  },
];

export function Facts({ facts }: { facts: Fact[] }) {
  return (
    <ul className="facts">
      {facts.map(({ icon: Icon, title, text }) => (
        <li key={title}>
          <Icon />
          <div>
            <strong>{title}</strong>
            <p>{text}</p>
          </div>
        </li>
      ))}
    </ul>
  );
}

function Explanation({ children }: {
  /** What an agent is. It stands where the word is used first. */
  children: ReactNode;
}) {
  return (
    <>
      <p>
        Hier bereitest du deinen Unterricht mit einem KI-Agenten vor. Ihr besprecht das Ziel und die
        Idee, und der Agent erstellt die Dateien, die du dafür brauchst.
      </p>
      {children}
      <Facts facts={FACTS} />
    </>
  );
}

/** The explanation, whenever the teacher wants to read it again. */
export function Help({ onAbout }: {
  /** Leads to what the app is and whom it contacts. */
  onAbout: () => void;
}) {
  return (
    <div className="page">
      <h1>So funktioniert's</h1>
      <Explanation>
        <section className="about-agents" aria-labelledby="about-agents">
          <h2 id="about-agents">{ABOUT_AGENTS}</h2>
          <AboutAgents />
        </section>
      </Explanation>
      <p>
        Wer die App entwickelt und mit wem sie sich verbindet, steht unter{" "}
        <button type="button" className="link" onClick={onAbout}>Über die App</button>.
      </p>
    </div>
  );
}

/** The first start: the explanation and the steps until the first chat can begin. */
export function Welcome({ accounts, connected, classes, busy, talk, backup, ...actions }: {
  accounts: AccountsProps;
  connected: Service[];
  classes: Class[];
  busy: boolean;
  /** Nothing without a connected AI. */
  talk: TalkProps | null;
  backup: Backup;
  onChooseFolder: () => void;
  /** The teacher does not want to talk now. */
  onDone: () => void;
}) {
  const { onChooseFolder, onDone } = actions;
  const [withoutFolder, setWithoutFolder] = useState(false);
  const list = new Intl.ListFormat("de");
  const hasAi = connected.length > 0;
  const folder = classes.length > 0
    ? `Eingerichtet: ${list.format(classes.map(nameOfClass))}`
    : withoutFolder && "Erst einmal ohne Ordner";
  return (
    <div className="page">
      <h1>Willkommen bei Korrigio Agent</h1>
      <Explanation>
        <details className="about-agents">
          <summary>
            <ChevronRight />
            {ABOUT_AGENTS}
          </summary>
          <AboutAgents />
        </details>
      </Explanation>
      <section className="moving" aria-labelledby="moving">
        <h2 id="moving">Hast du schon eine Sicherung?</h2>
        <p>
          Hast du Korrigio Agent auf einem anderen Computer benutzt, dann hole deine Klassen, Chats
          und Termine zurück.
        </p>
        <RestoreBackup backup={backup} />
      </section>
      <h2>In drei Schritten geht es los</h2>
      <ol className="first-steps">
        <FirstStep
          title="KI verbinden"
          done={hasAi && `Verbunden mit ${list.format(connected.map((one) => WITH[one]))}`}
        >
          <Accounts {...accounts} />
        </FirstStep>
        <FirstStep
          title="Ordner auswählen"
          done={folder}
        >
          <p>
            Der Agent braucht einen Ordner mit deinem Material für eine Klasse. Du hast noch keinen?
            Dann lege gleich im nächsten Fenster einen neuen an.
          </p>
          <FolderAdvice />
          {hasAi && (
            <div className="actions">
              <button type="button" className="primary" onClick={onChooseFolder} disabled={busy}>
                <FolderPlus />Ordner auswählen
              </button>
              <button type="button" onClick={() => setWithoutFolder(true)} disabled={busy}>
                Erst einmal ohne Ordner
              </button>
            </div>
          )}
        </FirstStep>
        <FirstStep title="Kennenlernen, wenn du magst" done={false}>
          <p>
            Der Agent stellt dir ein paar kurze Fragen, zum Beispiel zu deiner Schulart und wie du
            gern unterrichtest. Dann weiß er das in jedem Chat. Du kannst jede Frage überspringen
            und jederzeit aufhören.
          </p>
          {talk && folder !== false && <BeginTalk classId={null} {...talk} onDecline={onDone} />}
        </FirstStep>
      </ol>
    </div>
  );
}

const nameOfClass = ({ name }: Class) => name;

function FirstStep({ title, done, children }: {
  title: string;
  /** How it ended, as soon as it is done. */
  done: string | false;
  /** What there is to do until then. */
  children: ReactNode;
}) {
  return (
    <li>
      <h3>{title}</h3>
      {done === false ? children : (
        <p className="connected">
          <CircleCheck />
          <span>{done}</span>
        </p>
      )}
    </li>
  );
}
