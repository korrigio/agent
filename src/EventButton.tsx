import { CalendarDays, CalendarOff, GraduationCap, type LucideIcon } from "lucide-react";
import type { CalendarEvent_Serialize as CalendarEvent, EventKind, Mark } from "./bindings.ts";
import { ClassDot } from "./ClassDot.tsx";
import { beginOn, whenOf } from "./days.ts";
import { inWords, ReadinessMark, readinessOf } from "./Prepared.tsx";

export const ICONS: Record<EventKind, LucideIcon> = {
  exam: GraduationCap,
  other: CalendarDays,
  noLessons: CalendarOff,
};

/** A date on one of its days. A click changes it. */
export function EventButton({ event, day, className, marks, onEdit }: {
  event: CalendarEvent;
  day: string;
  /** The class to which it belongs, or that it has none. */
  className: string;
  /** What is prepared for the exams. */
  marks: Mark[];
  onEdit: (event: CalendarEvent) => void;
}) {
  const { title, kind } = event.details;
  const readiness = kind === "exam" ? readinessOf(marks, { kind: "date", id: event.id }) : null;
  const about = [title, className, whenOf(event.details), inWords(readiness)].filter(Boolean)
    .join(", ");
  const begin = beginOn(day, event.details);
  return (
    <button
      type="button"
      className={`event ${kind}`}
      aria-label={`Ändern: ${about}`}
      title={about}
      onClick={() => onEdit(event)}
    >
      <ClassDot classId={event.details.class} />
      {begin && <span>{begin}</span>}
      <ReadinessMark readiness={readiness} />
      {title}
    </button>
  );
}
