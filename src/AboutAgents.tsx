import {
  ArrowRight,
  ChevronRight,
  ClipboardList,
  FileCheck,
  FilePlus,
  FileSearch,
  FileText,
  FolderOpen,
  type LucideIcon,
  MessageCircleQuestionMark,
  Sparkles,
} from "lucide-react";

export const ABOUT_AGENTS = "Was ist ein KI-Agent?";

/** What an agent does until the result is good, in the order of the circle. Its style is made for three. */
const WORK: [icon: LucideIcon, name: string][] = [
  [FolderOpen, "Material lesen"],
  [FilePlus, "Datei erstellen"],
  [FileSearch, "Ergebnis prüfen"],
];

/** Explains the difference to a chat with an AI, which is all that many teachers know. */
export function AboutAgents() {
  return (
    <>
      <p>
        Im normalen Chat mit einer KI stellst du eine Frage und bekommst einen Text. Den Rest machst
        du selbst: kopieren, in Word einfügen, formatieren.
      </p>
      <p>
        Ein KI-Agent nutzt dieselbe KI, aber er kann auch handeln: Er liest dein Material, erstellt
        die Dateien, sieht sich das Ergebnis an und verbessert es. Du sagst, was du brauchst, und
        entscheidest.
      </p>
      <Picture />
      <p>
        <strong>Kurz gesagt: Ein KI-Chat antwortet. Ein KI-Agent arbeitet.</strong>
      </p>
      <p>
        Auch ein Agent macht Fehler. Sieh dir das Ergebnis an, bevor du es im Unterricht verwendest.
      </p>
    </>
  );
}

/** The same in two rows. A screen reader gets one text for all of it. */
function Picture() {
  return (
    <div
      role="img"
      aria-label={"KI-Chat: Du stellst eine Frage, die KI antwortet mit einem Text. KI-Agent: Du gibst einen " +
        "Auftrag, die KI liest Material, erstellt eine Datei und prüft das Ergebnis, wenn nötig mehrmals. " +
        "Dann bekommst du die fertige Datei."}
    >
      <div className="agent-picture" aria-hidden>
        <strong>KI-Chat</strong>
        <div className="way">
          <Step icon={MessageCircleQuestionMark} name="Frage" />
          <ArrowRight />
          <Step icon={Sparkles} name="KI" />
          <ArrowRight />
          <Step icon={FileText} name="Text" />
        </div>
        <strong>KI-Agent</strong>
        <div className="way">
          <Step icon={ClipboardList} name="Auftrag" />
          <ArrowRight />
          <Step icon={Sparkles} name="KI" />
          <ArrowRight />
          <div className="circle">
            {WORK.map(([icon, name]) => <Step key={name} icon={icon} name={name} />)}
            {WORK.map(([, name]) => <ChevronRight key={name} />)}
          </div>
          <ArrowRight />
          <Step icon={FileCheck} name="Fertige Datei" />
        </div>
      </div>
    </div>
  );
}

function Step({ icon: Icon, name }: { icon: LucideIcon; name: string }) {
  return (
    <span className="step">
      <Icon />
      {name}
    </span>
  );
}
