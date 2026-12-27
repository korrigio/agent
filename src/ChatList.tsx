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
import { shortTime } from "./Files.tsx";

/** So many chats of a class are visible at first. */
const FIRST = 3;
/** So many of the latest chats the bar shows, and older ones that are active. */
const LATEST = 8;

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
        {visible.map((chat) => {
          // What the teacher sees right now is not new.
          const isNew = chat.isNew && chat.id !== open;
          const className = classNames && chat.class !== null && classNames.get(chat.class);
          const { icon: Icon, word } = STATES[chat.state];
          return (
            <li key={chat.id}>
              <ChatActions chat={chat} onDeleted={() => onDeleted(chat.id)}>
                <button
                  type="button"
                  aria-current={chat.id === open ? "page" : undefined}
                  className={isNew ? `plain ${chat.state} new` : `plain ${chat.state}`}
                  onClick={() => onOpen(chat)}
                >
                  <Icon />
                  <strong>
                    {chat.name}
                    {inTabs.has(chat.id) && (
                      <>
                        {" "}
                        <AppWindow aria-label="In einem Tab offen" role="img" />
                      </>
                    )}
                  </strong>
                  <span>
                    <em>{isNew && "Neu: "}{word}</em>
                    {className && <span>{className}</span>}
                    {chat.at !== null && <time>{shortTime(chat.at)}</time>}
                  </span>
                </button>
              </ChatActions>
            </li>
          );
        })}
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

/** It works, waits for the teacher or has something new, so it stays in reach on every page. */
const isActive = ({ isNew, state }: ChatEntry) => isNew || state === "working" || state === "asks";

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
