import { Check, MessageSquarePlus, Trash2 } from "lucide-react";
import { useId, useMemo, useState } from "react";
import {
  type CalendarEvent_Serialize as CalendarEvent,
  type ChatEntry_Serialize as ChatEntry,
  commands,
  type Occasion_Serialize as Occasion,
  type Over_Serialize as Over,
  type Preparation_Serialize as Preparation,
  type Remark,
  type Upcoming_Serialize as LessonsAndDates,
} from "./bindings.ts";
import { ClassDot } from "./ClassDot.tsx";
import { clock, inShort, plusDays, shortDay, weekdayAndDay } from "./days.ts";
import { LineEditor } from "./LineEditor.tsx";
import { chatsOf, Finished, Prepared, type Ways } from "./Prepared.tsx";
import { EXAMPLE, MAX_REMARK, newRemark } from "./Remarks.tsx";
import { useAction, useChanges, useReading } from "./useAction.ts";
import { useMinute } from "./useMinute.ts";

/** A lesson about which the teacher is just writing. */
type Writing = Over & { draft: Remark };

const NOTHING: LessonsAndDates = { today: "", lessons: [], exams: [], dates: [], over: [] };

export const keyOf = ({ parts }: Occasion) => JSON.stringify(parts[0]);

/** The first day is "Heute" or "Morgen" when it is that. */
const dayFrom = (today: string, name: (day: string) => string) => (day: string) =>
  day === today ? "Heute" : day === plusDays(today, 1) ? "Morgen" : name(day);

/** The next lessons and exams with what is prepared, the other dates that are near, and how the last lessons went. Without any of it there is nothing. */
export function Upcoming({ classNames, chats, news, ...actions }: {
  classNames: Map<number, string>;
  chats: ChatEntry[];
  /** Another one means that there can be other lessons. */
  news: unknown;
} & Ways) {
  const { answer: known, problem: listProblem, renew } = useReading(commands.readUpcoming);
  const [writing, setWriting] = useState<Writing | null>(null);
  const minute = useMinute();
  const action = useAction();
  const { busy, problem, setProblem } = action;

  const all = useMemo(() => ({ classNames, chats, news, minute }), [
    classNames,
    chats,
    news,
    minute,
  ]);
  const change = useChanges(action, renew, all);

  const message = problem ?? listProblem;
  const { today, lessons, exams, dates, over } = known ?? NOTHING;
  const count = lessons.length + exams.length + dates.length + over.length;
  if (!message && count === 0 && !writing) return null;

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
      {dates.length > 0 && (
        <section aria-label="Termine">
          <h2>Termine</h2>
          <ul>
            {dates.map(({ id, details }) => (
              <li key={id}>
                <When {...details} today={today} hasDay />
                <span>
                  <ClassDot classId={details.class} />
                  <strong>{details.title}</strong>
                  <small>{nameOfClass(details.class)}</small>
                </span>
              </li>
            ))}
          </ul>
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
                  <ClassDot classId={occasion.class} />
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
              placeholder={EXAMPLE}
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

function When({ first, last, begins, ends, today, hasDay }: {
  today: string;
  /** The heading does not say the day. */
  hasDay: boolean;
} & Pick<CalendarEvent["details"], "first" | "last" | "begins" | "ends">) {
  return (
    <span className="when">
      {hasDay && <span>{dayFrom(today, shortDay)(first)}</span>}
      {hasDay && last !== first && <small>bis {shortDay(last)}</small>}
      {begins !== null && <span>{clock(begins)}</span>}
      {ends !== null && <small>bis {clock(ends)}</small>}
    </span>
  );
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
  } & Ways,
) {
  const { occasion, chosen } = preparation;
  const { title, room, state, isFinished } = occasion;
  const about = useId();
  const isCancelled = state === "cancelled";
  const isEmpty = chatsOf(preparation, chats).length === 0;
  return (
    <li className={isCancelled ? "cancelled" : undefined}>
      <When {...occasion} today={today} hasDay={title !== null} />
      <div>
        <span id={about}>
          <ClassDot classId={occasion.class} />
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
        <Prepared
          preparation={preparation}
          chats={chats}
          onOpenChat={onOpenChat}
          onOpenFile={onOpenFile}
        >
          {isEmpty && !isFinished && !isCancelled && occasion.class !== null && (
            <button
              type="button"
              className="plain none"
              aria-describedby={about}
              title="Einen Chat dafür beginnen"
              onClick={() => onPrepare(occasion)}
            >
              <MessageSquarePlus />
              <span>{chosen.length > 0 ? "Chat beginnen" : "Noch nichts vorbereitet"}</span>
            </button>
          )}
        </Prepared>
      </div>
      {!isCancelled && occasion.class !== null && (
        <Finished isFinished={isFinished} busy={busy} about={about} onChange={onFinish} />
      )}
    </li>
  );
}
