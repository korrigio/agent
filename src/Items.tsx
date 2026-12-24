import {
  BookmarkCheck,
  BookOpen,
  Eraser,
  Eye,
  FileCheck,
  FileDiff,
  FolderSearch,
  FolderTree,
  GlobeOff,
  ImageDown,
  Images,
  ListChecks,
  type LucideIcon,
  NotebookPen,
  Wrench,
} from "lucide-react";
import type { ReactNode } from "react";
import ReactMarkdown from "react-markdown";
import remarkGfm from "remark-gfm";
import type { Item_Serialize as Item, Source } from "./bindings.ts";
import { FileIcon } from "./FileIcon.tsx";
import { nameOf } from "./Files.tsx";
import { carriedOut, Plan } from "./Plan.tsx";

type OpenLink = (address: string) => void;
/** Nothing in a chat without a class: the app does not know any more where the files are. */
export type OpenFile = ((path: string) => void) | null;

type Step = Exclude<Item, { kind: "teacher" | "agent" }>;

const STEPS: Record<Step["kind"], LucideIcon> = {
  listed: FolderSearch,
  opened: BookOpen,
  compared: FileDiff,
  planned: ListChecks,
  tidiedUp: FolderTree,
  calculated: Wrench,
  lookedAt: Eye,
  searchedPictures: Images,
  fetchedPicture: ImageDown,
  remembered: BookmarkCheck,
  forgotten: Eraser,
  searchOff: GlobeOff,
  shortened: NotebookPen,
  saved: FileCheck,
};

/** Everything said and done in a chat. */
export function Items({ items, onOpenFile, onOpenLink }: {
  items: Item[];
  onOpenFile: OpenFile;
  onOpenLink: OpenLink;
}) {
  return inGroups(items).map((group, index) => {
    if (Array.isArray(group)) {
      return (
        <ul className="steps" key={index}>
          {withoutRepeats(group).map((step, position) => {
            const Icon = STEPS[step.kind];
            return (
              <li key={position}>
                <Icon />
                <div>
                  <StepText step={step} onOpenFile={onOpenFile} />
                </div>
              </li>
            );
          })}
        </ul>
      );
    }
    if (group.kind === "teacher") return <p className="teacher" key={index}>{group.text}</p>;
    return (
      <section className="agent" aria-label="Antwort" key={index}>
        <Markdown text={group.text} sources={group.sources} onOpenLink={onOpenLink} />
        {group.sources.length > 0 && (
          <p className="sources">
            Quellen:{" "}
            {group.sources.map((source) => (
              <Link key={source.url} address={source.url} onOpen={onOpenLink}>{source.title}</Link>
            ))}
          </p>
        )}
        {group.searchSuggestions && <Suggestions html={group.searchSuggestions} />}
      </section>
    );
  });
}

type Said = Extract<Item, { kind: "teacher" | "agent" }>;

/** Messages, and between them lists of steps. */
function inGroups(items: Item[]): (Said | Step[])[] {
  const groups: (Said | Step[])[] = [];
  for (const item of items) {
    const last = groups.at(-1);
    if (item.kind === "teacher" || item.kind === "agent") groups.push(item);
    else if (Array.isArray(last)) last.push(item);
    else groups.push([item]);
  }
  return groups;
}

/** The agent often does the same several times in a row. Once says enough. */
function withoutRepeats(steps: Step[]): Step[] {
  const same = (a: Step, b?: Step) => JSON.stringify(a) === JSON.stringify(b);
  return steps.filter((step, index) => !same(step, steps[index - 1]));
}

function StepText({ step, onOpenFile }: { step: Step; onOpenFile: OpenFile }) {
  switch (step.kind) {
    case "listed":
      return "Im Ordner nachgesehen";
    case "opened":
      return `Gelesen: ${names(step.files)}`;
    case "compared":
      return "Dateien miteinander verglichen";
    case "planned":
      return <Plan plan={step} />;
    case "tidiedUp":
      return `Aufgeräumt: ${carriedOut(step)}.`;
    case "calculated":
      return "An den Dateien gearbeitet";
    case "lookedAt":
      return `Seiten angesehen: ${names([step.file])}`;
    case "searchedPictures":
      return `Freie Bilder gesucht: ${step.words}`;
    case "fetchedPicture":
      return `Bild geholt: ${step.title.replace(/^File:/, "")}`;
    case "remembered":
      return `Gemerkt: ${step.text}`;
    case "forgotten":
      return `Aus dem Gedächtnis gelöscht: ${step.texts.map((text) => `„${text}“`).join(", ")}`;
    case "searchOff":
      return "Die Suche im Internet ist mit deinem KI-Zugang nicht verfügbar. Der Agent " +
        "arbeitet ohne sie weiter.";
    case "shortened":
      return "Der Chat ist lang geworden. Der Agent hat sich Notizen gemacht und arbeitet damit " +
        "weiter.";
    case "saved":
      return (
        <>
          {step.description} Gespeichert: {onOpenFile === null && names(step.files)}
          {onOpenFile && step.files.map((path) => (
            <button
              type="button"
              className="link"
              key={path}
              onClick={() => onOpenFile(path)}
            >
              <FileIcon name={path} />
              {nameOf(path)}
            </button>
          ))}
          {step.unchecked.length > 0 && (
            <strong>
              Das Aussehen ist nicht geprüft:{" "}
              {names(step.unchecked)}. Sieh es dir vor dem Unterricht an.
            </strong>
          )}
        </>
      );
  }
}

const names = (paths: string[]) => paths.map((path) => `„${nameOf(path)}“`).join(", ");

function Link({ address, onOpen, children }: {
  address: string;
  onOpen: OpenLink;
  children: ReactNode;
}) {
  return (
    <button
      type="button"
      className="link"
      title={address}
      onClick={() => onOpen(address)}
    >
      {children}
    </button>
  );
}

/**
 * What the agent wrote. Only addresses that the AI service named as sources can be opened with a click: a text in a
 * file could make the agent write an address that carries the teacher's material away.
 */
export function Markdown({ text, sources, onOpenLink }: {
  text: string;
  sources: Source[];
  onOpenLink: OpenLink;
}) {
  return (
    <div className="markdown">
      <ReactMarkdown
        remarkPlugins={[remarkGfm]}
        components={{
          a: ({ href = "", children }) => {
            if (sources.some(({ url }) => url === href)) {
              return <Link address={href} onOpen={onOpenLink}>{children}</Link>;
            }
            return children === href ? <>{children}</> : <>{children} ({href})</>;
          },
          img: ({ alt }) => <>{alt}</>,
        }}
      >
        {text}
      </ReactMarkdown>
    </div>
  );
}

/** Google's terms ask to show its suggestions unchanged. The frame has no scripts, and its links open in the browser. */
function Suggestions({ html }: { html: string }) {
  return (
    <iframe
      className="suggestions"
      title="Suchvorschläge von Google"
      sandbox="allow-popups"
      srcDoc={`<base target="_blank">${html}`}
    />
  );
}
