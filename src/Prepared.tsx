import {
  CircleCheck,
  CircleDashed,
  CircleDot,
  type LucideIcon,
  MessageSquare,
  X,
} from "lucide-react";
import { type ReactNode, useState } from "react";
import type {
  ChatEntry_Serialize as ChatEntry,
  Mark,
  Occasion_Serialize as Occasion,
  Part,
  Preparation_Serialize as Preparation,
  Readiness,
  Whereabouts,
} from "./bindings.ts";
import { FileIcon } from "./FileIcon.tsx";
import { nameOf } from "./Files.tsx";
import { IconButton } from "./IconButton.tsx";

/** So many files of a lesson are visible at first. */
const FILES = 3;

const READINESS: Record<Readiness, { icon: LucideIcon; words: string }> = {
  nothing: { icon: CircleDashed, words: "noch nicht vorbereitet" },
  begun: { icon: CircleDot, words: "Vorbereitung begonnen" },
  finished: { icon: CircleCheck, words: "fertig vorbereitet" },
  past: { icon: CircleDot, words: "mit Vorbereitung" },
};

const NOT_THERE: Record<Exclude<Whereabouts, "there">, string> = {
  missing: "nicht gefunden",
  unreachable: "gerade nicht erreichbar",
};

/** Where the teacher can go from a lesson or an exam. */
export type Ways = {
  /** Begins a chat that prepares this. */
  onPrepare: (occasion: Occasion) => void;
  onOpenChat: (chat: ChatEntry) => void;
  /** Opens a file of this class beside this chat, or without one beside a new chat for the lesson. */
  onOpenFile: (chat: ChatEntry | null, path: string, occasion: Occasion) => void;
};

/** Where they can go from a lesson. */
export type WaysOfLesson = Ways & {
  /** Begins a chat that prepares this lesson for a colleague who takes it. */
  onSubstitute: (occasion: Occasion) => void;
};

/** How far this lesson or exam is prepared, if that matters. */
export const readinessOf = (marks: Mark[], part: Part): Readiness | null => {
  const isSame = (one: Part) =>
    one.kind === part.kind && one.id === part.id &&
    (one.kind !== "weekly" || part.kind !== "weekly" || one.day === part.day);
  return marks.find(({ parts }) => parts.some(isSame))?.readiness ?? null;
};

/** The same in words, for the name of the button that has the mark. */
export const inWords = (readiness: Readiness | null) => readiness && READINESS[readiness].words;

export function ReadinessMark({ readiness }: { readiness: Readiness | null }) {
  if (readiness === null) return null;
  const { icon: Icon } = READINESS[readiness];
  return <Icon className={`readiness ${readiness}`} />;
}

/** The chats that prepare it, as far as the list has them. It can be older than what the calendar says. */
export const chatsOf = ({ chats: ids }: Preparation, chats: ChatEntry[]) =>
  ids.flatMap((id) => chats.find((chat) => chat.id === id) ?? []);

export function ChatButton({ chat, disabled, onOpen }: {
  chat: ChatEntry;
  disabled?: boolean;
  onOpen: (chat: ChatEntry) => void;
}) {
  return (
    <button type="button" className="plain" disabled={disabled} onClick={() => onOpen(chat)}>
      <MessageSquare />
      <span>{chat.name}</span>
    </button>
  );
}

/** The chats and files of a lesson or an exam. */
export function Prepared(
  { preparation, chats, disabled, children, onOpenChat, onOpenFile, onTakeOff }: {
    preparation: Preparation;
    chats: ChatEntry[];
    /** The teacher cannot go away now. */
    disabled?: boolean;
    /** Stands behind them. */
    children?: ReactNode;
    /** Takes off a file that the teacher has chosen. */
    onTakeOff?: (path: string) => void;
  } & Pick<Ways, "onOpenChat" | "onOpenFile">,
) {
  const [showsAll, setShowsAll] = useState(false);
  const { occasion, chosen, files: saved } = preparation;
  const own = chatsOf(preparation, chats);
  const files = [
    ...chosen.map((file) => ({ ...file, chat: own[0] ?? null, isChosen: true })),
    ...saved.flatMap(({ path, chat: id }) => {
      const chat = own.find((chat) => chat.id === id);
      return chat ? [{ path, chat, whereabouts: "there" as const, isChosen: false }] : [];
    }),
  ];
  const hidden = showsAll ? 0 : files.length - FILES;
  return (
    <div className="prepared">
      {own.map((chat) => (
        <ChatButton key={chat.id} chat={chat} disabled={disabled} onOpen={onOpenChat} />
      ))}
      {files.slice(0, showsAll ? undefined : FILES).map((file) => {
        const { path, chat, whereabouts, isChosen } = file;
        const label = (
          <>
            <FileIcon name={path} />
            <span>{nameOf(path)}</span>
          </>
        );
        return (
          <span className="one-file" key={path} title={path}>
            {whereabouts === "there"
              ? (
                <button
                  type="button"
                  className="plain"
                  disabled={disabled}
                  onClick={() => onOpenFile(chat, path, occasion)}
                >
                  {label}
                </button>
              )
              : (
                <span className="not-there">
                  {label}
                  <small>{NOT_THERE[whereabouts]}</small>
                </span>
              )}
            {isChosen && onTakeOff && (
              <IconButton
                icon={X}
                name="Gehört nicht mehr dazu"
                label={`${nameOf(path)} gehört nicht mehr dazu`}
                onClick={() => onTakeOff(path)}
              />
            )}
          </span>
        );
      })}
      {hidden > 0 && (
        <button type="button" className="plain more" onClick={() => setShowsAll(true)}>
          {hidden === 1 ? "und 1 weitere Datei" : `und ${hidden} weitere Dateien`}
        </button>
      )}
      {children}
    </div>
  );
}

/** The tick of the teacher. */
export function Finished({ isFinished, busy, about, onChange }: {
  isFinished: boolean;
  busy: boolean;
  /** The element that says what it is about. */
  about: string;
  onChange: (isFinished: boolean) => void;
}) {
  return (
    <label className="finished">
      <input
        type="checkbox"
        checked={isFinished}
        disabled={busy}
        aria-describedby={about}
        onChange={(event) => onChange(event.target.checked)}
      />
      Fertig
    </label>
  );
}
