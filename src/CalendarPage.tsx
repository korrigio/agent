import {
  CalendarDays,
  CalendarOff,
  ChevronLeft,
  ChevronRight,
  GraduationCap,
  type LucideIcon,
  Plus,
} from "lucide-react";
import { useCallback, useMemo, useState } from "react";
import {
  type CalendarEvent_Serialize as CalendarEvent,
  type ChatEntry_Serialize as ChatEntry,
  type Class_Serialize as Class,
  commands,
  type EventDetails_Serialize as EventDetails,
  type EventKind,
  type Holiday_Serialize as Holiday,
  type Overview_Serialize as Overview,
} from "./bindings.ts";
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
import { EventButton } from "./EventButton.tsx";
import { EventForm } from "./EventForm.tsx";
import { Holidays, type HolidaysProps, nameOfHoliday } from "./Holidays.tsx";
import { IconButton } from "./IconButton.tsx";
import { ask, explain } from "./problems.ts";
import { isUndecided, TimetableFailed } from "./Timetable.tsx";
import { useAction, useChanges, useLatest } from "./useAction.ts";
import type { Timetable } from "./useTimetable.ts";
import { Week } from "./Week.tsx";

/** So many of the next dates stand beside the month. */
const NEXT = 10;

const ICONS: Record<EventKind, LucideIcon> = {
  exam: GraduationCap,
  other: CalendarDays,
  noLessons: CalendarOff,
};

/** What the form is about: a date that is there, or a new one. */
type Draft = { replaces: number | null; details: EventDetails };

/** How much of the calendar is shown. */
export type Span = "month" | "week";
const SPANS: Record<Span, string> = { month: "Monat", week: "Woche" };

/** A month with all dates and holidays, and the dates that come next, or a week with the lessons too. */
export function CalendarPage({ classes, chats, holidays, timetable, span, onSpan, onSettings }: {
  classes: Class[];
  /** A new list can mean that the agent has entered something. */
  chats: ChatEntry[] | null;
  holidays: HolidaysProps;
  timetable: Timetable;
  span: Span;
  onSpan: (span: Span) => void;
  /** Goes to the calendar in the settings. */
  onSettings: () => void;
}) {
  const [overview, setOverview] = useState<Overview | null>(null);
  /** Why the dates may be out of date. */
  const [listProblem, setListProblem] = useState<string | null>(null);
  const [month, setMonth] = useState(() => monthOf(today()));
  const [draft, setDraft] = useState<Draft | null>(null);
  const action = useAction();
  const { busy, problem, setProblem } = action;

  const { state, loading } = holidays;
  const { renewed } = loading;
  const begin = useLatest();
  const renew = useCallback(async () => {
    const isLast = begin();
    const result = await ask(commands.readCalendar(state), explain);
    if (!isLast()) return;
    if ("message" in result) return setListProblem(result.message);
    setListProblem(null);
    setOverview(result.data);
  }, [state, begin]);
  const news = useMemo(() => ({ chats, renewed }), [chats, renewed]);
  const events = overview?.events ?? [];
  /** The dates without lessons as a text, which stays the same as long as nothing about them has changed. */
  const noLessons = JSON.stringify(events.filter(({ details }) => details.kind === "noLessons"));
  /** Holidays and dates without lessons take lessons out, so they are news for them too. */
  const newsForWeek = useMemo(
    () => ({ renewed, timetable: timetable.renewed, noLessons }),
    [renewed, timetable.renewed, noLessons],
  );
  const change = useChanges(action, renew, news);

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
        Der Agent kennt die Ferien und die Termine und Stunden der Klasse, zu der ein Chat gehört,
        und was du nach den Stunden schreibst. Mit deinen Nachrichten geht das an OpenAI oder
        Google. Sagst du ihm im Chat einen Termin, trägt er ihn hier ein.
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
        {(Object.keys(SPANS) as Span[]).map((one) => (
          <button
            type="button"
            key={one}
            aria-pressed={one === span}
            onClick={() => onSpan(one)}
          >
            {SPANS[one]}
          </button>
        ))}
      </div>
      {span === "week" && (
        <Week
          classes={classes}
          state={state}
          events={events}
          free={known?.days ?? []}
          news={newsForWeek}
          hasProgram={timetable.source !== null}
          onEvent={edit}
          onEnter={enter}
          onSettings={onSettings}
        />
      )}
      <div className="month-and-next" hidden={span === "week"}>
        <section aria-labelledby="month">
          <div className="month-head">
            <h2 id="month" aria-live="polite">{nameOfMonth(month)}</h2>
            <IconButton
              icon={ChevronLeft}
              name="Monat davor"
              onClick={() => setMonth(plusMonths(month, -1))}
            />
            <IconButton
              icon={ChevronRight}
              name="Monat danach"
              onClick={() => setMonth(plusMonths(month, 1))}
            />
            <button type="button" onClick={() => setMonth(monthOf(now))}>Heute</button>
            <button type="button" className="primary" onClick={() => enter(now)}>
              <Plus />Neuer Termin
            </button>
          </div>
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
                      nameOfClass={nameOfClass}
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
                      <small>{nameOfClass(of)}</small>
                    </span>
                  </button>
                </li>
              );
            })}
          </ul>
        </section>
      </div>
      {hasState && choice}
      {draft && (
        <EventForm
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
function Day({ day, isMonday, isOutside, isToday, free, events, nameOfClass, onEnter, onEdit }: {
  day: string;
  isMonday: boolean;
  /** It belongs to the month before or after. */
  isOutside: boolean;
  isToday: boolean;
  /** The holidays on this day. */
  free: Holiday[];
  events: CalendarEvent[];
  nameOfClass: (id: number | null) => string;
  onEnter: (day: string) => void;
  onEdit: (event: CalendarEvent) => void;
}) {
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
          onEdit={onEdit}
        />
      ))}
    </td>
  );
}
