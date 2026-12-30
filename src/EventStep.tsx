import { Undo2 } from "lucide-react";
import { type ReactNode, useEffect, useState } from "react";
import {
  type CalendarEvent_Serialize as CalendarEvent,
  commands,
  type Item_Serialize as Item,
  type Todo_Serialize as Todo,
} from "./bindings.ts";
import { inShort, whenOf } from "./days.ts";
import type { NamesInChat } from "./Items.tsx";
import { MoreEntries } from "./MoreEntries.tsx";
import { ask, explain } from "./problems.ts";
import { useAction } from "./useAction.ts";

/** So many lines are shown before the teacher asks for the others. */
const SHOWN = 5;

/** To what something belongs, in a chat that reaches all classes. In all others it is clear. */
export function forClass(classId: number | null, names: NamesInChat): string {
  if (names === null) return "";
  const name = classId === null ? undefined : names.get(classId);
  return name === undefined ? " ohne Klasse" : ` für ${name}`;
}

type Naming<T> = (one: T) => string;

function describe(
  before: CalendarEvent | undefined,
  after: CalendarEvent | undefined,
  name: Naming<CalendarEvent>,
): string {
  if (!after) return `Gelöscht: ${before ? name(before) : "ein Termin"}`;
  if (!before) return `Eingetragen: ${name(after)}`;
  return `Geändert: ${name(after)} (vorher: ${name(before)})`;
}

/** One line, or a list of which the teacher sees the first ones. */
function Lines({ of, lines }: {
  /** Where it was changed. */
  of: string;
  lines: string[];
}) {
  const [showsAll, setShowsAll] = useState(false);
  if (lines.length === 1) return `${of}. ${lines[0]}`;
  const folded = lines.length - SHOWN;
  return (
    <>
      {of}:
      <ul>
        {(showsAll ? lines : lines.slice(0, SHOWN)).map((line, index) => <li key={index}>{line}
        </li>)}
      </ul>
      <MoreEntries folded={folded} showsAll={showsAll} onShowAll={setShowsAll} />
    </>
  );
}

/** What the agent has changed in the calendar with one call, with a button that takes all of it back as long as nobody has changed one of the dates since. */
export function EventStep(
  { change, before, after, names }:
    & Extract<Item, { kind: "eventChange" }>
    & { names: NamesInChat },
) {
  const name = ({ details }: CalendarEvent) =>
    `„${details.title}“${forClass(details.class, names)}, ${whenOf(details)}`;
  // The one that took the place of another one stands at its place.
  const longer = after.length > before.length ? after : before;
  const lines = longer.map((_, place) => describe(before[place], after[place], name));
  return (
    <Undoable
      change={change}
      ways={UNDO_EVENT}
      otherwise="Im Kalender steht das inzwischen anders."
    >
      <Lines of="Kalender" lines={lines} />
    </Undoable>
  );
}

/** What was done with one thing that the teacher has to do. */
function describeTodo(
  before: Todo | undefined,
  after: Todo | undefined,
  nameOfTodo: Naming<Todo>,
): string {
  if (!after) return `Gelöscht: ${before ? nameOfTodo(before) : "ein Eintrag"}`;
  if (!before) return `Eingetragen: ${nameOfTodo(after)}`;
  const wasDone = before.details.done !== null;
  if (wasDone !== (after.details.done !== null)) {
    return `${wasDone ? "Wieder offen" : "Abgehakt"}: ${nameOfTodo(after)}`;
  }
  return `Geändert: ${nameOfTodo(after)} (vorher: ${nameOfTodo(before)})`;
}

/** One line for each of them: first what was there before, and then what is new. */
function linesOf(before: Todo[], after: Todo[], name: Naming<Todo>): string[] {
  const left = [...after];
  // What takes the place of another one keeps its place in the list, which a new one never gets.
  const old = before.map((one) => {
    const place = left.findIndex((other) => other.place === one.place);
    return describeTodo(one, place < 0 ? undefined : left.splice(place, 1)[0], name);
  });
  return [...old, ...left.map((one) => describeTodo(undefined, one, name))];
}

/** What the agent has changed with one call in what the teacher has to do. One button takes all of it back. */
export function TodoStep(
  { change, before, after, names }:
    & Extract<Item, { kind: "todoChange" }>
    & { names: NamesInChat },
) {
  const name = ({ details }: Todo) =>
    `„${details.text}“${forClass(details.class, names)}${
      details.due ? `, bis ${inShort(details.due.day)}` : ""
    }`;
  const lines = linesOf(before, after, name);
  return (
    <Undoable
      change={change}
      ways={UNDO_TODOS}
      otherwise="In deiner Liste steht das inzwischen anders."
    >
      <Lines of="Zu erledigen" lines={lines} />
    </Undoable>
  );
}

/** The commands for one kind of change. All of them answer with yes or no. */
type Command = (change: number) => ReturnType<typeof commands.undoEvent>;
export type UndoWays = { can: Command; undo: Command };
const UNDO_EVENT: UndoWays = { can: commands.canUndoEvent, undo: commands.undoEvent };
const UNDO_TODOS: UndoWays = { can: commands.canUndoTodos, undo: commands.undoTodos };

/** Something that the agent has changed, with a button that takes it back as long as it is still like that. */
export function Undoable({ change, ways, otherwise, children }: {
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
