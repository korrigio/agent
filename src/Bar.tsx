import {
  CalendarDays,
  CircleQuestionMark,
  FolderPlus,
  House,
  type LucideIcon,
  MessageCircle,
  MessageSquare,
  Settings,
  Users,
} from "lucide-react";
import type { ReactNode } from "react";
import type {
  ChatEntry_Serialize as ChatEntry,
  Class_Serialize as Class,
  Occasion_Serialize as Occasion,
} from "./bindings.ts";
import { Brand } from "./Brand.tsx";
import { LatestChats } from "./ChatList.tsx";
import { FoundChats, useChatSearch } from "./ChatSearch.tsx";
import { SearchField } from "./SearchField.tsx";

/** What the teacher looks at beside the bar. */
export type View =
  | { kind: "start" }
  | {
    kind: "chat";
    /** Nothing for a chat without a class. The list of the chats is stronger, as soon as it is there. */
    classId: number | null;
    /** Nothing for a chat that has not begun. */
    chat: number | null;
    /** The place of a message that was searched for, among everything said and done in the chat. */
    item?: number | null;
    /** The lesson or the exam that a new chat prepares. */
    prepares?: Occasion;
    /** A colleague takes this lesson. */
    isSubstitution?: boolean;
    /** The class was just made and has only the name of its folder. */
    isNew?: boolean;
  }
  /** What the agent remembers for one class. The settings have everything. */
  | { kind: "notes"; classId: number }
  /** What kind of class it is and which curriculum counts for it. */
  | { kind: "curriculum"; classId: number }
  | { kind: "calendar" }
  | { kind: "settings" }
  | { kind: "help" };

/** The left side of every page: the latest chats of all classes, then the classes, and below the open one its chats. */
export function Bar({ view, classes, chats, open, problem, chatsProblem, busy, ...actions }: {
  view: View;
  /** Nothing until they are loaded. */
  classes: Class[] | null;
  chats: ChatEntry[];
  /** The open class with what belongs to it. Its number is nothing for the chats without a class. */
  open: { classId: number | null; contents: ReactNode } | null;
  classNames: Map<number, string>;
  /** Why the last action had no effect or the classes may be out of date. */
  problem: string | null;
  /** Why the chats are missing. */
  chatsProblem: string | null;
  busy: boolean;
  onGo: (view: View) => void;
  /** With the place of a message in it, if there is one to show. */
  onOpenChat: (chat: ChatEntry, item?: number | null) => void;
  onDeleted: (chat: number) => void;
  onCreate: () => void;
  /** Opens the message to Felix over the page. */
  onFeedback: () => void;
}) {
  const { classNames, onGo, onOpenChat, onDeleted, onCreate, onFeedback } = actions;
  const link = (icon: LucideIcon, name: string, to: View, isHere = view.kind === to.kind) => (
    <BarLink icon={icon} name={name} isHere={isHere} onClick={() => onGo(to)} />
  );
  const row = (classId: number | null, icon: LucideIcon, name: string) => (
    <li key={classId}>
      {open?.classId === classId
        ? open.contents
        : link(icon, name, { kind: "chat", classId, chat: null }, false)}
    </li>
  );
  const { words, setWords, isSearching, ...search } = useChatSearch();
  return (
    <aside className="bar">
      <Brand />
      <nav aria-label="Startseite und Kalender">
        {link(House, "Startseite", { kind: "start" })}
        {link(CalendarDays, "Kalender", { kind: "calendar" })}
      </nav>
      <SearchField
        label="Chats durchsuchen"
        placeholder="Chats durchsuchen"
        words={words}
        onSearch={setWords}
      />
      <div className="bar-list">
        {problem && <p role="alert">{problem}</p>}
        {chatsProblem && <p role="alert">Deine Chats fehlen hier. {chatsProblem}</p>}
        {isSearching && !chatsProblem && (
          <FoundChats
            {...search}
            chats={chats}
            open={view.kind === "chat" ? view.chat : null}
            classNames={classNames}
            onOpen={onOpenChat}
          />
        )}
        {/* The lists stay as they are until the search is over. */}
        <div className="lists" hidden={isSearching}>
          <LatestChats
            chats={chats}
            open={view.kind === "chat" ? view.chat : null}
            classNames={classNames}
            onOpen={onOpenChat}
            onDeleted={onDeleted}
          />
          {classes && (
            <section aria-label="Klassen">
              <div className="section-head">
                <h2>Klassen</h2>
                <button type="button" onClick={onCreate} disabled={busy}>
                  <FolderPlus />Neue Klasse
                </button>
              </div>
              <ul className="classes">
                {classes.map(({ id, name }) => row(id, Users, name))}
                {(open?.classId === null || chats.some((chat) => chat.class === null)) &&
                  row(null, MessageSquare, "Ohne Klasse")}
              </ul>
            </section>
          )}
        </div>
      </div>
      <nav aria-label="App">
        {link(Settings, "Einstellungen", { kind: "settings" })}
        {link(CircleQuestionMark, "So funktioniert's", { kind: "help" })}
        <BarLink icon={MessageCircle} name="Feedback" isHere={false} onClick={onFeedback} />
      </nav>
    </aside>
  );
}

/** Leads to another page, or to another point of the settings. */
export function BarLink({ icon: Icon, name, isHere, onClick }: {
  icon: LucideIcon;
  name: string;
  /** The teacher looks at it now. */
  isHere: boolean;
  onClick: () => void;
}) {
  return (
    <button
      type="button"
      className="plain bar-link"
      aria-current={isHere ? "page" : undefined}
      onClick={onClick}
    >
      <Icon />
      <span>{name}</span>
    </button>
  );
}
