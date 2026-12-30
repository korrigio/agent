import {
  CalendarHeart,
  CalendarRange,
  Eye,
  EyeOff,
  ListOrdered,
  ListTodo,
  Plus,
} from "lucide-react";
import type { LucideIcon } from "lucide-react";
import { useCallback, useState } from "react";
import {
  type CalendarEvent_Serialize as CalendarEvent,
  type Class_Serialize as Class,
  commands,
  type EventKind,
  type FederalState,
  type Holiday_Serialize as Holiday,
  type ListedTodo_Serialize as ListedTodo,
  type PlannedSequence_Serialize as PlannedSequence,
} from "./bindings.ts";
import { ClassDot } from "./ClassDot.tsx";
import { isArea, ofKind } from "./classKind.ts";
import {
  dayAndMonth,
  daysBetween,
  isOn,
  nameOfYear,
  plusDays,
  shortDay,
  today,
  whenOf,
} from "./days.ts";
import { ICONS } from "./EventButton.tsx";
import { nameOfHoliday } from "./Holidays.tsx";
import { IconButton } from "./IconButton.tsx";
import { SpanHead } from "./SpanHead.tsx";
import type { useTodos } from "./Todos.tsx";
import { useAction, useChanges, useReading } from "./useAction.ts";
import { bandOf, Months, placesIn } from "./yearPlaces.tsx";

/** The rows that the teacher does not want to see, by their class or area. Nothing in it stands for the school. */
export type Hidden = (number | null)[];

/** One row: the school, a class or an area. */
type Row = {
  id: number | null;
  name: string;
  /** Only a class has them. */
  sequences: PlannedSequence[] | null;
  /** Only the school has them. In the other rows they are gaps. */
  holidays: Holiday[];
  events: CalendarEvent[];
  todos: ListedTodo[];
};

/** What stands in a row, in words. */
type Line = {
  key: string;
  icon: LucideIcon;
  text: string;
  when: string;
  /** The first day and the last one. Nothing for a sequence for which no lessons are known. */
  first: string | null;
  last: string | null;
  isNow?: boolean;
  /** Without it there is nothing more to see. */
  onOpen?: () => void;
};

/** What the small marks in a row mean. */
const MARKS: [EventKind | "todo", string][] = [
  ["exam", "Prüfung"],
  ["other", "Termin"],
  ["noLessons", "Kein Unterricht"],
  ["todo", "Zu erledigen"],
];

/** Holidays of so many days have room for their name above the others. */
const NAMED_DAYS = 5;

const from = (first: string, last: string) =>
  first === last ? shortDay(first) : `${dayAndMonth(first)} bis ${dayAndMonth(last)}`;

/** The school year of everything: a row for the school, one for each class and one for each area, and the same in words. */
export function WholeYear(
  { classes, state, events, todos, news, hidden, onHide, onEvent, onEnter, onYear }: {
    classes: Class[];
    /** Whose holidays take lessons out. */
    state: FederalState | null;
    /** All dates. */
    events: CalendarEvent[];
    todos: ReturnType<typeof useTodos>;
    /** Another one means that plans or lessons can be different. */
    news: unknown;
    hidden: Hidden;
    onHide: (hidden: Hidden) => void;
    onEvent: (event: CalendarEvent) => void;
    /** Enters a new date. */
    onEnter: () => void;
    onYear: (classId: number, year: string) => void;
  },
) {
  /** The first day of a school year. Nothing for the one that the app chooses. */
  const [wanted, setWanted] = useState<string | null>(null);
  const question = useCallback(async () => {
    const result = await commands.readWholeYear(state, wanted);
    return result.status === "ok" ? { ...result, data: { wanted, all: result.data } } : result;
  }, [state, wanted]);
  const { answer, problem, renew } = useReading(question);
  useChanges(useAction(), renew, news);

  // What belongs to another year does not stand under this one until the right one is there.
  const known = answer?.wanted === wanted ? answer.all : null;
  const year = wanted ?? known?.year;
  const now = today();
  const head = (
    <SpanHead
      id="year"
      unit="Schuljahr"
      dates={year && `Schuljahr ${nameOfYear(year)}`}
      onMove={(by) => {
        // The name of a school year is its first day.
        if (year) setWanted(`${Number(year.slice(0, 4)) + by}${year.slice(4)}`);
      }}
      onToday={() => setWanted(null)}
    >
      <button type="button" className="primary" onClick={onEnter}>
        <Plus />Neuer Termin
      </button>
    </SpanHead>
  );
  if (!known) {
    return (
      <section aria-labelledby="year" className="whole-year">
        {head}
        {problem && <p role="alert">{problem}</p>}
      </section>
    );
  }

  const { last, holidays, knowsHolidays, plans } = known;
  const rowOf = (id: number | null, name: string, isClass: boolean): Row => ({
    id,
    name,
    sequences: isClass ? plans.find((plan) => plan.class === id)?.sequences ?? [] : null,
    holidays: id === null ? holidays : [],
    events: events.filter(({ details }) =>
      details.class === id && details.last >= known.year && details.first <= last
    ),
    todos: todos.all.filter(({ details: { class: of, due, done } }) =>
      of === id && done === null && due !== null && due.day >= known.year && due.day <= last
    ),
  });
  const rows = [
    rowOf(null, "Schule", false),
    ...[...ofKind("class", classes), ...ofKind("area", classes)]
      .map((one) => rowOf(one.id, one.name, !isArea(one))),
  ];
  const shown = rows.filter(({ id }) => !hidden.includes(id));
  const away = rows.filter(({ id }) => hidden.includes(id));
  const ways = { onEvent, onTodo: todos.onEdit, onYear: (id: number) => onYear(id, known.year) };
  return (
    <section aria-labelledby="year" className="whole-year">
      {head}
      {problem && <p role="alert">{problem}</p>}
      {state !== null && !knowsHolidays && (
        <p className="hint">Für dieses Schuljahr sind nicht alle Ferien bekannt.</p>
      )}
      {shown.length > 0 && (
        <div className="year-rows">
          <div className="year-row" aria-hidden>
            <span />
            <Months first={known.year} last={last} />
          </div>
          {shown.map((row) => (
            <Band
              key={row.id}
              row={row}
              year={known.year}
              last={last}
              holidays={holidays}
              today={now}
              onHide={() => onHide([...hidden, row.id])}
              {...ways}
            />
          ))}
          <p className="year-marks" aria-hidden>
            {MARKS.map(([kind, name]) => (
              <span key={kind}>
                <i className={`mark ${kind}`} />
                {name}
              </span>
            ))}
          </p>
        </div>
      )}
      {away.length > 0 && (
        <div className="hidden-rows" role="group" aria-label="Ausgeblendet">
          <span>Ausgeblendet:</span>
          {away.map(({ id, name }) => (
            <button
              type="button"
              key={id}
              aria-label={`Wieder einblenden: ${name}`}
              onClick={() => onHide(hidden.filter((one) => one !== id))}
            >
              <Eye />
              <ClassDot classId={id} />
              {name}
            </button>
          ))}
        </div>
      )}
      {shown.length > 0 && (
        <section aria-labelledby="year-in-words" className="year-words">
          <h2 id="year-in-words">Das Schuljahr in Worten</h2>
          {shown.map((row) => (
            <InWords key={row.id} row={row} today={now} year={known.year} last={last} {...ways} />
          ))}
        </section>
      )}
    </section>
  );
}

type RowWays = {
  onEvent: (event: CalendarEvent) => void;
  onTodo: (todo: ListedTodo) => void;
  onYear: (classId: number) => void;
};

/** A row as a picture. Only its name and the button that hides it are for the keyboard and screen readers, which get the rest in words. */
function Band({ row, year, last, holidays, today, onHide, onEvent, onTodo, onYear }: {
  row: Row;
  year: string;
  last: string;
  /** Those of the school year. */
  holidays: Holiday[];
  today: string;
  onHide: () => void;
} & RowWays) {
  const { id, name, sequences } = row;
  const { place, box } = placesIn({ first: year, last });
  const placed = bandOf(sequences ?? []);
  const marks = [
    ...row.events.map((event) => ({
      key: `event ${event.id}`,
      kind: event.details.kind,
      first: event.details.first,
      last: event.details.last,
      title: `${event.details.title}, ${whenOf(event.details)}`,
      onOpen: () => onEvent(event),
    })),
    ...row.todos.flatMap((todo) => {
      const { due, text } = todo.details;
      return due === null ? [] : [{
        key: `todo ${todo.id}`,
        kind: "todo" as const,
        first: due.day,
        last: due.day,
        title: `${text}, ${shortDay(due.day)}`,
        onOpen: () => onTodo(todo),
      }];
    }),
  ];
  return (
    <div className="year-row">
      <div className="name">
        <span title={name}>
          <ClassDot classId={id} />
          {name}
        </span>
        <IconButton
          icon={EyeOff}
          name="Ausblenden"
          label={`Ausblenden: ${name}`}
          onClick={onHide}
        />
      </div>
      <div className="band" aria-hidden>
        {id !== null && placed.map(({ position, state, title, begin, last, end }) => (
          <button
            type="button"
            tabIndex={-1}
            key={position}
            className={`sequence ${state} ${position % 2 === 0 ? "even" : "odd"}`}
            style={box(begin, end)}
            title={`${title}, ${from(begin, last)}`}
            onClick={() => onYear(id)}
          />
        ))}
        {holidays.map((one) => (
          <span
            key={`${one.name} ${one.first}`}
            className={id === null ? "free named" : "free"}
            style={box(one.first, one.last)}
            title={`${nameOfHoliday(one)}, ${from(one.first, one.last)}`}
          >
            {id === null && daysBetween(one.first, one.last) >= NAMED_DAYS && one.first > year &&
              one.last < last && <small>{one.name}</small>}
          </span>
        ))}
        {/* Above the holidays, which can lie over a sequence. */}
        {placed.map(({ position, state, title, begin, end }) => (
          <span key={position} className={`sequence-name ${state}`} style={box(begin, end)}>
            {title}
          </span>
        ))}
        {id !== null && sequences?.length === 0 && (
          <button
            type="button"
            tabIndex={-1}
            className="no-plan"
            onClick={() => onYear(id)}
          >
            Noch kein Plan
          </button>
        )}
        {marks.map(({ key, kind, first, last, title, onOpen }) => (
          <button
            type="button"
            tabIndex={-1}
            key={key}
            className={`mark ${kind}`}
            style={box(first, last)}
            title={title}
            onClick={onOpen}
          />
        ))}
        {isOn(today, { first: year, last }) && (
          <span className="today" style={{ left: `${place(today)}%` }} />
        )}
      </div>
    </div>
  );
}

/** Everything of a row in the order of its days. What is on now and what comes next stands in its first line. */
function InWords({ row, today, year, last, onEvent, onTodo, onYear }: {
  row: Row;
  today: string;
  year: string;
  last: string;
} & RowWays) {
  const { id, name, sequences } = row;
  const lines: Line[] = [
    ...(sequences ?? []).map(({ details, state, first, last }, position) => ({
      key: `sequence ${position}`,
      icon: ListOrdered,
      text: details.title,
      when: first === null || last === null ? "Zeitraum nicht bekannt" : from(first, last),
      first,
      last,
      isNow: state === "current",
    })),
    ...row.holidays.map((one) => ({
      key: `holiday ${one.name} ${one.first}`,
      icon: CalendarHeart,
      text: nameOfHoliday(one),
      when: from(one.first, one.last),
      first: one.first,
      last: one.last,
      isNow: isOn(today, one),
    })),
    ...row.events.map((event) => ({
      key: `event ${event.id}`,
      icon: ICONS[event.details.kind],
      text: event.details.title,
      when: whenOf(event.details),
      first: event.details.first,
      last: event.details.last,
      isNow: isOn(today, event.details),
      onOpen: () => onEvent(event),
    })),
    ...row.todos.map((todo) => {
      const day = todo.details.due?.day ?? null;
      return {
        key: `todo ${todo.id}`,
        icon: ListTodo,
        text: todo.details.text,
        when: day === null ? "" : day < today ? `überfällig seit ${shortDay(day)}` : shortDay(day),
        first: day,
        last: day,
        isNow: day === today,
        onOpen: () => onTodo(todo),
      };
    }),
  ];
  // Those without days stay where they are in the plan: behind the others.
  const placeOf = ({ first }: Line) => first ?? plusDays(last, 1);
  lines.sort((one, other) => daysBetween(placeOf(other), placeOf(one)));
  const isThisYear = isOn(today, { first: year, last });
  const current = isThisYear ? lines.filter(({ isNow }) => isNow) : [];
  const next = isThisYear
    ? lines.find(({ first, isNow }) => !isNow && first !== null && first >= today)
    : undefined;
  const glance = [
    current.length > 0 && `Jetzt: ${current.map(({ text }) => text).join(", ")}`,
    next && `Als Nächstes: ${next.text}, ${next.when}`,
  ].filter(Boolean).join(" · ");
  return (
    <details>
      <summary>
        <ClassDot classId={id} />
        <strong>{name}</strong>
        {glance && <small>{glance}</small>}
      </summary>
      {lines.length === 0 && <p className="hint">In diesem Schuljahr steht hier noch nichts.</p>}
      <ul>
        {lines.map(({ key, icon: Icon, text, when, isNow, onOpen }) => {
          const line = (
            <>
              <Icon />
              <span>
                {text}
                <small>{when}{isNow && isThisYear && ", jetzt"}</small>
              </span>
            </>
          );
          return (
            <li key={key}>
              {onOpen
                ? <button type="button" className="plain" onClick={onOpen}>{line}</button>
                : <div>{line}</div>}
            </li>
          );
        })}
      </ul>
      {sequences !== null && id !== null && (
        <button type="button" onClick={() => onYear(id)}>
          <CalendarRange />
          {sequences.length > 0 ? "Plan öffnen" : "Plan anlegen"}
        </button>
      )}
    </details>
  );
}
