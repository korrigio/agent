import {
  CalendarDays,
  CircleQuestionMark,
  FolderPlus,
  MessageSquare,
  Settings,
} from "lucide-react";
import type { ReactNode } from "react";
import type {
  ChatEntry_Serialize as ChatEntry,
  Class_Serialize as Class,
  ClassKind,
} from "./bindings.ts";
import { LatestChats } from "./ChatList.tsx";
import { ClassDot } from "./ClassDot.tsx";
import { ofKind, WORDS } from "./classKind.ts";
import { FoundChats, useChatSearch } from "./ChatSearch.tsx";
import { NewVersion } from "./NewVersion.tsx";
import { SearchField } from "./SearchField.tsx";
import type { View } from "./tabs.ts";
import type { NewVersion as Update } from "./useUpdate.ts";

/** The left side of every page: the latest chats of all classes, then the classes and the areas, and below the open one its chats. */
export function Bar(
  { view, classes, chats, inTabs, open, problem, chatsProblem, busy, update, ...actions }: {
    view: View;
    /** Nothing until they are loaded. */
    classes: Class[] | null;
    chats: ChatEntry[];
    /** The chats that have a tab. */
    inTabs: ReadonlySet<number>;
    /** The open class with what belongs to it. Its number is nothing for the chats without a class. */
    open: { classId: number | null; contents: ReactNode } | null;
    classNames: Map<number, string>;
    /** Why the last action had no effect or the classes may be out of date. */
    problem: string | null;
    /** Why the chats are missing. */
    chatsProblem: string | null;
    busy: boolean;
    update: Update;
    onGo: (view: View) => void;
    /** With the place of a message in it, if there is one to show. */
    onOpenChat: (chat: ChatEntry, item?: number | null) => void;
    onDeleted: (chat: number) => void;
    onCreate: (kind: ClassKind) => void;
  },
) {
  const { classNames, onGo, onOpenChat, onDeleted, onCreate } = actions;
  const link = (icon: ReactNode, name: string, to: View) => (
    <BarLink
      icon={icon}
      name={name}
      isHere={view.kind === to.kind}
      onClick={() => onGo(to)}
    />
  );
  const row = (classId: number | null, name: string) => (
    <li key={classId}>
      {open?.classId === classId ? open.contents : (
        <BarLink
          icon={classId === null ? <MessageSquare /> : <ClassDot classId={classId} />}
          name={name}
          isHere={false}
          onClick={() => onGo({ kind: "chat", classId, chat: null })}
        />
      )}
    </li>
  );
  const section = (kind: ClassKind, rows: ReactNode) => (
    <section aria-label={WORDS[kind].all}>
      <div className="section-head">
        <h2>{WORDS[kind].all}</h2>
        <button type="button" onClick={() => onCreate(kind)} disabled={busy}>
          <FolderPlus />
          {WORDS[kind].create}
        </button>
      </div>
      {rows}
    </section>
  );
  const areas = ofKind("area", classes ?? []);
  const { words, setWords, isSearching, ...search } = useChatSearch();
  return (
    <aside className="bar">
      <nav aria-label="Kalender">
        {link(<CalendarDays />, "Kalender", { kind: "calendar" })}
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
            inTabs={inTabs}
            classNames={classNames}
            onOpen={onOpenChat}
            onDeleted={onDeleted}
          />
          {classes && (
            <>
              {section(
                "class",
                <ul className="classes">
                  {ofKind("class", classes).map(({ id, name }) => row(id, name))}
                  {(open?.classId === null || chats.some((chat) => chat.class === null)) &&
                    row(null, "Ohne Klasse")}
                </ul>,
              )}
              {section(
                "area",
                areas.length > 0
                  ? <ul className="classes">{areas.map(({ id, name }) => row(id, name))}</ul>
                  : (
                    <p className="hint">
                      Für andere Aufgaben an der Schule, zum Beispiel als Fachbetreuer.
                    </p>
                  ),
              )}
            </>
          )}
        </div>
      </div>
      <nav aria-label="App">
        <NewVersion update={update} />
        {link(<Settings />, "Einstellungen", { kind: "settings" })}
        {link(<CircleQuestionMark />, "So funktioniert's", { kind: "help" })}
      </nav>
    </aside>
  );
}

/** A line of the bar or of the menu of the settings, which leads to something else. */
export function BarLink({ icon, name, isHere, onClick }: {
  /** An icon, or the dot of a class. */
  icon: ReactNode;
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
      {icon}
      <span>{name}</span>
    </button>
  );
}
