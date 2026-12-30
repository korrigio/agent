import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { useState } from "react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import type {
  CalendarEvent_Serialize as CalendarEvent,
  CalendarSpan,
  Class_Serialize as Class,
  EntryKind_Serialize as EntryKind,
  GoesTo,
  Holiday_Serialize as Holiday,
  Lesson_Serialize as Lesson,
  MarkedWeek_Serialize as Week,
  Problem,
  TimetableProblem,
  TimetableSource_Serialize as TimetableSource,
  WeeklyLesson_Serialize as WeeklyLesson,
} from "./bindings.ts";
import { CalendarPage } from "./CalendarPage.tsx";
import { TimetablePoint } from "./Timetable.tsx";
import { useTimetable } from "./useTimetable.ts";

const classes = [
  { id: 7, name: "8b Geografie", kind: "class" as const, colour: "blue" as const, folders: [] },
  { id: 2, name: "10c Mathe", kind: "class" as const, colour: "orange" as const, folders: [] },
];
const READ = Date.UTC(2027, 0, 13, 7, 12) / 1000;

const lesson = (day: string, begins: string, rest: Partial<Lesson> = {}): Lesson => ({
  origin: { kind: "weekly", id: 1, day },
  class: 7,
  title: null,
  number: null,
  day,
  begins,
  ends: `${begins.slice(0, 2)}:45`,
  room: "",
  state: "held",
  ...rest,
});
const weekly = (id: number, rest: Partial<WeeklyLesson["details"]> = {}): WeeklyLesson => ({
  id,
  details: {
    class: 7,
    weekday: 1,
    number: null,
    begins: "08:00",
    ends: "08:45",
    room: "",
    weeks: "every",
    ...rest,
  },
});
const kind = (name: string, goesTo: GoesTo, suggested: number | null = null): EntryKind => ({
  name,
  goesTo,
  suggested,
  coming: 2,
  next: { day: "2027-01-18", begins: "08:00", ends: "08:45", room: "R 203" },
});
const OPEN: GoesTo = { kind: "open" };

let calls: [string, unknown][];
let week: Week;
let source: TimetableSource | null;
let events: CalendarEvent[];
let holidays: Holiday[];
/** What a command is refused with. */
let refusals: Record<string, Problem | TimetableProblem>;
let answers: Record<string, unknown>;
/** Commands of which the answers wait until the test lets them go. */
let waiting: Record<string, ((value: unknown) => void)[]>;

beforeEach(() => {
  vi.useFakeTimers({
    toFake: ["Date", "setInterval", "clearInterval"],
    now: new Date(2027, 0, 13, 12),
    // `waitFor` looks again with `setInterval`. In a clock that stands still it would only see changes of the page.
    shouldAdvanceTime: true,
  });
  calls = [];
  refusals = {};
  answers = {};
  waiting = {};
  source = null;
  events = [];
  holidays = [];
  week = { lessons: [], letter: null, weekly: [], marks: [] };
  mockIPC((command, input) => {
    calls.push([command, input]);
    if (command in waiting) return new Promise((go) => waiting[command].push(go));
    if (command in refusals) return Promise.reject(refusals[command]);
    switch (command) {
      case "read_calendar":
        return {
          events,
          marks: [],
          hasTimetable: false,
          holidays: {
            loaded: "2027-01-02",
            first: "2025-08-01",
            last: "2028-07-31",
            days: holidays,
          },
        };
      case "read_week":
        return structuredClone(week);
      case "timetable_source":
        return structuredClone(source);
      default:
        return answers[command] ?? null;
    }
  });
  vi.spyOn(console, "error").mockImplementation(() => {});
  // jsdom cannot scroll.
  Element.prototype.scrollIntoView = () => Promise.resolve();
});
afterEach(() => {
  cleanup();
  clearMocks();
  vi.useRealTimers();
  vi.restoreAllMocks();
});

const called = (command: string) =>
  calls.filter(([name]) => name === command).map(([, input]) => input);
const button = (name: string | RegExp) => screen.getByRole<HTMLButtonElement>("button", { name });
const click = (name: string | RegExp) => fireEvent.click(button(name));
const type = (label: string, value: string) =>
  fireEvent.change(screen.getByLabelText(label), { target: { value } });
const choose = (menu: RegExp, option: string) => {
  fireEvent.click(screen.getByRole("combobox", { name: menu }));
  fireEvent.click(screen.getByRole("option", { name: option }));
};

/** As long as the app reads a timetable, its buttons do nothing. */
const free = (name: string) => waitFor(() => expect(button(name).disabled).toBe(false));

const onSettings = vi.fn();

/** The calendar as the app shows it. */
function Page({ only = classes }: { only?: Class[] }) {
  const [span, setSpan] = useState<CalendarSpan | null>("month");
  const timetable = useTimetable();
  return (
    <CalendarPage
      classes={only}
      chats={null}
      holidays={{
        state: "BY",
        isUnreadable: false,
        onChoose: () => Promise.resolve(null),
        loading: { isLoading: false, problem: null, renewed: 0, onRetry: () => {} },
      }}
      timetable={timetable}
      span={span}
      onSpan={setSpan}
      onSettings={onSettings}
      hidden={[]}
      onHide={() => {}}
      onYear={() => {}}
      onNotes={() => {}}
      onAboutTodo={() => {}}
      onPrepare={() => {}}
      onSubstitute={() => {}}
      onOpenChat={() => {}}
      onOpenFile={() => {}}
    />
  );
}

async function showWeek(only: Class[] = classes) {
  render(<Page only={only} />);
  click("Woche");
  await waitFor(() => expect(called("read_week").length).toBeGreaterThan(0));
  await screen.findByRole("heading", { name: /11\. bis 17\. Januar 2027/ });
  await waitFor(() => expect(screen.queryByText(/noch nichts/)).toBeNull());
}
const rows = () =>
  screen.getAllByRole("row").slice(1).map((row) => [
    row.querySelector("th")!.textContent,
    ...[...row.querySelectorAll("td")].map((cell) => cell.textContent),
  ]);

test("shows the lessons of a week like a timetable", async () => {
  week.lessons = [
    lesson("2027-01-11", "08:00", { room: "R 203" }),
    lesson("2027-01-13", "10:00", { state: "cancelled", class: 2 }),
    lesson("2027-01-14", "08:00", { state: "moved" }),
    lesson("2027-01-15", "08:00", {
      origin: { kind: "program", id: 4 },
      class: null,
      title: "Chor",
    }),
  ];
  events = [{
    id: 9,
    details: {
      class: 7,
      kind: "exam",
      title: "Globus",
      first: "2027-01-12",
      last: "2027-01-12",
      begins: "09:50",
      ends: null,
      note: "",
    },
  }];
  holidays = [{
    name: "Frei",
    only: null,
    first: "2027-01-15",
    last: "2027-01-15",
    isSchool: true,
  }];
  await showWeek();
  await waitFor(() =>
    expect(rows()).toEqual([
      ["Termine", "", "9:50Globus", "", "", ""],
      [
        "8:00",
        "8b Geografiebis 8:45, R 203",
        "",
        "",
        "8b Geografiebis 8:45verlegt",
        "Chorbis 8:45",
      ],
      ["10:00", "", "", "10c Mathebis 10:45fällt aus", "", ""],
    ])
  );
  expect(called("read_week")[0]).toEqual({ state: "BY", day: "2027-01-11" });
  expect(screen.getByRole("heading", { level: 2, name: /Januar 2027/ }).textContent)
    .toBe("11. bis 17. Januar 2027KW 2");
  const days = screen.getAllByRole("columnheader").map((one) => one.textContent);
  expect(days).toEqual([
    "Mo 11. Jan.",
    "Di 12. Jan.",
    "Mi 13. Jan.",
    "Do 14. Jan.",
    "Fr 15. Jan.Frei",
  ]);
  expect(document.querySelector("[aria-current=date]")?.textContent).toBe("Mi 13. Jan.");
  click("Ändern: Globus, 8b Geografie, Di., 12. Jan. 2027, 9:50 Uhr");
  expect(screen.getByRole("dialog", { name: "Termin ändern" })).toBeTruthy();
});

test("shows the weekend only when something is there, and goes to other weeks", async () => {
  week.lessons = [lesson("2027-01-16", "08:00")];
  await showWeek();
  const days = () => screen.getAllByRole("columnheader").length;
  await waitFor(() => expect(days()).toBe(6));
  week.lessons = [lesson("2027-01-24", "08:00")];
  click("Woche danach");
  expect(screen.queryByText("8b Geografie")).toBeNull();
  await waitFor(() => expect(days()).toBe(7));
  expect(screen.getByRole("heading", { name: /18\. bis 24\. Januar 2027/ })).toBeTruthy();
  week.lessons = [];
  click("Heute");
  await waitFor(() => expect(days()).toBe(5));
  click("Woche davor");
  await waitFor(() =>
    expect(called("read_week").at(-1)).toEqual({ state: "BY", day: "2027-01-04" })
  );
  // The month is still there.
  click("Monat");
  expect(screen.getByRole("heading", { level: 2, name: "Januar 2027" })).toBeTruthy();
});

test("cancels, moves and takes back a single lesson", async () => {
  week.lessons = [lesson("2027-01-11", "08:00", { number: 1, room: "R 203" })];
  week.weekly = [weekly(1)];
  await showWeek();
  const open = async (name: RegExp) => fireEvent.click(await screen.findByRole("button", { name }));
  await open(/^8b Geografie, Montag/);
  expect(screen.getByRole("dialog", { name: "8b Geografie" }).textContent)
    .toContain("Montag, 11. Januar 20278:00 bis 8:45 Uhr, 1. Stunde, R 203");
  week.lessons = [lesson("2027-01-11", "08:00", { state: "cancelled" })];
  click("Fällt aus");
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  const about = { lesson: 1, day: "2027-01-11" };
  expect(called("change_lesson")).toEqual([{ ...about, change: { kind: "cancelled" } }]);

  await open(/fällt aus$/);
  expect(screen.queryByRole("button", { name: "Fällt aus" })).toBeNull();
  click("Doch wie immer");
  await waitFor(() => expect(called("change_lesson")[1]).toEqual({ ...about, change: null }));
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());

  // It stands on another day now, but it is still the lesson of Monday.
  week.lessons = [
    lesson("2027-01-14", "09:00", {
      origin: { kind: "weekly", id: 1, day: "2027-01-11" },
      state: "moved",
    }),
  ];
  click("Heute");
  await act(() => Promise.resolve(void globalThis.dispatchEvent(new Event("focus"))));
  await open(/verlegt$/);
  expect(screen.getByText(/Sonst wäre sie am Montag, 11\. Januar 2027/)).toBeTruthy();
  click("Verlegen …");
  type("Neuer Tag", "");
  click("Verlegen");
  expect(screen.getByRole("alert").textContent).toBe("Wähle den neuen Tag.");
  type("Neuer Tag", "2027-01-15");
  type("Ende", "08:00");
  click("Verlegen");
  expect(screen.getByRole("alert").textContent).toMatch(/nach dem Beginn/);
  type("Ende", "09:45");
  refusals.change_lesson = { kind: "lessonGone" };
  click("Verlegen");
  await screen.findByText(/gibt es im Stundenplan nicht mehr/);
  expect(called("change_lesson").at(-1)).toEqual({
    ...about,
    change: { kind: "moved", day: "2027-01-15", begins: "09:00", ends: "09:45", room: "" },
  });
  expect(screen.getByLabelText<HTMLInputElement>("Neuer Tag").value).toBe("2027-01-15");
});

test("what belongs to a lesson is read again when the lesson changes", async () => {
  answers.read_todos = {
    today: "2027-01-13",
    all: [{
      id: 1,
      place: 1,
      details: {
        class: 7,
        text: "Kopieren",
        due: { day: "2027-01-16", lesson: { kind: "program", id: 1 } },
        done: null,
      },
      lesson: "cancelled",
    }],
  };
  week.lessons = [lesson("2027-01-11", "08:00")];
  await showWeek();
  // It alone makes the Saturday a day of the week.
  await screen.findByRole("columnheader", { name: /^Sa/ });
  button("Ändern: Kopieren, 8b Geografie, zu erledigen, Stunde fällt aus");
  const before = called("read_todos").length;
  click(/^8b Geografie, Montag/);
  click("Fällt aus");
  await waitFor(() => expect(called("change_lesson").length).toBe(1));
  await waitFor(() => expect(called("read_todos").length).toBeGreaterThan(before));
});

test("a moved lesson comes to its new day and goes back", async () => {
  week.lessons = [lesson("2027-01-11", "08:00")];
  await showWeek();
  const open = async (name: RegExp) => fireEvent.click(await screen.findByRole("button", { name }));
  await open(/^8b Geografie, Montag/);
  click("Verlegen …");
  type("Ende", "07:00");
  click("Verlegen");
  expect(screen.getByRole("alert").textContent).toMatch(/nach dem Beginn/);
  // Whoever begins anew does not see the mistake from before.
  click("Zurück");
  click("Verlegen …");
  expect(screen.queryByRole("alert")).toBeNull();
  type("Neuer Tag", "2027-01-14");
  const origin = { kind: "weekly" as const, id: 1, day: "2027-01-11" };
  week.lessons = [lesson("2027-01-14", "08:00", { origin, state: "moved" })];
  click("Verlegen");
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  await open(/^8b Geografie, Donnerstag.*verlegt$/);
  expect(screen.queryByRole("button", { name: "Fällt aus" })).toBeNull();
  week.lessons = [lesson("2027-01-11", "08:00")];
  click("Doch wie immer");
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  expect(called("change_lesson").at(-1)).toEqual({ lesson: 1, day: "2027-01-11", change: null });
});

test("two days of the same lesson can stand in one field", async () => {
  // One of them was moved there from another week.
  week.lessons = ["2027-01-11", "2027-01-18"].map((day) =>
    lesson("2027-01-11", "08:00", { origin: { kind: "weekly", id: 1, day } })
  );
  await showWeek();
  expect((await screen.findAllByRole("button", { name: /^8b Geografie, Montag/ })).length).toBe(2);
  expect(console.error).not.toHaveBeenCalled();
});

test("a late answer about another week shows nothing", async () => {
  await showWeek();
  waiting.read_week = [];
  click("Woche danach");
  click("Woche danach");
  await waitFor(() => expect(waiting.read_week.length).toBe(2));
  const [first, second] = waiting.read_week;
  await act(() => Promise.resolve(second({ ...week, lessons: [lesson("2027-01-25", "08:00")] })));
  await screen.findByRole("button", { name: /^8b Geografie, Montag/ });
  await act(() => Promise.resolve(first({ ...week, lessons: [lesson("2027-01-18", "08:00")] })));
  expect(screen.getByRole("button", { name: /^8b Geografie, Montag, 25\. Januar/ })).toBeTruthy();
});

test("shows the week to which the teacher went on during a change", async () => {
  week.weekly = [weekly(1, { weeks: "a" }), weekly(2, { weeks: "b" })];
  week.letter = "a";
  await showWeek();
  waiting.set_week_letter = [];
  waiting.read_week = [];
  click(/In Woche B ändern/);
  await waitFor(() => expect(waiting.set_week_letter.length).toBe(1));
  click("Woche danach");
  await act(() => Promise.resolve(waiting.set_week_letter[0](null)));
  await waitFor(() => expect(waiting.read_week.length).toBe(1));
  // And once more while the lessons are read after the change.
  click("Woche danach");
  delete waiting.set_week_letter;
  const [first] = waiting.read_week;
  delete waiting.read_week;
  week.lessons = [lesson("2027-01-25", "08:00")];
  await act(() => Promise.resolve(first({ ...week, lessons: [] })));
  await screen.findByRole("button", { name: /^8b Geografie, Montag, 25\. Januar/ });
});

test("says when the lessons cannot be read", async () => {
  refusals.read_week = { kind: "calendarUnavailable" };
  render(<Page />);
  click("Woche");
  await screen.findByText(/Der Kalender lässt sich gerade nicht öffnen/);
  expect(screen.queryByText(/Hier steht dein Stundenplan/)).toBeNull();
});

test("enters lessons one after the other and remembers when each number is", async () => {
  week.weekly = [weekly(1, { number: 3, begins: "09:50", ends: "10:35" })];
  await showWeek();
  click("Neue Stunde");
  click("Speichern");
  expect(screen.getByRole("alert").textContent).toBe("Wähle die Klasse.");
  choose(/^Klasse:/, "10c Mathe");
  choose(/^Wochentag:/, "Dienstag");
  click("Speichern");
  expect(screen.getByRole("alert").textContent).toMatch(/wann die Stunde beginnt/);
  const value = (label: string) => screen.getByLabelText<HTMLInputElement>(label).value;
  const number = "Welche Stunde, wenn du magst";
  type(number, "2");
  type("Beginn", "08:50");
  type("Ende", "09:35");
  type("Raum, wenn du magst", "R 7");
  click("Speichern und weitere");
  const details = {
    class: 2,
    weekday: 2,
    number: 2,
    begins: "08:50",
    ends: "09:35",
    room: "R 7",
    weeks: "every",
  };
  await screen.findByText(/Eingetragen/);
  expect(called("write_weekly")).toEqual([{ replaces: null, details }]);
  expect([value(number), value("Beginn"), value("Ende")]).toEqual(["3", "09:50", "10:35"]);
  type(number, "4");
  type("Beginn", "");
  click("Speichern und weitere");
  expect(called("write_weekly").length).toBe(1);

  type("Beginn", "10:40");
  type("Ende", "11:25");
  for (const wrong of ["-1", "1.5", "16"]) {
    type(number, wrong);
    click("Speichern und weitere");
    expect(screen.getByRole("alert").textContent).toMatch(/zwischen 1 und 15/);
  }
  expect(called("write_weekly").length).toBe(1);
  type(number, "4");
  fireEvent.click(screen.getByLabelText("Nur in Woche B"));
  expect(screen.getByText(/Die Woche von heute wird dann Woche A/)).toBeTruthy();
  refusals.write_weekly = { kind: "lessonInvalid" };
  click("Speichern");
  await screen.findByText(/So geht die Stunde nicht/);
  expect(value("Beginn")).toBe("10:40");
  delete refusals.write_weekly;
  click("Speichern");
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  expect(called("write_weekly").at(-1)).toMatchObject({ details: { number: 4, weeks: "b" } });
});

test("changes and deletes a lesson of the normal week", async () => {
  week.lessons = [lesson("2027-01-11", "08:00")];
  week.weekly = [weekly(1, { room: "R 203" })];
  await showWeek();
  fireEvent.click(await screen.findByRole("button", { name: /^8b Geografie, Montag/ }));
  click("In jeder Woche ändern …");
  expect(screen.getByRole("dialog", { name: "Stunde im Stundenplan ändern" })).toBeTruthy();
  expect(screen.queryByRole("button", { name: "Speichern und weitere" })).toBeNull();
  type("Raum, wenn du magst", "Aula");
  click("Speichern");
  await waitFor(() => expect(called("write_weekly").length).toBe(1));
  expect(called("write_weekly")[0]).toMatchObject({ replaces: 1, details: { room: "Aula" } });
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  fireEvent.click(await screen.findByRole("button", { name: /^8b Geografie, Montag/ }));
  click("In jeder Woche ändern …");
  click("Löschen …");
  expect(called("delete_weekly")).toEqual([]);
  click("Stunde löschen");
  await waitFor(() => expect(called("delete_weekly")).toEqual([{ lesson: 1 }]));
});

test("says which week it is and swaps it from the shown one on", async () => {
  week.letter = "a";
  week.weekly = [weekly(1, { weeks: "a" })];
  await showWeek();
  await screen.findByText("KW 2, Woche A");
  week.letter = "b";
  click("In Woche B ändern");
  await screen.findByText("KW 2, Woche B");
  expect(called("set_week_letter")).toEqual([{ day: "2027-01-11", letter: "b" }]);
  click("Neue Stunde");
  fireEvent.click(screen.getByLabelText("Nur in Woche A"));
  expect(screen.getByText("Die Woche ab dem 11. Januar 2027 ist Woche B.")).toBeTruthy();
});

test("without a timetable it says how to get one", async () => {
  await showWeek([]);
  await screen.findByText(/Hier steht dein Stundenplan/);
  expect(button("Selbst eintragen").disabled).toBe(true);
  onSettings.mockClear();
  click("Aus WebUntis oder einem anderen Programm");
  expect(onSettings).toHaveBeenCalledOnce();
});

const LINK: TimetableSource = {
  kind: "link",
  name: "untis.test",
  read: READ,
  others: 3,
  kinds: [
    kind("Geo · 8b", OPEN, 7),
    kind("Konferenz", OPEN),
    kind("M 10c", { kind: "class", class: 2 }),
  ],
};

test("the calendar asks for the classes and says why the link could not be read", async () => {
  source = LINK;
  refusals.renew_timetable = "refused";
  week.lessons = [
    lesson("2027-01-11", "08:00", {
      origin: { kind: "program", id: 4 },
      class: null,
      title: "Geo · 8b",
    }),
  ];
  await showWeek();
  await screen.findByText(/^2 Arten von Stunden/);
  const alert = await screen.findByText(/nimmt den Link nicht an/);
  expect(alert.textContent).toContain("Du siehst den Stundenplan vom 13.01.2027");
  onSettings.mockClear();
  click("Klassen zuordnen");
  click("Link ersetzen");
  expect(onSettings).toHaveBeenCalledTimes(2);
  fireEvent.click(await screen.findByRole("button", { name: /^Geo · 8b, Montag.*ohne Klasse$/ }));
  const dialog = within(screen.getByRole("dialog", { name: "Geo · 8b" }));
  expect(dialog.getByText(/heißt dort „Geo · 8b“/)).toBeTruthy();
  expect(dialog.queryByRole("button", { name: "Fällt aus" })).toBeNull();
  fireEvent.click(dialog.getByRole("button", { name: "Klasse zuordnen" }));
  expect(onSettings).toHaveBeenCalledTimes(3);
  fireEvent.click(dialog.getByRole("button", { name: "Schließen" }));

  delete refusals.renew_timetable;
  click("Noch einmal versuchen");
  await waitFor(() => expect(screen.queryByRole("alert")).toBeNull());
  expect(called("renew_timetable").at(-1)).toEqual({ isWanted: true });
  const wanted = calls.findLastIndex(([name]) => name === "renew_timetable");
  await waitFor(() => expect(calls.slice(wanted).map(([name]) => name)).toContain("read_week"));
});

test("a lesson of the program with its class needs nothing more", async () => {
  source = LINK;
  week.lessons = [
    lesson("2027-01-11", "08:00", { origin: { kind: "program", id: 4 }, title: "Geo · 8b" }),
  ];
  await showWeek();
  fireEvent.click(await screen.findByRole("button", { name: /^8b Geografie, Montag.*8:45 Uhr$/ }));
  const dialog = within(screen.getByRole("dialog", { name: "8b Geografie" }));
  expect(dialog.queryByText(/noch keine Klasse/)).toBeNull();
  expect(dialog.queryByRole("button", { name: "Klasse zuordnen" })).toBeNull();
});

/** What the teacher reads, and whether only another link helps. */
const PROBLEMS: Record<TimetableProblem, [RegExp, boolean]> = {
  notALink: [/kein Kalender-Link/, false],
  tooLong: [/zu lang/, false],
  offline: [/braucht die App das Internet/, false],
  refused: [/nimmt den Link nicht an/, true],
  unusable: [/gerade ein Problem/, false],
  notACalendar: [/steht kein Kalender/, true],
  tooLarge: [/zu groß/, false],
  noLink: [/fehlt der Link/, true],
  keyStore: [/Schlüsselbund.*nicht öffnen/, false],
  file: [/Diese Datei lässt sich nicht öffnen/, false],
  calendar: [/Der Kalender lässt sich gerade nicht öffnen/, false],
};

test("the calendar says every problem of the link, and where another link helps", async () => {
  source = LINK;
  for (const [problem, [text, needsLink]] of Object.entries(PROBLEMS)) {
    refusals.renew_timetable = problem as TimetableProblem;
    render(<Page />);
    expect((await screen.findByText(text)).textContent).toContain("Stundenplan vom 13.01.2027");
    const link = screen.queryByRole("button", { name: /^Link (ersetzen|einfügen)$/ });
    expect(link !== null, problem).toBe(needsLink);
    cleanup();
  }
});

const onNewClass = vi.fn(
  (): Promise<{ data: number | null } | { message: string }> => Promise.resolve({ data: null }),
);

/** The part of the settings. */
function Point({ only = classes }: { only?: typeof classes }) {
  return <TimetablePoint timetable={useTimetable()} classes={only} onNewClass={onNewClass} />;
}

test("connects a link, which does not stay in the window", async () => {
  render(<Point />);
  await screen.findByLabelText("Kalender-Link");
  expect(button("Verbinden").disabled).toBe(true);
  type("Kalender-Link", "http://untis.test/geheim");
  refusals.connect_timetable = "notALink";
  click("Verbinden");
  await screen.findByText(/kein Kalender-Link/);
  type("Kalender-Link", "webcal://untis.test/geheim");
  expect(screen.queryByText(/kein Kalender-Link/)).toBeNull();
  delete refusals.connect_timetable;
  source = LINK;
  click("Verbinden");
  await screen.findByText("Verbunden mit untis.test");
  expect(called("connect_timetable").at(-1)).toEqual({ link: "webcal://untis.test/geheim" });
  expect(document.body.innerHTML).not.toContain("geheim");
  expect(screen.queryByLabelText("Kalender-Link")).toBeNull();
  expect(screen.getByText(/3 Einträge gehen über ganze Tage/)).toBeTruthy();
  click("Link ersetzen …");
  expect(screen.getByLabelText<HTMLInputElement>("Kalender-Link").value).toBe("");
  type("Kalender-Link", "falsch");
  refusals.connect_timetable = "notALink";
  await free("Verbinden");
  click("Verbinden");
  await screen.findByText(/kein Kalender-Link/);
  click("Abbrechen");
  expect(screen.queryByRole("alert")).toBeNull();
});

test("every problem of a new link has its own words", async () => {
  render(<Point />);
  for (const [problem, [text]] of Object.entries(PROBLEMS)) {
    await screen.findByLabelText("Kalender-Link");
    refusals.connect_timetable = problem as TimetableProblem;
    type("Kalender-Link", problem);
    click("Verbinden");
    expect((await screen.findByRole("alert")).textContent).toMatch(text);
    await waitFor(() => expect(button("Verbinden").disabled).toBe(false));
  }
});

test("a calendar that cannot be opened does not look like no timetable", async () => {
  refusals.timetable_source = { kind: "calendarUnavailable" };
  refusals.renew_timetable = "calendar";
  render(<Point />);
  await screen.findByText(/Der Kalender lässt sich gerade nicht öffnen/);
  expect(screen.queryByLabelText("Kalender-Link")).toBeNull();
  cleanup();
  vi.mocked(console.error).mockClear();
  render(<Page />);
  await screen.findByText(/Der Kalender lässt sich gerade nicht öffnen/);
  // What stays wrong is only logged once. The app asks before and after it reads the link.
  const unavailable = () =>
    vi.mocked(console.error).mock.calls.filter(([error]) => error?.kind === "calendarUnavailable");
  expect(unavailable().length).toBe(1);
  const asked = called("timetable_source").length;
  await act(() => Promise.resolve(void globalThis.dispatchEvent(new Event("focus"))));
  await waitFor(() => expect(called("timetable_source").length).toBe(asked + 2));
  expect(unavailable().length).toBe(1);
  // When it works again, it says so by itself.
  delete refusals.timetable_source;
  delete refusals.renew_timetable;
  await act(() => Promise.resolve(void globalThis.dispatchEvent(new Event("focus"))));
  await waitFor(() => expect(screen.queryByRole("alert")).toBeNull());
  // The next time is news again.
  refusals.timetable_source = { kind: "calendarUnavailable" };
  await act(() => Promise.resolve(void globalThis.dispatchEvent(new Event("focus"))));
  await screen.findByRole("alert");
  expect(unavailable().length).toBe(2);
});

test("something unexpected is not blamed on the calendar", async () => {
  source = LINK;
  waiting.renew_timetable = [];
  render(<Point />);
  // What is stored is there before the link was read.
  await screen.findByText("Verbunden mit untis.test");
  await waitFor(() => expect(waiting.renew_timetable.length).toBe(1));
  click("Jetzt aktualisieren");
  await screen.findByText("Wird gelesen …");
  await waitFor(() => expect(waiting.renew_timetable.length).toBe(2));
  const [first, second] = waiting.renew_timetable;
  await act(() => Promise.resolve(second(Promise.reject(new Error("IPC")))));
  await screen.findByText(/Das hat nicht geklappt/);
  await waitFor(() => expect(button("Jetzt aktualisieren").disabled).toBe(false));
  // The answer to the question before comes too late.
  await act(() => Promise.resolve(first(null)));
  expect(screen.getByText(/Das hat nicht geklappt/)).toBeTruthy();
});

test("a late answer about the timetable does not bring back the one from before", async () => {
  source = LINK;
  waiting.timetable_source = [];
  render(<Point />);
  await waitFor(() => expect(waiting.timetable_source.length).toBe(1));
  await act(() => Promise.resolve(void globalThis.dispatchEvent(new Event("focus"))));
  await waitFor(() => expect(waiting.timetable_source.length).toBe(2));
  const [first, second] = waiting.timetable_source;
  delete waiting.timetable_source;
  await act(() => Promise.resolve(second(LINK)));
  await screen.findByText("Verbunden mit untis.test");
  // Otherwise the question that would follow brings the right answer again.
  waiting.timetable_source = [];
  await act(() => Promise.resolve(first(null)));
  expect(screen.getByText("Verbunden mit untis.test")).toBeTruthy();
});

test("on another computer the link is asked for once more", async () => {
  source = LINK;
  refusals.renew_timetable = "noLink";
  render(<Point />);
  await screen.findByText(/fehlt der Link/);
  expect(screen.getByLabelText("Kalender-Link")).toBeTruthy();
  expect(screen.queryByRole("button", { name: "Noch einmal versuchen" })).toBeNull();
  expect(screen.getByText("Geo · 8b")).toBeTruthy();
  cleanup();
  // The calendar leads to the place for it.
  render(<Page />);
  onSettings.mockClear();
  fireEvent.click(await screen.findByRole("button", { name: "Link einfügen" }));
  expect(onSettings).toHaveBeenCalledOnce();
});

test("a file is chosen, and a timetable is removed after one question", async () => {
  render(<Point />);
  await screen.findByLabelText("Kalender-Link");
  // The app looks before and after it has read the link.
  await waitFor(() => expect(called("timetable_source").length).toBe(2));
  // The teacher closes the dialog without a file.
  answers.import_timetable = false;
  const looked = called("timetable_source").length;
  click("Kalender-Datei auswählen …");
  await waitFor(() => expect(button("Kalender-Datei auswählen …").disabled).toBe(false));
  expect(called("timetable_source").length).toBe(looked);
  refusals.import_timetable = "notACalendar";
  click("Kalender-Datei auswählen …");
  await screen.findByText(/steht kein Kalender/);
  delete refusals.import_timetable;
  answers.import_timetable = true;
  source = { ...LINK, kind: "file", name: "Plan.ics" };
  click("Kalender-Datei auswählen …");
  await screen.findByText("Aus der Datei „Plan.ics“");
  expect(screen.queryByRole("button", { name: "Jetzt aktualisieren" })).toBeNull();

  await free("Entfernen …");
  click("Entfernen …");
  click("Behalten");
  expect(called("remove_timetable")).toEqual([]);
  click("Entfernen …");
  refusals.remove_timetable = "keyStore";
  click("Stundenplan entfernen");
  await screen.findByText(/Schlüsselbund deines Computers lässt sich nicht öffnen/);
  delete refusals.remove_timetable;
  source = null;
  click("Stundenplan entfernen");
  await screen.findByLabelText("Kalender-Link");
});

test("the teacher confirms the suggested classes and corrects the others", async () => {
  source = LINK;
  const { rerender } = render(<Point />);
  const shown = (name: RegExp) => screen.getByRole("combobox", { name }).textContent;
  await screen.findByText(/Die App hat Klassen vorgeschlagen/);
  expect([shown(/^Geo · 8b:/), shown(/^Konferenz:/), shown(/^M 10c:/)])
    .toEqual(["8b Geografie", "Klasse wählen", "10c Mathe"]);
  expect(screen.getAllByText("2 Stunden, zuerst Mo., 18. Jan. 2027, 8:00 Uhr, R 203").length).toBe(
    3,
  );
  choose(/^Konferenz:/, "Nicht zeigen");
  // The teacher closes the dialog for the folder.
  choose(/^M 10c:/, "Neue Klasse anlegen …");
  await waitFor(() => expect(onNewClass).toHaveBeenCalledOnce());
  expect(shown(/^M 10c:/)).toBe("10c Mathe");
  onNewClass.mockResolvedValueOnce({ message: "Der Ordner geht nicht." });
  choose(/^M 10c:/, "Neue Klasse anlegen …");
  await screen.findByText("Der Ordner geht nicht.");
  onNewClass.mockResolvedValueOnce({ data: 12 });
  choose(/^M 10c:/, "Neue Klasse anlegen …");
  await waitFor(() => expect(shown(/^M 10c:/)).toBe("Klasse wählen"));
  rerender(
    <Point
      only={[...classes, {
        id: 12,
        name: "M 10c neu",
        kind: "class" as const,
        colour: "blue",
        folders: [],
      }]}
    />,
  );
  expect(shown(/^M 10c:/)).toBe("M 10c neu");
  refusals.assign_kinds = { kind: "unknown" };
  click("Zuordnung speichern");
  await screen.findByText(/Das hat nicht geklappt/);
  delete refusals.assign_kinds;
  calls = [];
  source = { ...LINK, kinds: LINK.kinds.slice(2) };
  click("Zuordnung speichern");
  // Afterwards it shows what is stored now.
  await waitFor(() => expect(screen.queryByText("Konferenz")).toBeNull());
  await waitFor(() =>
    expect(called("assign_kinds")).toEqual([{
      choices: [
        { name: "Geo · 8b", goesTo: { kind: "class", class: 7 } },
        { name: "Konferenz", goesTo: { kind: "nowhere" } },
        { name: "M 10c", goesTo: { kind: "class", class: 12 } },
      ],
    }])
  );
});

test("nothing is saved for a kind that has neither a decision nor a suggestion", async () => {
  source = { ...LINK, kinds: [kind("Konferenz", OPEN)] };
  render(<Point />);
  await screen.findByText("Konferenz");
  expect(screen.queryByText(/vorgeschlagen/)).toBeNull();
  expect(screen.queryByRole("button", { name: "Zuordnung speichern" })).toBeNull();
});

test("asks every ten minutes and when the teacher comes back whether it is time to read", async () => {
  source = LINK;
  render(<Point />);
  await screen.findByText("Verbunden mit untis.test");
  await waitFor(() => expect(called("renew_timetable")).toEqual([{ isWanted: false }]));
  await act(() => Promise.resolve(void vi.advanceTimersByTime(9 * 60 * 1000)));
  expect(called("renew_timetable").length).toBe(1);
  await act(() => Promise.resolve(void vi.advanceTimersByTime(60 * 1000)));
  await waitFor(() => expect(called("renew_timetable").length).toBe(2));
  await act(() => Promise.resolve(void globalThis.dispatchEvent(new Event("focus"))));
  await waitFor(() => expect(called("renew_timetable").length).toBe(3));
  expect(called("renew_timetable")[2]).toEqual({ isWanted: false });
});

test("an area has no lessons, so none can be entered for it", async () => {
  const area: Class = { ...classes[0], id: 9, name: "Oberstufe", kind: "area" };
  await showWeek([area]);
  expect(button("Neue Stunde").disabled).toBe(true);
  cleanup();
  await showWeek([...classes, area]);
  click("Neue Stunde");
  fireEvent.click(await screen.findByRole("combobox", { name: /^Klasse:/ }));
  const names = screen.getAllByRole("option").map((one) => one.textContent);
  expect(names).toEqual(classes.map(({ name }) => name));
});
