import { Undo2 } from "lucide-react";
import { type ReactNode, useEffect, useState } from "react";
import {
  type CalendarEvent_Serialize as CalendarEvent,
  commands,
  type Item_Serialize as Item,
  type Todo_Serialize as Todo,
} from "./bindings.ts";
import { inShort, whenOf } from "./days.ts";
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
  return (
    <Undoable
      change={change}
      ways={UNDO_EVENT}
      otherwise="Im Kalender steht das inzwischen anders."
    >
      {describe(before, after)}
    </Undoable>
  );
}

const nameOfTodo = ({ details: { text, due } }: Todo) =>
  `„${text}“${due ? `, bis ${inShort(due.day)}` : ""}`;

/** What was done with one thing that the teacher has to do. */
function describeTodo(before: Todo | undefined, after: Todo | undefined): string {
  if (!after) return `Gelöscht: ${before ? nameOfTodo(before) : "ein Eintrag"}`;
  if (!before) return `Eingetragen: ${nameOfTodo(after)}`;
  const wasDone = before.details.done !== null;
  if (wasDone !== (after.details.done !== null)) {
    return `${wasDone ? "Wieder offen" : "Abgehakt"}: ${nameOfTodo(after)}`;
  }
  return `Geändert: ${nameOfTodo(after)} (vorher: ${nameOfTodo(before)})`;
}

/** One line for each of them: first what was there before, and then what is new. */
function linesOf(before: Todo[], after: Todo[]): string[] {
  const left = [...after];
  // What takes the place of another one keeps its place in the list, which a new one never gets.
  const old = before.map((one) => {
    const place = left.findIndex((other) => other.place === one.place);
    return describeTodo(one, place < 0 ? undefined : left.splice(place, 1)[0]);
  });
  return [...old, ...left.map((one) => describeTodo(undefined, one))];
}

/** What the agent has changed with one call in what the teacher has to do. One button takes all of it back. */
export function TodoStep({ change, before, after }: Extract<Item, { kind: "todoChange" }>) {
  const lines = linesOf(before, after);
  return (
    <Undoable
      change={change}
      ways={UNDO_TODOS}
      otherwise="In deiner Liste steht das inzwischen anders."
    >
      {lines.length === 1 ? `Zu erledigen. ${lines[0]}` : (
        <>
          Zu erledigen:
          <ul>{lines.map((line, index) => <li key={index}>{line}</li>)}</ul>
        </>
      )}
    </Undoable>
  );
}

/** The commands for one kind of change. All of them answer with yes or no. */
type Command = (change: number) => ReturnType<typeof commands.undoEvent>;
type UndoWays = { can: Command; undo: Command };
const UNDO_EVENT: UndoWays = { can: commands.canUndoEvent, undo: commands.undoEvent };
const UNDO_TODOS: UndoWays = { can: commands.canUndoTodos, undo: commands.undoTodos };

/** Something that the agent has changed, with a button that takes it back as long as it is still like that. */
function Undoable({ change, ways, otherwise, children }: {
  change: number;
  ways: UndoWays;
  /** What it says when it cannot be taken back any more. */
  otherwise: string;
  children: ReactNode;
}) {
  /** Nothing until the app has said it. */
  const [canUndo, setCanUndo] = useState<boolean | null>(null);
  const [isUndone, setIsUndone] = useState(false);
  const { busy, problem, run } = useAction();

  useEffect(() => {
    let isGone = false;
    void ask(ways.can(change), explain).then((result) => {
      // Then the click says why it does not work.
      if (!isGone) setCanUndo("message" in result || result.data);
    });
    return () => {
      isGone = true;
    };
  }, [change, ways]);

  const undo = () =>
    run(async () => {
      const result = await ask(ways.undo(change), explain);
      if ("message" in result) return result.message;
      setIsUndone(result.data);
      setCanUndo(false);
      return null;
    });
  return (
    <>
      {children} {canUndo && (
        <button type="button" className="link" onClick={undo} disabled={busy}>
          <Undo2 />Rückgängig machen
        </button>
      )}
      {canUndo === false && (
        <strong>
          {isUndone ? "Rückgängig gemacht." : otherwise}
        </strong>
      )}
      {problem && <span role="alert">{problem}</span>}
    </>
  );
}
