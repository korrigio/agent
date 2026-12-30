import {
  ArrowLeftRight,
  BookmarkCheck,
  BookOpen,
  Brain,
  CalendarCheck,
  CalendarRange,
  Check,
  Copy,
  CopyPlus,
  Eraser,
  Eye,
  FileCheck,
  FileDiff,
  FileSearch,
  FolderSearch,
  FolderTree,
  GlobeOff,
  GraduationCap,
  ImageDown,
  Images,
  LayoutTemplate,
  ListChecks,
  ListTodo,
  type LucideIcon,
  MessageSquareQuote,
  MessagesSquare,
  NotebookPen,
  Square,
  Volume2,
  Wrench,
} from "lucide-react";
import { type ReactNode, useEffect, useRef, useState } from "react";
import ReactMarkdown, { type Components, type ExtraProps } from "react-markdown";
import remarkGfm from "remark-gfm";
import { NAMES, WITH } from "./Accounts.tsx";
import { FilesOfMessage } from "./Attached.tsx";
import {
  type ChatOrigin,
  type ClassKind,
  commands,
  type Item_Serialize as Item,
  type MarkedPlace,
  type SentFile_Serialize as SentFile,
  type Source,
} from "./bindings.ts";
import { copied } from "./copyAnswer.ts";
import { EventStep, TodoStep } from "./EventStep.tsx";
import { FileIcon } from "./FileIcon.tsx";
import { nameOf, OpenButton } from "./Files.tsx";
import { Formula } from "./Formula.tsx";
import { nameOfOrigin } from "./FromElsewhere.tsx";
import { IconButton } from "./IconButton.tsx";
import { MarksOfMessage } from "./Marks.tsx";
import { describe, serviceOf } from "./models.ts";
import { carriedOut, Plan } from "./Plan.tsx";
import { ask, NOT_COPIED } from "./problems.ts";
import { remarkFormulas } from "./remarkFormulas.ts";
import { type FeedbackOfChat, SuggestedFeedback } from "./SuggestedFeedback.tsx";
import { SuggestedNotes } from "./SuggestedNotes.tsx";
import { SuggestedYear, YearStep } from "./YearStep.tsx";

type OpenLink = (address: string) => void;
/** Nothing in a chat without a class: the app does not know any more where the files are. */
export type OpenFile = ((path: string, page?: number) => void) | null;
/** Opens a file in its program or shows it in its folder. Nothing in a chat without a class as well. */
type OpenOutside = ((path: string) => void) | null;

type Feedback = Extract<Item, { kind: "suggestedFeedback" }>;
type Step = Exclude<Item, { kind: "teacher" | "agent" | "suggestedFeedback" }>;

const STEPS: Record<Step["kind"], LucideIcon> = {
  listed: FolderSearch,
  opened: BookOpen,
  searchedFiles: FileSearch,
  searchedChats: MessagesSquare,
  readChat: MessagesSquare,
  compared: FileDiff,
  planned: ListChecks,
  tidiedUp: FolderTree,
  calculated: Wrench,
  lookedAt: Eye,
  searchedPictures: Images,
  fetchedPicture: ImageDown,
  usedTemplate: LayoutTemplate,
  searchedCurriculum: GraduationCap,
  readCurriculum: GraduationCap,
  remembered: BookmarkCheck,
  forgotten: Eraser,
  suggestedNotes: MessageSquareQuote,
  storedNotes: Brain,
  eventChange: CalendarCheck,
  todoChange: ListTodo,
  changedYear: CalendarRange,
  suggestedYear: CalendarRange,
  storedYear: CalendarRange,
  searchOff: GlobeOff,
  shortened: NotebookPen,
  changed: ArrowLeftRight,
  saved: FileCheck,
};

/** What reads the answers of a chat aloud. */
export type ReadsAloud = {
  /** The place of the answer that is being read. */
  item: number | null;
  /** Why it cannot begin now. */
  unavailable?: string;
  onRead: (item: number) => void;
  onStop: () => void;
};

/** The names of all classes and areas in a chat that reaches the calendar of all of them, and nothing in all others. */
export type NamesInChat = ReadonlyMap<number, string> | null;

/** Everything said and done in a chat. */
export function Items({
  items,
  names = null,
  isWorking = false,
  kind = "class",
  readsAloud,
  feedback,
  onOpenFile,
  onOpenOutside = null,
  onOpenLink,
}: {
  items: Item[];
  names?: NamesInChat;
  /** The agent has not finished its last answer. */
  isWorking?: boolean;
  /** What the chat belongs to. */
  kind?: ClassKind;
  readsAloud?: ReadsAloud;
  /** Without it, a message to Felix is not offered. */
  feedback?: FeedbackOfChat;
  onOpenFile: OpenFile;
  onOpenOutside?: OpenOutside;
  onOpenLink: OpenLink;
}) {
  return inGroups(items, isWorking).map((group, index) => {
    if ("suggested" in group) {
      return feedback && (
        <SuggestedFeedback
          suggested={group.suggested}
          place={group.place}
          {...feedback}
          key={index}
        />
      );
    }
    if ("steps" in group) {
      return (
        <ul className="steps" data-item={group.place} key={index}>
          {withoutRepeats(group.steps).map((step, position) => {
            const Icon = STEPS[step.kind];
            return (
              <li key={position}>
                <Icon />
                <div>
                  <StepText
                    step={step}
                    kind={kind}
                    names={names}
                    onOpenFile={onOpenFile}
                    onOpenOutside={onOpenOutside}
                  />
                </div>
              </li>
            );
          })}
        </ul>
      );
    }
    const { said, place } = group;
    if (said.kind === "teacher") {
      return (
        <div className="teacher" data-item={place} key={index}>
          {said.origin && <Origin of={said.origin} />}
          <Said {...said} onOpenFile={onOpenFile} />
        </div>
      );
    }
    return (
      <Answer
        said={said}
        place={place}
        readsAloud={readsAloud}
        onOpenLink={onOpenLink}
        key={index}
      />
    );
  });
}

/** What the teacher wrote, added and marked in one message. */
export const Said = ({ text, files, places, onOpenFile }: {
  text: string;
  files: SentFile[];
  places: MarkedPlace[];
  onOpenFile: OpenFile;
}) => (
  <>
    <p>{text}</p>
    <FilesOfMessage files={files} />
    <MarksOfMessage places={places} onOpen={onOpenFile} />
  </>
);

/** So long an answer says that it was copied. */
const COPIED_MS = 2_000;

function Answer({ said, place, readsAloud, onOpenLink }: {
  said: Extract<Item, { kind: "agent" }>;
  place: number;
  readsAloud?: ReadsAloud;
  onOpenLink: OpenLink;
}) {
  const section = useRef<HTMLElement>(null);
  /** Another object with every copy, so that the time begins again. */
  const [copy, setCopy] = useState<{ failed: boolean } | null>(null);

  useEffect(() => {
    if (!copy || copy.failed) return;
    const end = setTimeout(() => setCopy(null), COPIED_MS);
    return () => clearTimeout(end);
  }, [copy]);

  const copyAnswer = async () => {
    // Within the promise, so that a failure while reading the answer is told as well.
    const write = async () => {
      const { html, text } = copied(section.current!.querySelector(".markdown")!);
      return await commands.copyAnswer(html, text);
    };
    setCopy({ failed: "message" in await ask(write(), () => NOT_COPIED) });
  };
  const isCopied = copy !== null && !copy.failed;
  const isRead = readsAloud?.item === place;

  return (
    <section className="agent" aria-label="Antwort" data-item={place} ref={section}>
      <Markdown text={said.text} sources={said.sources} onOpenLink={onOpenLink} />
      {said.sources.length > 0 && (
        <p className="sources">
          Quellen:{" "}
          {said.sources.map((source) => (
            <Link key={source.url} address={source.url} onOpen={onOpenLink}>{source.title}</Link>
          ))}
        </p>
      )}
      {said.searchSuggestions && <Suggestions html={said.searchSuggestions} />}
      <div className={copy || isRead ? "copy shown" : "copy"}>
        <IconButton
          icon={Copy}
          name="Kopieren"
          label="Antwort kopieren"
          onClick={copyAnswer}
        />
        {readsAloud && (isRead
          ? <IconButton icon={Square} name="Vorlesen beenden" onClick={readsAloud.onStop} />
          : (
            <IconButton
              icon={Volume2}
              name="Vorlesen"
              label="Antwort vorlesen"
              unavailable={readsAloud.unavailable}
              onClick={() => readsAloud.onRead(place)}
            />
          ))}
        {isCopied && (
          <span role="status">
            <Check />Kopiert
          </span>
        )}
      </div>
      {copy?.failed && <p role="alert">{NOT_COPIED}</p>}
    </section>
  );
}

/** The chat of another class or the file of a colleague from which this chat comes, and what the teacher has sent along about it. */
function Origin({ of }: { of: ChatOrigin }) {
  const { summary } = of;
  return (
    <div className="origin">
      <p>
        <CopyPlus />
        <span>{nameOfOrigin(of)}</span>
      </p>
      {summary && (
        <details>
          <summary>Ziel und Konzept</summary>
          <p>{summary}</p>
        </details>
      )}
    </div>
  );
}

/**
 * With the place of the message or the first step among all items. A search leads there, and reading goes on there. Only a
 * suggested message to Felix stands further down than its place.
 */
type Group =
  & (
    | { said: Extract<Item, { kind: "teacher" | "agent" }> }
    | { steps: Step[] }
    | { suggested: Feedback }
  )
  & { place: number };

/**
 * Messages, and between them lists of steps. The agent suggests a message to Felix before its answer, but the teacher sees it
 * below, when the answer is finished.
 */
function inGroups(items: Item[], isWorking: boolean): Group[] {
  const groups: Group[] = [];
  let suggested: Group | null = null;
  const showSuggested = () => {
    if (suggested) groups.push(suggested);
    suggested = null;
  };
  for (const [place, item] of items.entries()) {
    if (item.kind === "suggestedFeedback") {
      suggested = { suggested: item, place };
      continue;
    }
    if (item.kind === "teacher") showSuggested();
    const last = groups.at(-1);
    if (item.kind === "teacher" || item.kind === "agent") groups.push({ said: item, place });
    else if (last && "steps" in last) last.steps.push(item);
    else groups.push({ steps: [item], place });
  }
  if (!isWorking) showSuggested();
  return groups;
}

/** The agent often does the same several times in a row. Once says enough. */
function withoutRepeats(steps: Step[]): Step[] {
  const same = (a: Step, b?: Step) => JSON.stringify(a) === JSON.stringify(b);
  return steps.filter((step, index) => !same(step, steps[index - 1]));
}

function StepText({ step, kind, names: ofClasses, onOpenFile, onOpenOutside }: {
  step: Step;
  kind: ClassKind;
  names: NamesInChat;
  onOpenFile: OpenFile;
  onOpenOutside: OpenOutside;
}) {
  switch (step.kind) {
    case "listed":
      return "Im Ordner nachgesehen";
    case "opened":
      return (
        <>
          Gelesen: {onOpenFile === null ? names([...step.files, ...step.added]) : (
            <>
              <Files paths={step.files} onShow={onOpenFile} />
              {names(step.added)}
            </>
          )}
        </>
      );
    case "searchedFiles":
      return `In deinen Dateien gesucht: ${step.words}`;
    case "searchedChats":
      return `In früheren Chats gesucht: ${step.words}`;
    case "readChat":
      return `Früheren Chat gelesen: „${step.name}“`;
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
    case "usedTemplate":
      return `Vorlage benutzt: „${step.name}“`;
    case "searchedCurriculum":
      return step.words === ""
        ? `Inhaltsverzeichnis des Lehrplans „${step.title}“ angesehen`
        : `Im Lehrplan „${step.title}“ gesucht: ${step.words}`;
    case "readCurriculum": {
      const { title, first, last, isPaged } = step;
      const place = last === first ? `${first}` : `${first} bis ${last}`;
      return `Im Lehrplan „${title}“ gelesen: ${isPaged ? "Seite" : "Teil"} ${place}`;
    }
    case "remembered":
      return `Gemerkt: ${step.text}`;
    case "forgotten":
      return `Aus dem Gedächtnis gelöscht: ${step.texts.map((text) => `„${text}“`).join(", ")}`;
    case "suggestedNotes":
      return <SuggestedNotes notes={step.notes} kind={kind} />;
    case "storedNotes":
      return "Gemerkt, wie du es bestätigt hast.";
    case "eventChange":
      return <EventStep {...step} names={ofClasses} />;
    case "todoChange":
      return <TodoStep {...step} names={ofClasses} />;
    case "changedYear":
      return <YearStep {...step} names={ofClasses} />;
    case "suggestedYear":
      return <SuggestedYear suggestion={step} />;
    case "storedYear":
      return "Der Plan steht jetzt unter „Mein Schuljahr“, wie du ihn bestätigt hast.";
    case "searchOff":
      if (step.free) return "Kostenloser Zugang: ohne Suche im Internet";
      return "Die Suche im Internet ist mit deinem KI-Zugang nicht verfügbar. Der Agent " +
        "arbeitet ohne sie weiter.";
    case "shortened":
      return "Der Chat ist lang geworden. Der Agent hat sich Notizen gemacht und arbeitet damit " +
        "weiter.";
    case "changed":
      return serviceOf(step) !== "own"
        ? `Weiter mit ${NAMES[serviceOf(step)]}: ${describe(step)}`
        : `Weiter mit ${WITH[serviceOf(step)]}`;
    case "saved":
      return (
        <>
          {step.description} Gespeichert:{" "}
          <Files paths={step.files} onShow={onOpenFile} onOpenOutside={onOpenOutside} />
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

/** A click on one of them shows it beside the chat. The button beside it is only for what the agent has saved. */
function Files({ paths, onShow, onOpenOutside = null }: {
  paths: string[];
  onShow: OpenFile;
  onOpenOutside?: OpenOutside;
}) {
  if (onShow === null) return names(paths);
  return paths.map((path) => (
    <span className="file-link" key={path}>
      <button type="button" className="link" onClick={() => onShow(path)}>
        <FileIcon name={path} />
        {nameOf(path)}
      </button>
      {onOpenOutside && <OpenButton path={path} onOpen={onOpenOutside} />}
    </span>
  ));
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

type Node = NonNullable<ExtraProps["node"]>;

function isFormula({ properties: { className } }: Node): boolean {
  return Array.isArray(className) && className.includes("language-math");
}

/** The formula in a paragraph or block that contains nothing else. */
function onlyFormula(node?: Node): string | null {
  const [code, ...others] = node?.children ?? [];
  if (others.length > 0 || code?.type !== "element" || !isFormula(code)) return null;
  const [text] = code.children;
  return text?.type === "text" ? text.value : null;
}

/** "10 bis 15 Min." and the like: a cell with at most so many signs stays in one line. */
const SHORT_CELL = 15;

/** A link or a picture can be longer in the window than its text here, so it is never short. */
function lengthOf(node: Node | Node["children"][number]): number {
  if (node.type === "text") return node.value.length;
  if (node.type !== "element") return 0;
  if (node.tagName === "a" || node.tagName === "img") return Infinity;
  return node.children.reduce((sum, child) => sum + lengthOf(child), 0);
}
const classOfCell = (node?: Node) => node && lengthOf(node) <= SHORT_CELL ? "short" : undefined;

const CELLS: Components = {
  th: ({ node, children, style }) => {
    return <th className={classOfCell(node)} style={style}>{children}</th>;
  },
  td: ({ node, children, style }) => {
    return <td className={classOfCell(node)} style={style}>{children}</td>;
  },
};

const FORMULAS: Components = {
  code: ({ node, className, children }) =>
    node && isFormula(node)
      ? <Formula text={`${children}`} />
      : <code className={className}>{children}</code>,
  // With its signs alone on their lines, a formula comes in a block, and otherwise in a paragraph.
  p: ({ node, children }) => {
    const formula = onlyFormula(node);
    return formula === null ? <p>{children}</p> : <Formula text={formula} isBlock />;
  },
  pre: ({ node, children }) => {
    const formula = onlyFormula(node);
    return formula === null ? <pre>{children}</pre> : <Formula text={formula} isBlock />;
  },
};

/**
 * What the agent wrote, or what is new in a version of the app. Only addresses that the AI service named as sources can be opened with a click: a text in a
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
        remarkPlugins={[remarkGfm, remarkFormulas]}
        components={{
          ...CELLS,
          ...FORMULAS,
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
