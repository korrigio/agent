import { Check, MessageSquare, MessageSquarePlus, Trash2 } from "lucide-react";
import { useCallback, useEffect, useId, useMemo, useRef, useState } from "react";
import {
  type ChatEntry_Serialize as ChatEntry,
  commands,
  type Occasion_Serialize as Occasion,
  type Over_Serialize as Over,
  type Preparation_Serialize as Preparation,
  type Remark,
  type SavedFile,
  type Upcoming_Serialize as LessonsAndExams,
} from "./bindings.ts";
import { clock, inShort, plusDays, shortDay, weekdayAndDay } from "./days.ts";
import { FileIcon } from "./FileIcon.tsx";
import { nameOf } from "./Files.tsx";
import { LineEditor } from "./LineEditor.tsx";
import { ask, explain } from "./problems.ts";
import { MAX_REMARK } from "./Remarks.tsx";
import { useAction, useChanges, useLatest } from "./useAction.ts";

/** Lessons begin and end, and the day turns, while the page is open. In milliseconds. */
const MINUTE = 60 * 1000;
/** So many files of a lesson are visible. The chat has all of them. */
const FILES = 3;

/** A lesson about which the teacher is just writing. */
type Writing = Over & { draft: Remark };

export const keyOf = ({ parts }: Occasion) => JSON.stringify(parts[0]);

/** The first day is "Heute" or "Morgen" when it is that. */
const dayFrom = (today: string, name: (day: string) => string) => (day: string) =>
  day === today ? "Heute" : day === plusDays(today, 1) ? "Morgen" : name(day);

/** The next lessons and exams with what is prepared, and how the last lessons went. Without any of it there is nothing. */
export function Upcoming({ classNames, chats, news, ...actions }: {
  classNames: Map<number, string>;
  chats: ChatEntry[];
  /** Another one means that there can be other lessons. */
  news: unknown;
  /** Begins a chat that prepares this. */
  onPrepare: (occasion: Occasion) => void;
  onOpenChat: (chat: ChatEntry) => void;
  /** Opens a file of this class beside the chat that has saved it. */
  onOpenFile: (chat: ChatEntry, path: string) => void;
}) {
  const [known, setKnown] = useState<LessonsAndExams | null>(null);
  /** Why it may be out of date. */
  const [listProblem, setListProblem] = useState<string | null>(null);
  /** So that a problem that stays is only logged once. */
  const logged = useRef<string | null>(null);
  const [writing, setWriting] = useState<Writing | null>(null);
  const [minute, setMinute] = useState(0);
  const action = useAction();
  const { busy, problem, setProblem } = action;

  const begin = useLatest();
  const renew = useCallback(async () => {
    const isLast = begin();
    const result = await ask(commands.readUpcoming(), explain, logged.current);
    if (!isLast()) return;
    const message = "message" in result ? result.message : null;
    setListProblem(logged.current = message);
    if ("data" in result) setKnown(result.data);
  }, [begin]);
  useEffect(() => {
    const timer = setInterval(() => setMinute((count) => count + 1), MINUTE);
    return () => clearInterval(timer);
  }, []);
  const all = useMemo(() => ({ classNames, chats, news, minute }), [
    classNames,
    chats,
    news,
    minute,
  ]);
  const change = useChanges(action, renew, all);

  const message = problem ?? listProblem;
  const { today, lessons, exams, over } = known ?? { today: "", lessons: [], exams: [], over: [] };
  if (!message && lessons.length + exams.length + over.length === 0 && !writing) return null;

  const nameOfClass = (id: number | null) => (id !== null && classNames.get(id)) || "Ohne Klasse";
  const row = (preparation: Preparation) => (
    <Row
      key={keyOf(preparation.occasion)}
      preparation={preparation}
      today={today}
      className={nameOfClass(preparation.occasion.class)}
      chats={chats}
      busy={busy}
      onFinish={(isFinished) => {
        const { class: of, parts } = preparation.occasion;
        if (of !== null) void change(() => commands.setFinished(of, parts, isFinished));
      }}
      {...actions}
    />
  );
  const days = [...new Set(lessons.map(({ occasion }) => occasion.first))];
  // The next lesson can begin while the teacher is still writing about the last one.
  const isListed = writing &&
    over.some(({ occasion }) => keyOf(occasion) === keyOf(writing.occasion));
  const asked = writing && !isListed ? [writing, ...over] : over;
  const write = (next: Writing | null) => {
    setProblem(null);
    setWriting(next);
  };
  return (
    <section className="upcoming" aria-label="Nächste Stunden">
      {message && <p role="alert">{message}</p>}
      {days.map((day) => (
        <section key={day} aria-label={dayFrom(today, weekdayAndDay)(day)}>
          <h2>{dayFrom(today, weekdayAndDay)(day)}</h2>
          <ul>{lessons.filter(({ occasion }) => occasion.first === day).map(row)}</ul>
        </section>
      ))}
      {exams.length > 0 && (
        <section aria-label="Prüfungen">
          <h2>Prüfungen</h2>
          <ul>{exams.map(row)}</ul>
        </section>
      )}
      {asked.length > 0 && (
        <section aria-label="Wie lief es?">
          <div className="went">
            <h2>Wie lief es?</h2>
            {asked.map((one) => {
              const { occasion, remark } = one;
              const isOpen = writing !== null && keyOf(writing.occasion) === keyOf(occasion);
              const name = nameOfClass(occasion.class);
              const day = dayFrom(today, shortDay)(occasion.first);
              return (
                <button
                  type="button"
                  key={keyOf(occasion)}
                  aria-expanded={isOpen}
                  aria-label={[name, day, remark && "beantwortet"].filter(Boolean).join(", ")}
                  title={remark?.text}
                  onClick={() => {
                    const draft = remark ?? newRemark(occasion);
                    write(isOpen || !draft ? null : { ...one, draft });
                  }}
                >
                  {remark && <Check />}
                  <span>
                    {name} <small>{day}</small>
                  </span>
                </button>
              );
            })}
          </div>
          {writing && (
            <LineEditor
              key={keyOf(writing.occasion)}
              label={`${nameOfClass(writing.occasion.class)}, ${inShort(writing.occasion.first)}`}
              placeholder="Aufgabe 3 fehlt noch, die Gruppenarbeit war gut."
              text={writing.draft.text}
              maxLength={MAX_REMARK}
              busy={busy}
              onChange={(text) => setWriting({ ...writing, draft: { ...writing.draft, text } })}
              onSave={() =>
                change(() => commands.writeRemark(writing.draft), () => setWriting(null))}
              onCancel={() => write(null)}
            >
              {writing.remark && (
                <button
                  type="button"
                  disabled={busy}
                  onClick={() => {
                    const { lesson } = writing.draft;
                    void change(() => commands.deleteRemark(lesson), () => setWriting(null));
                  }}
                >
                  <Trash2 />Löschen
                </button>
              )}
            </LineEditor>
          )}
        </section>
      )}
    </section>
  );
}

/** An empty one about a lesson. Exams, which can be without a class or a time, are not asked about. */
function newRemark({ parts, class: of, first, begins }: Occasion): Remark | null {
  if (of === null || begins === null) return null;
  return { lesson: parts[0], class: of, day: first, begins, text: "" };
}

/** A lesson or an exam, and what there is for it. */
function Row(
  { preparation, today, className, chats, busy, onFinish, onPrepare, onOpenChat, onOpenFile }: {
    preparation: Preparation;
    today: string;
    className: string;
    chats: ChatEntry[];
    busy: boolean;
    onFinish: (isFinished: boolean) => void;
  } & Pick<Parameters<typeof Upcoming>[0], "onPrepare" | "onOpenChat" | "onOpenFile">,
) {
  const { occasion, files } = preparation;
  const { title, first, last, begins, ends, room, state, isFinished } = occasion;
  const about = useId();
  const isCancelled = state === "cancelled";
  // The list can be older than the chats.
  const chatOf = (id: number) => chats.find((chat) => chat.id === id);
  const own = preparation.chats.map(chatOf).filter((chat) => chat !== undefined);
  const day = dayFrom(today, shortDay);
  const open = ({ chat, path }: SavedFile) => {
    const known = chatOf(chat);
    if (known) onOpenFile(known, path);
  };
  return (
    <li className={isCancelled ? "cancelled" : undefined}>
      <span className="when">
        {title !== null && <span>{day(first)}</span>}
        {title !== null && last !== first && <small>bis {shortDay(last)}</small>}
        {begins !== null && <span>{clock(begins)}</span>}
        {ends !== null && <small>bis {clock(ends)}</small>}
      </span>
      <div>
        <span id={about}>
          <strong>{title ?? className}</strong>
          <small>
            {[
              title !== null && className,
              room,
              isCancelled && "fällt aus",
              state === "moved" && "verlegt",
            ]
              .filter(Boolean).join(", ")}
          </small>
        </span>
        <div className="prepared">
          {own.map((chat) => (
            <button
              type="button"
              className="plain"
              key={chat.id}
              onClick={() => onOpenChat(chat)}
            >
              <MessageSquare />
              <span>{chat.name}</span>
            </button>
          ))}
          {files.slice(0, FILES).map((file) => (
            <button
              type="button"
              className="plain"
              key={file.path}
              title={file.path}
              onClick={() => open(file)}
            >
              <FileIcon name={file.path} />
              <span>{nameOf(file.path)}</span>
            </button>
          ))}
          {files.length > FILES && (
            <small>
              {files.length - FILES === 1
                ? "und 1 weitere Datei"
                : `und ${files.length - FILES} weitere Dateien`}
            </small>
          )}
          {own.length === 0 && !isFinished && !isCancelled && occasion.class !== null && (
            <button
              type="button"
              className="plain none"
              aria-describedby={about}
              title="Einen Chat dafür beginnen"
              onClick={() => onPrepare(occasion)}
            >
              <MessageSquarePlus />
              <span>Noch nichts vorbereitet</span>
            </button>
          )}
        </div>
      </div>
      {!isCancelled && occasion.class !== null && (
        <label className="finished">
          <input
            type="checkbox"
            checked={isFinished}
            disabled={busy}
            aria-describedby={about}
            onChange={(event) => onFinish(event.target.checked)}
          />
          Fertig
        </label>
      )}
    </li>
  );
}
