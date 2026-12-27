import { ArrowRight, CalendarX2, Check, Pencil, Trash2, Undo2 } from "lucide-react";
import { useState } from "react";
import {
  type ChatEntry_Serialize as ChatEntry,
  commands,
  type Lesson_Serialize as Lesson,
  type LessonChange,
  type Section,
  type Situation_Serialize as Situation,
} from "./bindings.ts";
import { clock, inFull, isDay, lessonsInWords, shortDay, whenOf, YEARS } from "./days.ts";
import { Dialog, Wrong } from "./Dialog.tsx";
import { LineEditor } from "./LineEditor.tsx";
import { ChatButton, chatsOf, type Ways, type WaysOfLesson } from "./Prepared.tsx";
import { EXAMPLE, MAX_REMARK, newRemark } from "./Remarks.tsx";
import { PreparationOf, useSituation } from "./Situation.tsx";
import { TimesAndRoom, wrongWithTimes } from "./WeeklyForm.tsx";

/** So many lines of the memory stand for the class and for its series, the last ones. The memory has all of them. */
const NOTES = 3;

/** Where the teacher stands with one lesson on one day, and what can be done with it. */
export function LessonDialog(
  {
    lesson,
    chats,
    news,
    className,
    problem,
    busy,
    onChange,
    onChanged,
    onEdit,
    onAssign,
    onNotes,
    onClose,
    ...ways
  }: {
    lesson: Lesson;
    chats: ChatEntry[];
    /** Another one means that something about the lesson can be different. */
    news: unknown;
    /** Nothing if it belongs to no class yet. */
    className: string | null;
    problem: string | null;
    busy: boolean;
    /** Stores what is different for this lesson, or that it takes place as always. */
    onChange: (change: LessonChange | null) => void;
    /** Something was changed that the week shows too. */
    onChanged: () => void;
    /** Goes to the lesson of the normal week. */
    onEdit: () => void;
    /** Goes to where the entries of the timetable program get their classes. */
    onAssign: () => void;
    /** Goes to everything that the agent remembers about the class. */
    onNotes: (classId: number) => void;
    onClose: () => void;
  } & WaysOfLesson,
) {
  const { day, begins, ends, room, number, state, title, origin } = lesson;
  const [target, setTarget] = useState<Pick<Lesson, "day" | "begins" | "ends" | "room"> | null>(
    null,
  );
  const [wrong, setWrong] = useState<string | null>(null);
  // Without a class nothing belongs to it.
  const part = className === null ? null : origin;
  const { situation, problem: situationProblem, ...changing } = useSituation({
    part,
    day,
    news,
    onChanged,
  });
  const aim = (next: typeof target) => {
    setWrong(null);
    setTarget(next);
  };
  const move = (changed: Partial<typeof target>) => {
    setWrong(null);
    setTarget((now) => now && { ...now, ...changed });
  };
  const places = [
    `${clock(begins)} bis ${clock(ends)} Uhr`,
    number !== null && `${number}. Stunde`,
    room,
  ];
  return (
    <Dialog title={className ?? title ?? "Stunde"} onClose={onClose}>
      <div className="about-lesson">
        <p>
          {inFull(day)}
          <br />
          {places.filter(Boolean).join(", ")}
        </p>
        {state === "cancelled" && (
          <p>
            <strong>Die Stunde fällt aus.</strong>
          </p>
        )}
        {origin.kind === "weekly" && state === "moved" && (
          <p>Verlegt. Sonst wäre sie am {inFull(origin.day)}.</p>
        )}
        {origin.kind === "program" && (
          <>
            <p>
              Diese Stunde kommt aus deinem Stundenplan-Programm und heißt dort „{title}“. Was sich
              dort ändert, steht nach dem nächsten Lesen auch hier.
            </p>
            {className === null && (
              <p>Sie hat noch keine Klasse. Deshalb kennt der Agent sie nicht.</p>
            )}
          </>
        )}
        {target && (
          <form
            onSubmit={(event) => {
              event.preventDefault();
              const reason = isDay(target.day) ? wrongWithTimes(target) : "Wähle den neuen Tag.";
              setWrong(reason);
              if (reason === null) onChange({ kind: "moved", ...target });
            }}
          >
            <div className="fields">
              <label>
                Neuer Tag
                <input
                  type="date"
                  {...YEARS}
                  value={target.day}
                  autoFocus
                  onChange={(event) => move({ day: event.target.value })}
                />
              </label>
              <TimesAndRoom of={target} onChange={move} />
            </div>
            <Wrong message={wrong ?? problem} />
            <div className="actions">
              <button type="submit" className="primary" disabled={busy}>
                <Check />Verlegen
              </button>
              <button type="button" onClick={() => aim(null)}>Zurück</button>
            </div>
          </form>
        )}
        {!target && (
          <>
            <Wrong message={situationProblem} />
            {situation && (
              <>
                <Standing situation={situation} chats={chats} onNotes={onNotes} {...ways} />
                <PreparationOf situation={situation} chats={chats} {...changing} {...ways} />
                {situation.exam && <NextExam exam={situation.exam} />}
                {situation.isOver && state !== "cancelled" && (
                  <HowItWent situation={situation} {...changing} />
                )}
              </>
            )}
            <Wrong message={problem} />
            <div className="actions of-lesson">
              {origin.kind === "weekly" && state === "held" && (
                <button
                  type="button"
                  onClick={() => onChange({ kind: "cancelled" })}
                  disabled={busy}
                >
                  <CalendarX2 />Fällt aus
                </button>
              )}
              {origin.kind === "weekly" && state !== "held" && (
                <button
                  type="button"
                  onClick={() => onChange(null)}
                  disabled={busy}
                >
                  <Undo2 />Doch wie immer
                </button>
              )}
              {origin.kind === "weekly" && (
                <>
                  <button
                    type="button"
                    onClick={() => aim({ day, begins, ends, room })}
                    disabled={busy}
                  >
                    <ArrowRight />Verlegen …
                  </button>
                  <button type="button" onClick={onEdit}>
                    <Pencil />In jeder Woche ändern …
                  </button>
                </>
              )}
              {origin.kind === "program" && className === null && (
                <button type="button" className="primary" onClick={onAssign}>
                  Klasse zuordnen
                </button>
              )}
              <button type="button" onClick={onClose}>Schließen</button>
            </div>
          </>
        )}
      </div>
    </Dialog>
  );
}

/** Where it is in the plan of the school year, the lesson before this one, and what the agent remembers about the class. */
function Standing({ situation, chats, onOpenChat, onNotes }: {
  situation: Situation;
  chats: ChatEntry[];
  onNotes: (classId: number) => void;
} & Pick<Ways, "onOpenChat">) {
  const { before, notes, preparation, sequence } = situation;
  const { class: classId } = preparation.occasion;
  if (classId === null || (!before && notes.length === 0 && !sequence)) return null;
  return (
    <section aria-labelledby="standing">
      <h3 id="standing">Hier stehst du</h3>
      {sequence && (
        <p>
          Nach deinem Schuljahresplan: <strong>„{sequence.title}“</strong>, {placeOf(sequence)}
        </p>
      )}
      {before && (
        <div className="before">
          <p>Die Stunde davor war am {shortDay(before.preparation.occasion.first)}</p>
          {chatsOf(before.preparation, chats).map((chat) => (
            <ChatButton key={chat.id} chat={chat} onOpen={onOpenChat} />
          ))}
          {before.remark && <blockquote>{before.remark.text}</blockquote>}
        </div>
      )}
      {notes.map((section) => <Remembered key={JSON.stringify(section.place)} section={section} />)}
      {(notes.length > 0 || before?.remark) && (
        <button
          type="button"
          className="link"
          onClick={() => onNotes(classId)}
        >
          Alles, was sich der Agent merkt
        </button>
      )}
    </section>
  );
}

/** Which of its lessons this one is, or these are. */
const placeOf = ({ first, last, lessons }: NonNullable<Situation["sequence"]>) =>
  first === last
    ? `Stunde ${first} von ${lessons}`
    : `Stunden ${first} ${last === first + 1 ? "und" : "bis"} ${last} von ${lessons}`;

function Remembered({ section: { place, notes } }: { section: Section }) {
  return (
    <div className="remembered">
      <h4>
        {place.kind === "series" ? `Unterrichtssequenz „${place.name}“` : "Über die Klasse"}
      </h4>
      <ul>{notes.slice(-NOTES).map(({ id, text }) => <li key={id} title={text}>{text}</li>)}</ul>
    </div>
  );
}

function NextExam({ exam: { event, lessons, isMinimum } }: {
  exam: NonNullable<Situation["exam"]>;
}) {
  return (
    <section aria-labelledby="next-exam">
      <h3 id="next-exam">Nächste Prüfung</h3>
      <p>
        <strong>{event.details.title}</strong>, {whenOf(event.details)}. Von jetzt an{" "}
        {lessons === 1 && !isMinimum ? "ist" : "sind"} es bis dahin {isMinimum && "mindestens "}
        {lessonsInWords(lessons)}.
      </p>
    </section>
  );
}

/** What the teacher says about a lesson that is over. */
function HowItWent({ situation, busy, change }: {
  situation: Situation;
} & Pick<ReturnType<typeof useSituation>, "busy" | "change">) {
  const { remark, preparation } = situation;
  /** While the teacher writes. */
  const [text, setText] = useState<string | null>(null);
  const known = remark ?? newRemark(preparation.occasion);
  if (!known) return null;
  return (
    <section aria-labelledby="went">
      <h3 id="went">Wie lief es?</h3>
      {remark && text === null
        ? (
          <>
            <blockquote>{remark.text}</blockquote>
            <div className="actions">
              <button type="button" onClick={() => setText(remark.text)}>
                <Pencil />Ändern
              </button>
              <button
                type="button"
                disabled={busy}
                onClick={() => void change(() => commands.deleteRemark(remark.lesson))}
              >
                <Trash2 />Löschen
              </button>
            </div>
          </>
        )
        : (
          <LineEditor
            label="In einem Satz"
            placeholder={EXAMPLE}
            text={text ?? ""}
            maxLength={MAX_REMARK}
            busy={busy}
            onChange={setText}
            onSave={() =>
              void change(
                () => commands.writeRemark({ ...known, text: text ?? "" }),
                () => setText(null),
              )}
            onCancel={remark ? () => setText(null) : null}
          />
        )}
    </section>
  );
}
