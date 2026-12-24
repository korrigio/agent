import { CircleCheck, FolderOpen, FolderPlus, type LucideIcon, Send, Undo2 } from "lucide-react";
import type { ReactNode } from "react";
import { Accounts, type AccountsProps, NAMES } from "./Accounts.tsx";
import type { Class_Serialize as Class, Service } from "./bindings.ts";

/** What a teacher has to know before the agent begins: what it can reach, what can be undone and where their content goes. */
const FACTS: { icon: LucideIcon; title: string; text: string }[] = [
  {
    icon: FolderOpen,
    title: "Der Agent arbeitet nur in deinen Ordnern",
    text:
      "Für jede Klasse wählst du einen Ordner. Dort liest er dein Material, und dort speichert " +
      "er neue Dateien. Andere Ordner kann er nicht öffnen.",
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
    title: "Deine Inhalte gehen an OpenAI oder Google",
    text:
      "Die KI läuft nicht auf deinem Computer. Deine Nachrichten, alles, was der Agent liest, " +
      "und seine Suchanfragen im Internet gehen bei ChatGPT an OpenAI und bei Gemini an Google.",
  },
];

function Explanation() {
  return (
    <>
      <p>
        Hier bereitest du deinen Unterricht mit einem KI-Agenten vor. Ihr besprecht das Ziel und die
        Idee, und der Agent erstellt die Dateien, die du dafür brauchst.
      </p>
      <ul className="facts">
        {FACTS.map(({ icon: Icon, title, text }) => (
          <li key={title}>
            <Icon />
            <div>
              <strong>{title}</strong>
              <p>{text}</p>
            </div>
          </li>
        ))}
      </ul>
    </>
  );
}

/** The explanation, whenever the teacher wants to read it again. */
export function Help() {
  return (
    <div className="page">
      <h1>So funktioniert's</h1>
      <Explanation />
    </div>
  );
}

/** The first start: the explanation and the steps until the first chat can begin. */
export function Welcome({ accounts, connected, classes, busy, onChooseFolder, onSkipFolder }: {
  accounts: AccountsProps;
  connected: Service[];
  classes: Class[];
  busy: boolean;
  onChooseFolder: () => void;
  onSkipFolder: () => void;
}) {
  const list = new Intl.ListFormat("de");
  const hasAi = connected.length > 0;
  return (
    <div className="page">
      <h1>Willkommen bei Korrigio Agent</h1>
      <Explanation />
      <h2>In zwei Schritten geht es los</h2>
      <ol className="first-steps">
        <FirstStep
          title="KI verbinden"
          done={hasAi && `Verbunden mit ${list.format(connected.map((one) => NAMES[one]))}`}
        >
          <Accounts {...accounts} />
        </FirstStep>
        <FirstStep
          title="Ordner auswählen"
          done={classes.length > 0 && `Eingerichtet: ${list.format(classes.map(nameOfClass))}`}
        >
          <p>
            Wähle den Ordner, in dem dein Material für eine Klasse liegt. Du hast noch keinen? Dann
            lege gleich im nächsten Fenster einen neuen an.
          </p>
          {hasAi && (
            <div className="actions">
              <button type="button" className="primary" onClick={onChooseFolder} disabled={busy}>
                <FolderPlus />Ordner auswählen
              </button>
              <button type="button" onClick={onSkipFolder} disabled={busy}>
                Erst einmal ohne Ordner
              </button>
            </div>
          )}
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
