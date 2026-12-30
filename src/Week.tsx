import { ArrowLeftRight, Link2, Plus } from "lucide-react";
import { useCallback, useMemo, useState } from "react";
import {
  type CalendarEvent_Serialize as CalendarEvent,
  type ChatEntry_Serialize as ChatEntry,
  type Class_Serialize as Class,
  commands,
  type FederalState,
  type Holiday_Serialize as Holiday,
  type Lesson_Serialize as Lesson,
  type Mark,
  type Readiness,
  type WeeklyDetails_Serialize as WeeklyDetails,
} from "./bindings.ts";
import { ofKind } from "./classKind.ts";
import { ClassDot } from "./ClassDot.tsx";
import {
  clock,
  dayAndMonth,
  daysFrom,
  inFull,
  isOn,
  mondayOf,
  nameOfWeek,
  numberOfWeek,
  plusDays,
  today,
  WEEKDAYS,
} from "./days.ts";
import { EventButton } from "./EventButton.tsx";
import { nameOfHoliday } from "./Holidays.tsx";
import { LessonDialog } from "./LessonDialog.tsx";
import { inWords, ReadinessMark, readinessOf, type WaysOfLesson } from "./Prepared.tsx";
import { SpanHead } from "./SpanHead.tsx";
import { TodoButton, todosOn, type useTodos } from "./Todos.tsx";
import { useAction, useChanges, useReading } from "./useAction.ts";
import { WeeklyForm } from "./WeeklyForm.tsx";

const STATES: Record<Lesson["state"], string> = {
  held: "",
  moved: "verlegt",
  cancelled: "fällt aus",
};

/** What stands over the week: one lesson, or one of the normal week. */
type Open =
  | { kind: "lesson"; lesson: Lesson }
  | { kind: "weekly"; replaces: number | null; details: WeeklyDetailsDraft };
type WeeklyDetailsDraft = Omit<WeeklyDetails, "class"> & { class: number | null };

/** The lessons and dates from Monday to Sunday, like a timetable: a row for each time at which something begins. */
export function Week(
  {
    classes,
    chats,
    state,
    events,
    todos,
    marks,
    free,
    news,
    hasProgram,
    onEvent,
    onEnter,
    onSettings,
    onNotes,
    ...ways
  }: {
    classes: Class[];
    chats: ChatEntry[];
    /** Whose holidays take lessons out. */
    state: FederalState | null;
    /** All dates. */
    events: CalendarEvent[];
    todos: ReturnType<typeof useTodos>;
    /** What is prepared for the exams. */
    marks: Mark[];
    /** All holidays. */
    free: Holiday[];
    /** Another one means that there can be other lessons. */
    news: unknown;
    /** Lessons come from the timetable program of the school. */
    hasProgram: boolean;
    onEvent: (event: CalendarEvent) => void;
    /** Enters a date on this day. */
    onEnter: (day: string) => void;
    /** Goes to where the timetable program is connected and its entries get their classes. */
    onSettings: () => void;
    /** Goes to everything that the agent remembers about a class. */
    onNotes: (classId: number) => void;
  } & WaysOfLesson,
) {
  const [monday, setMonday] = useState(() => mondayOf(today()));
  const [open, setOpen] = useState<Open | null>(null);
  const action = useAction();
  const { busy, problem, setProblem } = action;

  const question = useCallback(async () => {
    const result = await commands.readWeek(state, monday);
    return result.status === "ok" ? { ...result, data: { monday, all: result.data } } : result;
  }, [state, monday]);
  const { answer: week, problem: listProblem, renew } = useReading(question);
  // Another class can have another name, and one that is gone has no lessons any more. A chat can be gone too.
  const all = useMemo(() => ({ news, classes, chats }), [news, classes, chats]);
  const change = useChanges(action, renew, all);
  /** To-dos move with their lessons. */
  const changeLessons: typeof change = (command, onDone = () => {}) =>
    change(command, () => {
      onDone();
      void todos.renew();
    });

  const show = (next: Open | null) => {
    setProblem(null);
    setOpen(next);
  };
  const close = () => show(null);

  const now = today();
  // Those of the week before do not stand under other days until the new ones are there.
  const known = week?.monday === monday ? week.all : null;
  const lessons = known?.lessons ?? [];
  const letter = known?.letter ?? null;
  // The normal week is the same for all of them.
  const weekly = week?.all.weekly ?? [];
  const on = (day: string) => ({
    events: events.filter(({ details }) => isOn(day, details)),
    lessons: lessons.filter((lesson) => lesson.day === day),
    free: free.filter((one) => isOn(day, one)),
  });
  const days = daysFrom(monday);
  const isBusy = (day: string) =>
    on(day).events.length + on(day).lessons.length + todosOn(day, todos).length > 0;
  const shown = days.slice(0, isBusy(days[6]) ? 7 : isBusy(days[5]) ? 6 : 5);
  const times = [...new Set(lessons.map(({ begins }) => begins))].sort();
  /** Those that can have lessons. */
  const teaching = ofKind("class", classes);
  const nameOfClass = (id: number | null) => classes.find((one) => one.id === id)?.name ?? null;

  const enterLesson = () =>
    show({
      kind: "weekly",
      replaces: null,
      details: {
        class: teaching.length === 1 ? teaching[0].id : null,
        weekday: 1,
        number: null,
        begins: "",
        ends: "",
        room: "",
        weeks: "every",
      },
    });
  const editWeekly = (id: number) => {
    const lesson = weekly.find((one) => one.id === id);
    if (lesson) show({ kind: "weekly", replaces: id, details: lesson.details });
  };
  const isEmpty = known !== null && weekly.length === 0 && !hasProgram;
  const message = listProblem ?? (open ? null : problem);
  const unprepared = (known?.marks ?? []).filter(({ readiness }) => readiness === "nothing").length;
  return (
    <section aria-labelledby="week" className="week">
      <SpanHead
        id="week"
        unit="Woche"
        dates={
          <>
            {nameOfWeek(monday)}
            <small>KW {numberOfWeek(monday)}{letter && `, Woche ${letter.toUpperCase()}`}</small>
          </>
        }
        onMove={(by) => setMonday(plusDays(monday, 7 * by))}
        onToday={() => setMonday(mondayOf(now))}
      >
        {letter && (
          <button
            type="button"
            title="Gilt ab dieser Woche. Die Wochen davor bleiben, wie sie waren."
            disabled={busy}
            onClick={() =>
              changeLessons(() => commands.setWeekLetter(monday, letter === "a" ? "b" : "a"))}
          >
            <ArrowLeftRight />In Woche {letter === "a" ? "B" : "A"} ändern
          </button>
        )}
        <button type="button" onClick={enterLesson} disabled={teaching.length === 0}>
          <Plus />Neue Stunde
        </button>
        <button
          type="button"
          className="primary"
          onClick={() => onEnter(isOn(now, { first: monday, last: days[6] }) ? now : monday)}
        >
          <Plus />Neuer Termin
        </button>
      </SpanHead>
      {message && <p role="alert">{message}</p>}
      {unprepared > 0 && (
        <p>
          {unprepared === 1
            ? "1 Stunde ist noch nicht vorbereitet."
            : `${unprepared} Stunden sind noch nicht vorbereitet.`}
        </p>
      )}
      {isEmpty && (
        <div className="hint">
          <p>
            Hier steht dein Stundenplan, sobald die App ihn kennt. Dann weiß auch der Agent, wann
            eine Klasse wieder Unterricht hat und wie viele Stunden bis zu einer Prüfung bleiben.
          </p>
          <div className="actions">
            <button type="button" onClick={onSettings}>
              <Link2 />Aus WebUntis oder einem anderen Programm
            </button>
            <button type="button" onClick={enterLesson} disabled={teaching.length === 0}>
              <Plus />Selbst eintragen
            </button>
          </div>
          {teaching.length === 0 && <p>Zum Eintragen brauchst du zuerst eine Klasse.</p>}
        </div>
      )}
      <table aria-labelledby="week">
        <colgroup>
          <col className="times" />
          {shown.map((day) => <col key={day} />)}
        </colgroup>
        <thead>
          <tr>
            <td />
            {shown.map((day, index) => (
              <th
                key={day}
                scope="col"
                abbr={WEEKDAYS[index]}
                className={on(day).free.length > 0 ? "free" : undefined}
                aria-current={day === now ? "date" : undefined}
              >
                <button
                  type="button"
                  className="plain day"
                  aria-label={`${inFull(day)}: Termin eintragen`}
                  onClick={() => onEnter(day)}
                >
                  <span>{WEEKDAYS[index].slice(0, 2)}</span> <span>{dayAndMonth(day)}</span>
                </button>
                {on(day).free.map((one) => (
                  <small key={`${one.name} ${one.only}`}>{nameOfHoliday(one)}</small>
                ))}
              </th>
            ))}
          </tr>
        </thead>
        <tbody>
          <tr>
            <th scope="row">Termine</th>
            {shown.map((day) => (
              <td key={day}>
                {on(day).events.map((event) => (
                  <EventButton
                    key={event.id}
                    event={event}
                    day={day}
                    className={nameOfClass(event.details.class) ?? "Ohne Klasse"}
                    marks={marks}
                    onEdit={onEvent}
                  />
                ))}
                {todosOn(day, todos).map((todo) => (
                  <TodoButton
                    key={todo.id}
                    todo={todo}
                    className={nameOfClass(todo.details.class) ?? "Ohne Klasse"}
                    onEdit={todos.onEdit}
                  />
                ))}
              </td>
            ))}
          </tr>
          {times.map((time) => (
            <tr key={time}>
              <th scope="row">{clock(time)}</th>
              {shown.map((day) => (
                <td key={day}>
                  {on(day).lessons.filter(({ begins }) => begins === time).map((lesson) => (
                    <LessonButton
                      key={JSON.stringify(lesson.origin)}
                      lesson={lesson}
                      className={nameOfClass(lesson.class)}
                      readiness={readinessOf(known?.marks ?? [], lesson.origin)}
                      onOpen={() => show({ kind: "lesson", lesson })}
                    />
                  ))}
                </td>
              ))}
            </tr>
          ))}
        </tbody>
      </table>
      {known && !isEmpty && lessons.length === 0 && (
        <p className="hint">In dieser Woche ist kein Unterricht.</p>
      )}
      {open?.kind === "lesson" && (
        <LessonDialog
          lesson={open.lesson}
          chats={chats}
          news={all}
          onChanged={renew}
          onNotes={onNotes}
          {...ways}
          className={nameOfClass(open.lesson.class)}
          problem={problem}
          busy={busy}
          onChange={(different) => {
            const { origin } = open.lesson;
            if (origin.kind !== "weekly") return;
            void changeLessons(
              () => commands.changeLesson(origin.id, origin.day, different),
              close,
            );
          }}
          onEdit={() => {
            const { origin } = open.lesson;
            if (origin.kind === "weekly") editWeekly(origin.id);
          }}
          onAssign={onSettings}
          onClose={close}
        />
      )}
      {open?.kind === "weekly" && (
        <WeeklyForm
          details={open.details}
          classes={teaching}
          weekly={weekly}
          week={letter && { monday, letter }}
          problem={problem}
          busy={busy}
          onSave={(details, onStored) =>
            void changeLessons(() => commands.writeWeekly(open.replaces, details), onStored)}
          onDelete={open.replaces === null
            ? null
            : () => void changeLessons(() => commands.deleteWeekly(open.replaces!), close)}
          onClose={close}
        />
      )}
    </section>
  );
}

function LessonButton({ lesson, className, readiness, onOpen }: {
  lesson: Lesson;
  /** Nothing if it belongs to no class yet. */
  className: string | null;
  readiness: Readiness | null;
  onOpen: () => void;
}) {
  const { begins, ends, room, state, title, day } = lesson;
  const name = className ?? title ?? "";
  const about = [
    name,
    inFull(day),
    `${clock(begins)} bis ${clock(ends)} Uhr`,
    room,
    className === null && "noch ohne Klasse",
    STATES[state],
    inWords(readiness),
  ];
  return (
    <button
      type="button"
      className={`lesson ${state} ${className === null ? "open" : ""}`}
      aria-label={about.filter(Boolean).join(", ")}
      title={inWords(readiness) ?? undefined}
      onClick={onOpen}
    >
      <strong>
        <span>
          <ClassDot classId={lesson.class} />
          {name}
        </span>
        <ReadinessMark readiness={readiness} />
      </strong>
      <small>bis {clock(ends)}{room && `, ${room}`}</small>
      {state !== "held" && <small>{STATES[state]}</small>}
    </button>
  );
}
