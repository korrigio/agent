import {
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
/** So many chats the start page shows, and older ones in which something happens. */
const LATEST = 8;

const STATES: Record<ChatState, { icon: LucideIcon; word: string }> = {
  working: { icon: LoaderCircle, word: "Arbeitet" },
  asks: { icon: MessageCircleQuestionMark, word: "Wartet auf dich" },
  paused: { icon: CirclePause, word: "Angehalten" },
  finished: { icon: CircleCheck, word: "Fertig" },
};

/** Chats with their state, in the order in which they come: the newest first. */
export function ChatList({ chats, first = FIRST, open = null, classNames, onOpen, onDeleted }: {
  chats: ChatEntry[];
  /** So many are visible at first. */
  first?: number;
  /** The chat that is open beside the list. */
  open?: number | null;
  /** Names of classes by their number, for chats of different classes in one list. */
  classNames?: Map<number, string>;
  onOpen: (chat: ChatEntry) => void;
  /** Only for a page with an open chat. The list itself is renewed by the app. */
  onDeleted?: (chat: number) => void;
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
              <ChatActions chat={chat} onDeleted={() => onDeleted?.(chat.id)}>
                <button
                  type="button"
                  aria-current={chat.id === open ? "page" : undefined}
                  className={isNew ? `plain ${chat.state} new` : `plain ${chat.state}`}
                  onClick={() => onOpen(chat)}
                >
                  <Icon />
                  <strong>{chat.name}</strong>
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

/** It works or has something new, so the teacher learns it on every page. */
const isActive = ({ isNew, state }: ChatEntry) => isNew || state === "working";

/** The latest and all active chats for the start page. Those that wait for the teacher come first. */
export function LatestChats({ chats, classNames, onOpen }: {
  chats: ChatEntry[];
  classNames: Map<number, string>;
  onOpen: (chat: ChatEntry) => void;
}) {
  if (chats.length === 0) return null;
  const latest = chats.filter((chat, index) => index < LATEST || isActive(chat));
  const waits = ({ state }: ChatEntry) => state === "asks";
  const sorted = [...latest.filter(waits), ...latest.filter((chat) => !waits(chat))];
  return (
    <section className="latest" aria-label="Letzte Chats">
      <h2>Letzte Chats</h2>
      <ChatList chats={sorted} first={sorted.length} classNames={classNames} onOpen={onOpen} />
    </section>
  );
}

/** Chats that are not on this page and work or have something new, so that the teacher learns it everywhere. */
export function OtherChats({ chats, classNames, onOpen }: {
  chats: ChatEntry[];
  classNames: Map<number, string>;
  onOpen: (chat: ChatEntry) => void;
}) {
  const active = chats.filter(isActive);
  if (active.length === 0) return null;
  return (
    <section aria-label="Andere Chats">
      <h2>Andere Chats</h2>
      <ChatList chats={active} classNames={classNames} onOpen={onOpen} />
    </section>
  );
}
