import { ArrowRight, CalendarX2, Check, Pencil, Undo2 } from "lucide-react";
import { useState } from "react";
import type { Lesson_Serialize as Lesson, LessonChange } from "./bindings.ts";
import { clock, inFull, isDay, YEARS } from "./days.ts";
import { Dialog, Wrong } from "./Dialog.tsx";
import { TimesAndRoom, wrongWithTimes } from "./WeeklyForm.tsx";

/** What can be done with one lesson on one day. */
export function LessonDialog(
  { lesson, className, problem, busy, onChange, onEdit, onAssign, onClose }: {
    lesson: Lesson;
    /** Nothing if it belongs to no class yet. */
    className: string | null;
    problem: string | null;
    busy: boolean;
    /** Stores what is different for this lesson, or that it takes place as always. */
    onChange: (change: LessonChange | null) => void;
    /** Goes to the lesson of the normal week. */
    onEdit: () => void;
    /** Goes to where the entries of the timetable program get their classes. */
    onAssign: () => void;
    onClose: () => void;
  },
) {
  const { day, begins, ends, room, number, state, title, origin } = lesson;
  const [target, setTarget] = useState<Pick<Lesson, "day" | "begins" | "ends" | "room"> | null>(
    null,
  );
  const [wrong, setWrong] = useState<string | null>(null);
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
            <Wrong message={problem} />
            <div className="actions">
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
