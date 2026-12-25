import { ArrowLeftRight, ChevronLeft, ChevronRight, Link2, Plus } from "lucide-react";
import { useCallback, useMemo, useState } from "react";
import {
  type CalendarEvent_Serialize as CalendarEvent,
  type Class_Serialize as Class,
  commands,
  type FederalState,
  type Holiday_Serialize as Holiday,
  type Lesson_Serialize as Lesson,
  type Week_Serialize as WeekOfLessons,
  type WeeklyDetails_Serialize as WeeklyDetails,
} from "./bindings.ts";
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
import { IconButton } from "./IconButton.tsx";
import { LessonDialog } from "./LessonDialog.tsx";
import { ask, explain } from "./problems.ts";
import { useAction, useChanges, useLatest } from "./useAction.ts";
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
  { classes, state, events, free, news, hasProgram, onEvent, onEnter, onSettings }: {
    classes: Class[];
    /** Whose holidays take lessons out. */
    state: FederalState | null;
    /** All dates. */
    events: CalendarEvent[];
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
  },
) {
  const [monday, setMonday] = useState(() => mondayOf(today()));
  const [week, setWeek] = useState<{ monday: string; all: WeekOfLessons } | null>(null);
  const [listProblem, setListProblem] = useState<string | null>(null);
  const [open, setOpen] = useState<Open | null>(null);
  const action = useAction();
  const { busy, problem, setProblem } = action;

  const begin = useLatest();
  const renew = useCallback(async () => {
    const isLast = begin();
    const result = await ask(commands.readWeek(state, monday), explain);
    if (!isLast()) return;
    if ("message" in result) return setListProblem(result.message);
    setListProblem(null);
    setWeek({ monday, all: result.data });
  }, [state, monday, begin]);
  // Another class can have another name, and one that is gone has no lessons any more.
  const all = useMemo(() => ({ news, classes }), [news, classes]);
  const change = useChanges(action, renew, all);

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
  const isBusy = (day: string) => on(day).events.length + on(day).lessons.length > 0;
  const shown = days.slice(0, isBusy(days[6]) ? 7 : isBusy(days[5]) ? 6 : 5);
  const times = [...new Set(lessons.map(({ begins }) => begins))].sort();
  const nameOfClass = (id: number | null) => classes.find((one) => one.id === id)?.name ?? null;

  const enterLesson = () =>
    show({
      kind: "weekly",
      replaces: null,
      details: {
        class: classes.length === 1 ? classes[0].id : null,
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
  return (
    <section aria-labelledby="week" className="week">
      <div className="month-head">
        <h2 id="week" aria-live="polite">
          {nameOfWeek(monday)}
          <small>KW {numberOfWeek(monday)}{letter && `, Woche ${letter.toUpperCase()}`}</small>
        </h2>
        <IconButton
          icon={ChevronLeft}
          name="Woche davor"
          onClick={() => setMonday(plusDays(monday, -7))}
        />
        <IconButton
          icon={ChevronRight}
          name="Woche danach"
          onClick={() => setMonday(plusDays(monday, 7))}
        />
        <button type="button" onClick={() => setMonday(mondayOf(now))}>Heute</button>
        {letter && (
          <button
            type="button"
            title="Gilt ab dieser Woche. Die Wochen davor bleiben, wie sie waren."
            disabled={busy}
            onClick={() => change(() => commands.setWeekLetter(monday, letter === "a" ? "b" : "a"))}
          >
            <ArrowLeftRight />In Woche {letter === "a" ? "B" : "A"} ändern
          </button>
        )}
        <button type="button" onClick={enterLesson} disabled={classes.length === 0}>
          <Plus />Neue Stunde
        </button>
        <button
          type="button"
          className="primary"
          onClick={() => onEnter(isOn(now, { first: monday, last: days[6] }) ? now : monday)}
        >
          <Plus />Neuer Termin
        </button>
      </div>
      {message && <p role="alert">{message}</p>}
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
            <button type="button" onClick={enterLesson} disabled={classes.length === 0}>
              <Plus />Selbst eintragen
            </button>
          </div>
          {classes.length === 0 && <p>Zum Eintragen brauchst du zuerst eine Klasse.</p>}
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
                    onEdit={onEvent}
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
          className={nameOfClass(open.lesson.class)}
          problem={problem}
          busy={busy}
          onChange={(different) => {
            const { origin } = open.lesson;
            if (origin.kind !== "weekly") return;
            void change(() => commands.changeLesson(origin.id, origin.day, different), close);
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
          classes={classes}
          weekly={weekly}
          week={letter && { monday, letter }}
          problem={problem}
          busy={busy}
          onSave={(details, onStored) =>
            void change(() => commands.writeWeekly(open.replaces, details), onStored)}
          onDelete={open.replaces === null
            ? null
            : () => void change(() => commands.deleteWeekly(open.replaces!), close)}
          onClose={close}
        />
      )}
    </section>
  );
}

function LessonButton({ lesson, className, onOpen }: {
  lesson: Lesson;
  /** Nothing if it belongs to no class yet. */
  className: string | null;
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
  ];
  return (
    <button
      type="button"
      className={`lesson ${state} ${className === null ? "open" : ""}`}
      aria-label={about.filter(Boolean).join(", ")}
      onClick={onOpen}
    >
      <strong>{name}</strong>
      <small>bis {clock(ends)}{room && `, ${room}`}</small>
      {state !== "held" && <small>{STATES[state]}</small>}
    </button>
  );
}
