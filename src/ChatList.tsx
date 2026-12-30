import {
  AppWindow,
  ChevronDown,
  ChevronUp,
  CircleCheck,
  CirclePause,
  LoaderCircle,
  type LucideIcon,
  MessageCircleQuestionMark,
} from "lucide-react";
import { useState } from "react";
import type { ChatEntry_Serialize as ChatEntry, ChatState } from "./bindings.ts";
import { ChatActions } from "./ChatActions.tsx";
import { ClassDot } from "./ClassDot.tsx";
import { shortTime } from "./Files.tsx";
import { useTip } from "./useTip.tsx";

/** So many chats of a class are visible at first. */
const FIRST = 3;
/** So many of the latest chats the bar shows, and older ones that are active. */
const LATEST = 4;

export const STATES: Record<ChatState, { icon: LucideIcon; word: string }> = {
  working: { icon: LoaderCircle, word: "Arbeitet" },
  asks: { icon: MessageCircleQuestionMark, word: "Wartet auf dich" },
  paused: { icon: CirclePause, word: "Angehalten" },
  finished: { icon: CircleCheck, word: "Fertig" },
};

/** Chats with their state, in the order in which they come. */
export function ChatList({ chats, first = FIRST, open, inTabs, classNames, onOpen, onDeleted }: {
  chats: ChatEntry[];
  /** So many are visible at first. */
  first?: number;
  /** The chat that is open beside the list. */
  open: number | null;
  /** The chats that have a tab. */
  inTabs: ReadonlySet<number>;
  /** Names of classes by their number, for chats of different classes in one list. */
  classNames?: Map<number, string>;
  onOpen: (chat: ChatEntry) => void;
  /** The list itself is renewed by the app. */
  onDeleted: (chat: number) => void;
}) {
  const [all, setAll] = useState(false);
  const isVisible = ({ id }: ChatEntry, index: number) => all || index < first || id === open;
  const visible = chats.filter(isVisible);
  const hidden = chats.length - visible.length;
  return (
    <>
      <ul className="chats">
        {visible.map((chat) => (
          <li key={chat.id}>
            <ChatActions chat={chat} onDeleted={() => onDeleted(chat.id)}>
              <ChatRow
                chat={chat}
                isOpen={chat.id === open}
                isInTab={inTabs.has(chat.id)}
                classNames={classNames}
                onOpen={() => onOpen(chat)}
              />
            </ChatActions>
          </li>
        ))}
      </ul>
      {(hidden > 0 || all) && (
        <button
          type="button"
          className="plain more"
          aria-expanded={all}
          onClick={() => setAll(!all)}
        >
          {all ? <ChevronUp /> : <ChevronDown />}
          {all ? "Weniger anzeigen" : hidden === 1 ? "1 weiterer Chat" : `${hidden} weitere Chats`}
        </button>
      )}
    </>
  );
}

/** The name of a chat in one line. Where chats of several classes stand together, the class and what the teacher has to know follow. */
function ChatRow({ chat, isOpen, isInTab, classNames, onOpen }: {
  chat: ChatEntry;
  isOpen: boolean;
  isInTab: boolean;
  classNames?: Map<number, string>;
  onOpen: () => void;
}) {
  // What the teacher sees right now is not new.
  const isNew = chat.isNew && !isOpen;
  const { icon: Icon, word } = STATES[chat.state];
  const state = isNew ? `Neu: ${word}` : word;
  const className = classNames &&
    (chat.class === null ? "Ohne Klasse" : classNames.get(chat.class));
  const facts = [
    chat.name,
    className,
    state,
    chat.at !== null && shortTime(chat.at),
    isInTab && "in einem Tab offen",
  ].filter(Boolean);
  const { tip, hide, reached } = useTip(facts.join(" · "));
  return (
    <button
      type="button"
      aria-label={facts.join(", ")}
      aria-current={isOpen ? "page" : undefined}
      className={isNew ? `plain ${chat.state} new` : `plain ${chat.state}`}
      {...reached}
      onClick={() => {
        hide();
        onOpen();
      }}
    >
      <Icon />
      <strong>{chat.name}</strong>
      {isInTab && <AppWindow />}
      {classNames && (
        <span>
          {className && (
            <span>
              <ClassDot classId={chat.class} />
              {className}
            </span>
          )}
          {isActive({ ...chat, isNew }) && <em>{state}</em>}
        </span>
      )}
      {tip}
    </button>
  );
}

/** It works, waits for the teacher or has something new, so it stays in reach on every page. */
const isActive = (chat: ChatEntry) => hasNews(chat) || chat.state === "working";

/** It has something for the teacher: a question, or what they have not seen yet. */
export const hasNews = ({ isNew, state }: ChatEntry) => isNew || state === "asks";

/** The latest of all chats, those that wait for the teacher first, and after them the older active ones. */
export function latestOf(chats: ChatEntry[]): ChatEntry[] {
  const latest = chats.slice(0, LATEST);
  const waits = ({ state }: ChatEntry) => state === "asks";
  return [
    ...latest.filter(waits),
    ...latest.filter((chat) => !waits(chat)),
    ...chats.slice(LATEST).filter(isActive),
  ];
}

/** The chats of all classes between which the teacher changes with one click. */
export function LatestChats({ chats, open, inTabs, classNames, onOpen, onDeleted }: {
  /** All chats, the newest first. */
  chats: ChatEntry[];
  /** The chat that is open beside the bar. */
  open: number | null;
  inTabs: ReadonlySet<number>;
  classNames: Map<number, string>;
  onOpen: (chat: ChatEntry) => void;
  onDeleted: (chat: number) => void;
}) {
  if (chats.length === 0) return null;
  const latest = latestOf(chats);
  return (
    <section aria-label="Letzte Chats">
      <h2>Letzte Chats</h2>
      <ChatList
        chats={latest}
        first={latest.length}
        open={open}
        inTabs={inTabs}
        classNames={classNames}
        onOpen={onOpen}
        onDeleted={onDeleted}
      />
    </section>
  );
}
