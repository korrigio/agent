import {
  AudioLines,
  CalendarDays,
  Code,
  Download,
  ExternalLink,
  Image,
  Landmark,
  type LucideIcon,
  MessageCircle,
  Scale,
  Table2,
} from "lucide-react";
import { useEffect, useState } from "react";
import { type AboutApp_Serialize as About, commands, type Page } from "./bindings.ts";
import { WHICH_FOLDER } from "./FolderAdvice.tsx";
import { ask, explain, openPage } from "./problems.ts";
import { useAction } from "./useAction.ts";
import { type Fact, Facts, WHERE_CONTENT_GOES } from "./Welcome.tsx";

/**
 * Whom the app asks for something, except the AI services and the server for feedback, which the page names above. Whoever lets
 * the app contact anybody else adds it here.
 */
const CONTACTS: Fact[] = [
  {
    icon: Download,
    title: "GitHub",
    text: "Dort fragt die App beim Start und danach alle zwölf Stunden, ob es eine neue Version " +
      "gibt, und lädt sie, wenn du sie installieren möchtest. Von dir schickt sie nichts mit.",
  },
  {
    icon: CalendarDays,
    title: "OpenHolidays",
    text: "Von dort kommen Ferien und Feiertage, sobald du dein Bundesland gewählt hast. Die App " +
      "nennt dort nur dein Bundesland.",
  },
  {
    icon: Landmark,
    title: "Die Lehrplanseiten deines Bundeslandes",
    text: "Dort sucht und lädt die App Lehrpläne, aber nur, wenn du selbst danach suchst.",
  },
  {
    icon: Table2,
    title: "Dein Stundenplanprogramm",
    text: "Hast du den Link zu deinem Stundenplan eingetragen, dann liest die App ihn beim " +
      "Start und danach etwa alle vier Stunden.",
  },
  {
    icon: Image,
    title: "Wikimedia Commons",
    text:
      "Dort sucht der Agent von selbst, wenn er freie Bilder für dein Material braucht. Dabei " +
      "schickt die App die Suchwörter dorthin.",
  },
  {
    icon: AudioLines,
    title: "Hugging Face",
    text:
      "Von dieser Seite lädt die App einmal die Spracherkennung, wenn du sprechen statt tippen " +
      "möchtest, und einmal die Stimme, wenn du dir Antworten vorlesen lässt. Beides arbeitet dann auf deinem " +
      "Computer. Deine Aufnahmen und die vorgelesenen Texte werden dafür nicht verschickt, und die Aufnahmen " +
      "werden nicht gespeichert.",
  },
];

/** The most important ones of the parts that `notices/Lizenzen.txt` names, and what they do here. */
const PARTS: [name: string, work: string][] = [
  ["ONLYOFFICE", "wandelt Word- und PowerPoint-Dateien um, damit du sie in der App siehst."],
  ["hayro", "macht aus den Seiten von PDF-Dateien die Bilder, die du in der App siehst."],
  [
    "Python und Deno",
    "führen die kleinen Programme aus, die der Agent für dich schreibt, ohne Internet und getrennt " +
    "von deinen übrigen Dateien.",
  ],
  [
    "python-docx, python-pptx und openpyxl",
    "erstellen und ändern Dateien für Word, PowerPoint und Excel.",
  ],
  ["sherpa-onnx", "schreibt auf, was du sprichst."],
  ["KaTeX", "zeigt Formeln im Chat."],
];

const number = new Intl.NumberFormat("de");

type Action = {
  icon: LucideIcon;
  name: string;
  /** Returns why it had no effect, or nothing. */
  onClick: () => Promise<string | null>;
};

const page = (icon: LucideIcon, name: string, page: Page): Action => ({
  icon,
  name,
  onClick: () => openPage(page),
});

/** Buttons that belong together, and below them why the last click had no effect. */
function Actions({ actions }: { actions: Action[] }) {
  const { busy, problem, run } = useAction();
  return (
    <>
      <div className="actions">
        {actions.map(({ icon: Icon, name, onClick }) => (
          <button
            key={name}
            type="button"
            disabled={busy}
            onClick={() => void run(onClick)}
          >
            <Icon />
            {name}
          </button>
        ))}
      </div>
      {problem && <p role="alert">{problem}</p>}
    </>
  );
}

async function openLicences() {
  const result = await ask(commands.openLicences(), explain);
  return "message" in result ? result.message : null;
}

/** Says what a careful teacher wants to know about the app before they trust it. Every sentence has to be true in the code. */
export function AboutApp({ onFeedback }: { onFeedback: () => void }) {
  /** Nothing until it is read, or if that is not possible. The page is of use without it. */
  const [about, setAbout] = useState<About | null>(null);
  useEffect(() => {
    void ask(commands.aboutApp(), explain).then((result) => {
      if ("data" in result) setAbout(result.data);
    });
  }, []);
  return (
    <>
      <h3>Was ist Korrigio Agent?</h3>
      <p>
        Mit dieser App bereitest du deinen Unterricht mit einem KI-Agenten vor. Die App selbst
        kostet nichts, dein Zugang zur KI kann aber etwas kosten. Felix Beck entwickelt sie und auch
        Korrigio, das Lehrkräften beim Korrigieren hilft.
      </p>
      {about && <p>Du benutzt Version {about.version}.</p>}
      <Actions
        actions={[
          {
            icon: MessageCircle,
            name: "Felix etwas fragen",
            onClick: () => {
              onFeedback();
              return Promise.resolve(null);
            },
          },
          page(ExternalLink, "korrigio.de öffnen", "korrigio"),
        ]}
      />

      <h3>Was passiert mit meinen Dateien und Texten?</h3>
      <p>
        Deine Dateien liegen in deinen Ordnern und deine Chats auf diesem Computer.{" "}
        {WHERE_CONTENT_GOES}
      </p>
      <p>Was OpenAI, Google und SpaceXSI damit machen, steht auf ihren eigenen Seiten.</p>
      <Actions
        actions={[
          page(ExternalLink, "Datenschutz bei OpenAI", "openAiPrivacy"),
          page(ExternalLink, "Bedingungen von Google (Englisch)", "geminiTerms"),
          page(ExternalLink, "Datenschutz bei SpaceXSI (Englisch)", "grokPrivacy"),
        ]}
      />

      <h3>Was ist mit Schülerdaten?</h3>
      <p>
        Der Agent braucht keine. Auf deinem Computer öffnet er nur die Ordner, die zu deinen Klassen
        und Bereichen gehören, mit allen Unterordnern, und was du der App selbst gibst, zum Beispiel
        Fotos im Chat oder Vorlagen. {WHICH_FOLDER}
      </p>
      <p>
        Namen von Schülern gehören auch nicht in den Chat und nicht in Fotos und Dateien, die du
        hinzufügst. Denn auch das geht an die KI. Die App sucht nicht nach Namen und warnt dich
        nicht. Darauf achtest du selbst.
      </p>

      <h3>Was sieht der Entwickler davon?</h3>
      <p>
        Nichts, was du ihm nicht selbst schickst. Die App braucht kein Konto bei Korrigio und
        enthält weder Statistik noch Werbung. Nur dein Feedback kommt bei Felix an, zusammen mit der
        Version der App und deinem Betriebssystem. Manchmal schlägt dir der Agent eine Meldung vor:
        Du kannst sie ganz lesen, und erst dein Klick schickt sie ab.
      </p>

      <h3>Mit wem verbindet sich die App sonst noch?</h3>
      <Facts facts={CONTACTS} />

      <h3>Was heißt „freie Software“?</h3>
      <p>
        Jeder darf nachlesen, wie die App gemacht ist, und sie unter derselben Lizenz verändern und
        weitergeben. So können Fachleute auch prüfen, ob stimmt, was hier steht.
      </p>
      <Actions actions={[page(Code, "Quelltext der App ansehen", "sourceCode")]} />

      <h3>Was steckt in der App?</h3>
      <p>Die App nutzt Programme, die andere frei zur Verfügung stellen. Die wichtigsten sind:</p>
      <ul className="parts">
        {PARTS.map(([name, work]) => (
          <li key={name}>
            <strong>{name}</strong> {work}
          </li>
        ))}
      </ul>
      <p>
        Dazu kommen viele kleine Bausteine. Ihre Lizenzen verlangen, dass die App die Lizenztexte
        mitliefert.
        {about?.parts
          ? ` Die ganze Liste nennt ${
            number.format(about.parts)
          } Teile, für Windows, macOS und Linux zusammen.`
          : null}
      </p>
      <Actions
        actions={[{ icon: Scale, name: "Alle Lizenztexte öffnen", onClick: openLicences }]}
      />
      <small>Das ist ein sehr langer Text, größtenteils auf Englisch.</small>
    </>
  );
}
