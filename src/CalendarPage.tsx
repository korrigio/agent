import { Plus } from "lucide-react";
import { useCallback, useMemo, useState } from "react";
import {
  type CalendarEvent_Serialize as CalendarEvent,
  type CalendarSpan,
  type ChatEntry_Serialize as ChatEntry,
  type Class_Serialize as Class,
  commands,
  type EventDetails_Serialize as EventDetails,
  type Holiday_Serialize as Holiday,
  type ListedTodo_Serialize as ListedTodo,
  type Mark,
} from "./bindings.ts";
import { ClassDot } from "./ClassDot.tsx";
import {
  inFull,
  inWords,
  isOn,
  monthOf,
  nameOfMonth,
  plusMonths,
  today,
  WEEKDAYS,
  weeksOf,
  whenOf,
} from "./days.ts";
import { EventButton, ICONS } from "./EventButton.tsx";
import { EventForm } from "./EventForm.tsx";
import { Holidays, type HolidaysProps, nameOfHoliday } from "./Holidays.tsx";
import type { WaysOfLesson } from "./Prepared.tsx";
import { SpanHead } from "./SpanHead.tsx";
import { isUndecided, TimetableFailed } from "./Timetable.tsx";
import { type OnAboutTodo, TodoButton, Todos, todosOn, useTodos } from "./Todos.tsx";
import { useAction, useChanges, useReading } from "./useAction.ts";
import { useMinute } from "./useMinute.ts";
import type { Timetable } from "./useTimetable.ts";
import { Week } from "./Week.tsx";
import { type Hidden, WholeYear } from "./WholeYear.tsx";

/** So many of the next dates stand beside the month. */
const NEXT = 10;

/** What the form is about: a date that is there, or a new one. */
type Draft = { replaces: number | null; details: EventDetails };

const NO_CHATS: ChatEntry[] = [];
const NO_MARKS: Mark[] = [];
const SPANS: Record<CalendarSpan, string> = { month: "Monat", week: "Woche", year: "Jahr" };

/** A month with all dates and holidays, and the dates that come next, a week with the lessons too, or a whole school year. */
export function CalendarPage(
  {
    classes,
    chats,
    holidays,
    timetable,
    span,
    onSpan,
    onSettings,
    onNotes,
    onSubstitute,
    onAboutTodo,
    hidden,
    onHide,
    onYear,
    ...ways
  }:
    & {
      classes: Class[];
      /** A new list can mean that the agent has entered something. */
      chats: ChatEntry[] | null;
      holidays: HolidaysProps;
      timetable: Timetable;
      /** How much the teacher wants to see. Nothing as long as they have not chosen. */
      span: CalendarSpan | null;
      onSpan: (span: CalendarSpan) => void;
      /** Goes to the calendar in the settings. */
      onSettings: () => void;
      /** Goes to everything that the agent remembers about a class. */
      onNotes: (classId: number) => void;
      onAboutTodo: OnAboutTodo;
      /** What the teacher does not want to see in the school year. */
      hidden: Hidden;
      onHide: (hidden: Hidden) => void;
      /** Goes to the plan of a class for the school year with this first day. */
      onYear: (classId: number, year: string) => void;
    }
    & WaysOfLesson,
) {
  const [month, setMonth] = useState(() => monthOf(today()));
  const [draft, setDraft] = useState<Draft | null>(null);
  const action = useAction();
  const { busy, problem, setProblem } = action;

  const { state, loading } = holidays;
  const { renewed } = loading;
  const question = useCallback(() => commands.readCalendar(state), [state]);
  const { answer: overview, problem: listProblem, renew } = useReading(question);
  const minute = useMinute();
  const news = useMemo(() => ({ chats, renewed, minute }), [chats, renewed, minute]);
  const events = overview?.events ?? [];
  const marks = overview?.marks ?? NO_MARKS;
  /** With a timetable the week says more. Neither is shown before the app knows that. */
  const byItself = overview?.hasTimetable ? "week" : overview || listProblem ? "month" : null;
  const shown = span ?? byItself;
  /** The dates without lessons as a text, which stays the same as long as nothing about them has changed. */
  const noLessons = JSON.stringify(events.filter(({ details }) => details.kind === "noLessons"));
  /** Holidays and dates without lessons take lessons out, so they are news for them too. */
  const newsForWeek = useMemo(
    () => ({ renewed, timetable: timetable.renewed, noLessons, minute }),
    [renewed, timetable.renewed, noLessons, minute],
  );
  /** Lessons in which an exam is written do not count for a plan. */
  const exams = JSON.stringify(events.filter(({ details }) => details.kind === "exam"));
  const newsForYear = useMemo(() => ({ newsForWeek, chats, exams }), [newsForWeek, chats, exams]);
  const change = useChanges(action, renew, news);
  /** The days of some of them are those of their lessons. */
  const newsOfTodos = useMemo(() => ({ news, newsForWeek }), [news, newsForWeek]);
  const todos = useTodos(newsOfTodos);

  const now = today();
  const known = overview?.holidays ?? null;
  const next = events.filter(({ details }) => details.last >= now).slice(0, NEXT);

  const nameOfClass = (id: number | null) =>
    classes.find((one) => one.id === id)?.name ?? "Ohne Klasse";
  const open = (draft: Draft | null) => {
    setProblem(null);
    setDraft(draft);
  };
  const enter = (day: string) =>
    open({
      replaces: null,
      details: {
        class: classes.length === 1 ? classes[0].id : null,
        kind: "exam",
        title: "",
        first: day,
        last: day,
        begins: null,
        ends: null,
        note: "",
      },
    });
  const edit = ({ id, details }: CalendarEvent) => open({ replaces: id, details });
  const close = () => open(null);

  const message = listProblem ?? timetable.sourceProblem ?? (draft ? null : problem);
  const hasState = state !== null;
  /** Until the teacher has chosen a state it stands above the month, and then out of the way. */
  const choice = <Holidays {...holidays} loaded={known?.loaded} />;
  /** The holidays were only loaded for some years. */
  const isUnknown = known !== null &&
    (month < monthOf(known.first) || month > monthOf(known.last));
  const undecided = timetable.source?.kinds.filter(isUndecided).length ?? 0;
  return (
    <div className="calendar">
      <h1>Kalender</h1>
      <p>
        Der Agent kennt die Ferien, die Termine der Klasse oder des Bereichs, zu dem ein Chat
        gehört, was du dafür zu erledigen hast, die Stunden der Klasse und was du nach den Stunden
        schreibst. Bereitet ein Chat eine Stunde vor, kennt er auch die Stunde davor mit dem Namen
        ihres Chats und ihren Dateien. In einem Chat ohne Klasse kennt er die Termine, die Stunden
        und die Schuljahrespläne aller Klassen und Bereiche und alles, was du zu erledigen hast. Mit
        deinen Nachrichten geht das an die KI, die du verbunden hast. Sagst du ihm im Chat einen
        Termin oder was du noch erledigen musst, trägt er es hier ein, auch alle Termine aus einer
        Datei.
      </p>
      {message && <p role="alert">{message}</p>}
      <TimetableFailed timetable={timetable} onSettings={onSettings} />
      {undecided > 0 && (
        <div role="status" className="to-assign">
          <p>
            {undecided === 1
              ? "Eine Art von Stunden aus deinem Stundenplan hat noch keine Klasse."
              : `${undecided} Arten von Stunden aus deinem Stundenplan haben noch keine Klasse.`}
          </p>
          <button type="button" onClick={onSettings}>Klassen zuordnen</button>
        </div>
      )}
      {!hasState && choice}
      <div className="spans" role="group" aria-label="Ansicht">
        {(Object.keys(SPANS) as CalendarSpan[]).map((one) => (
          <button
            type="button"
            key={one}
            aria-pressed={one === shown}
            onClick={() => onSpan(one)}
          >
            {SPANS[one]}
          </button>
        ))}
      </div>
      {shown === "week" && (
        <Week
          classes={classes}
          chats={chats ?? NO_CHATS}
          marks={marks}
          onNotes={onNotes}
          onSubstitute={onSubstitute}
          {...ways}
          state={state}
          events={events}
          free={known?.days ?? []}
          news={newsForWeek}
          hasProgram={timetable.source !== null}
          onEvent={edit}
          todos={todos}
          onEnter={enter}
          onSettings={onSettings}
        />
      )}
      {shown === "year" && (
        <WholeYear
          classes={classes}
          state={state}
          events={events}
          todos={todos}
          news={newsForYear}
          hidden={hidden}
          onHide={onHide}
          onEvent={edit}
          onEnter={() => enter(now)}
          onYear={onYear}
        />
      )}
      <div className="month-and-next" hidden={shown !== "month"}>
        <section aria-labelledby="month">
          <SpanHead
            id="month"
            unit="Monat"
            dates={nameOfMonth(month)}
            onMove={(by) => setMonth(plusMonths(month, by))}
            onToday={() => setMonth(monthOf(now))}
          >
            <button type="button" className="primary" onClick={() => enter(now)}>
              <Plus />Neuer Termin
            </button>
          </SpanHead>
          <table aria-labelledby="month">
            <thead>
              <tr>
                {WEEKDAYS.map((name) => (
                  <th key={name} scope="col" abbr={name}>{name.slice(0, 2)}</th>
                ))}
              </tr>
            </thead>
            <tbody>
              {weeksOf(month).map((week) => (
                <tr key={week[0]}>
                  {week.map((day, weekday) => (
                    <Day
                      key={day}
                      day={day}
                      isMonday={weekday === 0}
                      isOutside={monthOf(day) !== month}
                      isToday={day === now}
                      free={known?.days.filter((one) => isOn(day, one)) ?? []}
                      events={events.filter(({ details }) => isOn(day, details))}
                      todos={todosOn(day, todos)}
                      onTodo={todos.onEdit}
                      nameOfClass={nameOfClass}
                      marks={marks}
                      onEnter={enter}
                      onEdit={edit}
                    />
                  ))}
                </tr>
              ))}
            </tbody>
          </table>
          {isUnknown && (
            <p className="hint">
              Ferien und Feiertage sind nur vom {inWords(known.first)} bis zum {inWords(known.last)}
              {" "}
              bekannt.
            </p>
          )}
        </section>
        <section aria-labelledby="next" className="next">
          <h2 id="next">Nächste Termine</h2>
          {overview && next.length === 0 && (
            <p className="hint">
              Noch nichts eingetragen. Klicke im Kalender auf einen Tag.
            </p>
          )}
          <ul>
            {next.map((event) => {
              const { kind, title, class: of } = event.details;
              const Icon = ICONS[kind];
              return (
                <li key={event.id}>
                  <button type="button" className="plain" onClick={() => edit(event)}>
                    <Icon />
                    <span>
                      <strong>{title}</strong>
                      <small>{whenOf(event.details)}</small>
                      <small>
                        <ClassDot classId={of} />
                        {nameOfClass(of)}
                      </small>
                    </span>
                  </button>
                </li>
              );
            })}
          </ul>
        </section>
      </div>
      <Todos todos={todos} classes={classes} onAbout={onAboutTodo} />
      {hasState && choice}
      {draft && (
        <EventForm
          id={draft.replaces}
          chats={chats ?? NO_CHATS}
          news={news}
          onChanged={renew}
          {...ways}
          details={draft.details}
          classes={classes}
          problem={problem}
          busy={busy}
          onSave={(details) =>
            change(() => commands.writeEvent(draft.replaces, details), () => setDraft(null))}
          onDelete={draft.replaces === null
            ? null
            : () => change(() => commands.deleteEvent(draft.replaces!), () => setDraft(null))}
          onClose={close}
        />
      )}
    </div>
  );
}

/** One day of the month. A click beside the dates enters a new one. */
function Day(
  {
    day,
    isMonday,
    isOutside,
    isToday,
    free,
    events,
    todos,
    marks,
    nameOfClass,
    onEnter,
    onEdit,
    onTodo,
  }: {
    day: string;
    isMonday: boolean;
    /** It belongs to the month before or after. */
    isOutside: boolean;
    isToday: boolean;
    /** The holidays on this day. */
    free: Holiday[];
    events: CalendarEvent[];
    /** What has to be done until this day. */
    todos: ListedTodo[];
    marks: Mark[];
    nameOfClass: (id: number | null) => string;
    onEnter: (day: string) => void;
    onEdit: (event: CalendarEvent) => void;
    onTodo: (todo: ListedTodo) => void;
  },
) {
  // In every week once is enough to read. The others say it to screen readers.
  const named = free.filter(({ first }) => first === day || isMonday);
  const names = free.map((one) => `, ${nameOfHoliday(one)}`).join("");
  const state = [isOutside && "outside", free.length > 0 && "free"].filter(Boolean).join(" ");
  return (
    <td className={state || undefined} aria-current={isToday ? "date" : undefined}>
      <button
        type="button"
        className="plain day"
        aria-label={`${inFull(day)}${names}: Termin eintragen`}
        onClick={() => onEnter(day)}
      >
        <span>{Number(day.slice(8))}</span>
      </button>
      {named.map((one) => (
        <small key={`${one.name} ${one.only}`} title={nameOfHoliday(one)} aria-hidden>
          {nameOfHoliday(one)}
        </small>
      ))}
      {events.map((event) => (
        <EventButton
          key={event.id}
          event={event}
          day={day}
          className={nameOfClass(event.details.class)}
          marks={marks}
          onEdit={onEdit}
        />
      ))}
      {todos.map((todo) => (
        <TodoButton
          key={todo.id}
          todo={todo}
          className={nameOfClass(todo.details.class)}
          onEdit={onTodo}
        />
      ))}
    </td>
  );
}
