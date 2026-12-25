import { Undo2 } from "lucide-react";
import { useEffect, useState } from "react";
import {
  type CalendarEvent_Serialize as CalendarEvent,
  commands,
  type Item_Serialize as Item,
} from "./bindings.ts";
import { whenOf } from "./days.ts";
import { ask, explain } from "./problems.ts";
import { useAction } from "./useAction.ts";

const name = ({ details }: CalendarEvent) => `„${details.title}“, ${whenOf(details)}`;

function describe(before: CalendarEvent | null, after: CalendarEvent | null): string {
  if (after === null) return `Aus dem Kalender gelöscht: ${before ? name(before) : "ein Termin"}`;
  if (before === null) return `In den Kalender eingetragen: ${name(after)}`;
  return `Im Kalender geändert: ${name(after)} (vorher: ${name(before)})`;
}

/** What the agent has changed in the calendar, with a button that takes it back as long as nobody has changed the same date since. */
export function EventStep({ change, before, after }: Extract<Item, { kind: "eventChange" }>) {
  /** Nothing until the app has said it. */
  const [canUndo, setCanUndo] = useState<boolean | null>(null);
  const [isUndone, setIsUndone] = useState(false);
  const { busy, problem, run } = useAction();

  useEffect(() => {
    let isGone = false;
    void ask(commands.canUndoEvent(change), explain).then((result) => {
      // Then the click says why it does not work.
      if (!isGone) setCanUndo("message" in result || result.data);
    });
    return () => {
      isGone = true;
    };
  }, [change]);

  const undo = () =>
    run(async () => {
      const result = await ask(commands.undoEvent(change), explain);
      if ("message" in result) return result.message;
      setIsUndone(result.data);
      setCanUndo(false);
      return null;
    });
  return (
    <>
      {describe(before, after)}{" "}
      {canUndo && (
        <button type="button" className="link" onClick={undo} disabled={busy}>
          <Undo2 />Rückgängig machen
        </button>
      )}
      {canUndo === false && (
        <strong>
          {isUndone ? "Rückgängig gemacht." : "Im Kalender steht das inzwischen anders."}
        </strong>
      )}
      {problem && <span role="alert">{problem}</span>}
    </>
  );
}
