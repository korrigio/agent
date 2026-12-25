import type { CalendarEvent_Serialize as CalendarEvent } from "./bindings.ts";
import { beginOn, whenOf } from "./days.ts";

/** A date on one of its days. A click changes it. */
export function EventButton({ event, day, className, onEdit }: {
  event: CalendarEvent;
  day: string;
  /** The class to which it belongs, or that it has none. */
  className: string;
  onEdit: (event: CalendarEvent) => void;
}) {
  const { title, kind } = event.details;
  const about = `${title}, ${className}, ${whenOf(event.details)}`;
  const begin = beginOn(day, event.details);
  return (
    <button
      type="button"
      className={`event ${kind}`}
      aria-label={`Ändern: ${about}`}
      title={about}
      onClick={() => onEdit(event)}
    >
      {begin && <span>{begin}</span>}
      {title}
    </button>
  );
}
