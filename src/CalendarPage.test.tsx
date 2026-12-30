import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import type {
  CalendarEvent_Serialize as CalendarEvent,
  Class_Serialize as Class,
  EventDetails_Serialize as EventDetails,
  FederalState,
  Holiday_Serialize as Holiday,
  HolidaysProblem,
  MarkedDates_Serialize as Overview,
  Problem,
} from "./bindings.ts";
import { CalendarPage } from "./CalendarPage.tsx";
import { EventStep } from "./EventStep.tsx";
import type { NamesInChat } from "./Items.tsx";
import { useHolidays } from "./useHolidays.ts";
import type { Timetable } from "./useTimetable.ts";

const NO_TIMETABLE: Timetable = {
  source: null,
  isKnown: true,
  sourceProblem: null,
  problem: null,
  isReading: false,
  renewed: 0,
  onRead: () => {},
  onChanged: () => Promise.resolve(),
};

const classes = [
  { id: 7, name: "8b Geografie", kind: "class" as const, colour: "blue" as const, folders: [] },
  { id: 2, name: "10c Mathe", kind: "class" as const, colour: "orange" as const, folders: [] },
];
const event = (id: number, title: string, rest: Partial<EventDetails> = {}): CalendarEvent => ({
  id,
  details: {
    class: 7,
    kind: "exam",
    title,
    first: "2027-01-18",
    last: rest.first ?? "2027-01-18",
    begins: null,
    ends: null,
    note: "",
    ...rest,
  },
});
const holiday = (name: string, first: string, last: string, only: string | null = null) => ({
  name,
  only,
  first,
  last,
  isSchool: true,
});

let calls: [string, unknown][];
let overview: Overview;
let refusals: Record<string, Problem | HolidaysProblem>;
let answers: Record<string, unknown>;
/** What loading the holidays of Hesse ends with. */
let slow: Promise<unknown>;
/** The answers about the calendar, if the test lets them go. */
let waiting: ((value: Overview) => void)[] | null;

beforeEach(() => {
  vi.useFakeTimers({ toFake: ["Date"], now: new Date(2027, 0, 13, 12) });
  calls = [];
  refusals = {};
  answers = {};
  slow = Promise.resolve(null);
  waiting = null;
  overview = { events: [], holidays: null, marks: [], hasTimetable: false };
  mockIPC((command, input) => {
    calls.push([command, input]);
    if (command === "read_calendar" && waiting) return new Promise((go) => waiting?.push(go));
    if (command in refusals) return Promise.reject(refusals[command]);
    if (command === "renew_holidays" && (input as { state: string }).state === "HE") return slow;
    return command === "read_calendar" ? structuredClone(overview) : answers[command] ?? null;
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

const withHolidays = (...days: Holiday[]) => ({
  loaded: "2027-01-02",
  first: "2025-08-01",
  last: "2028-07-31",
  days,
});
const called = (command: string) =>
  calls.filter(([name]) => name === command).map(([, input]) => input);

/** The page as the app shows it, with the state that the teacher has chosen. */
function Page(
  { state = null, onChoose = () => Promise.resolve(null), only = classes, span = "month" }: {
    state?: FederalState | null;
    onChoose?: (state: FederalState | null) => Promise<string | null>;
    only?: Class[];
    span?: "month" | "week" | "year";
  },
) {
  const loading = useHolidays(state, true);
  return (
    <CalendarPage
      classes={only}
      chats={null}
      holidays={{ state, isUnreadable: false, onChoose, loading }}
      timetable={NO_TIMETABLE}
      span={span}
      onSpan={() => {}}
      onSettings={() => {}}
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

async function show(props: Parameters<typeof Page>[0] = {}) {
  const shown = render(<Page {...props} />);
  await waitFor(() => expect(called("read_calendar").length).toBeGreaterThan(0));
  await screen.findByRole("heading", { name: "Nächste Termine" });
  return shown;
}
const button = (name: string | RegExp) => screen.getByRole<HTMLButtonElement>("button", { name });
/** The field of a day in the month. */
const day = (name: string) =>
  button(new RegExp(`^\\S+, ${name}.*: Termin eintragen$`)).closest("td")!;
const field = (label: string) => screen.getByLabelText<HTMLInputElement>(label);
const type = (label: string, value: string) =>
  fireEvent.change(field(label), { target: { value } });
/** What the form was sent with last. */
const stored = () => called("write_event").at(-1);

test("shows an empty month and goes to others", async () => {
  await show();
  expect(screen.getByRole("heading", { level: 2, name: "Januar 2027" })).toBeTruthy();
  expect(day("13. Januar 2027").ariaCurrent).toBe("date");
  expect(screen.getAllByRole("columnheader").map((one) => one.textContent))
    .toEqual(["Mo", "Di", "Mi", "Do", "Fr", "Sa", "So"]);
  await screen.findByText(/Noch nichts eingetragen/);
  fireEvent.click(button("Monat davor"));
  expect(screen.getByRole("heading", { name: "Dezember 2026" })).toBeTruthy();
  expect(document.querySelectorAll("td[aria-current]").length).toBe(0);
  fireEvent.click(button("Heute"));
  fireEvent.click(button("Monat danach"));
  expect(screen.getByRole("heading", { name: "Februar 2027" })).toBeTruthy();
});

test("shows a date on each of its days, and what comes next beside the month", async () => {
  overview.events = [
    event(1, "Vorbei", { first: "2027-01-12" }),
    event(2, "Fahrt", { kind: "other", first: "2027-01-12", last: "2027-01-14", begins: "08:00" }),
    event(3, "Schulaufgabe", { first: "2027-01-18", class: 2 }),
    event(4, "Konferenz", { first: "2027-03-01", class: null }),
  ];
  await show();
  await screen.findAllByText("Fahrt");
  const on = (name: string) =>
    within(day(name)).getAllByRole("button").slice(1).map((one) => one.textContent);
  expect(on("11. Januar 2027")).toEqual([]);
  expect(on("12. Januar 2027")).toEqual(["Vorbei", "8:00Fahrt"]);
  expect(on("14. Januar 2027")).toEqual(["Fahrt"]);
  expect(on("15. Januar 2027")).toEqual([]);
  expect(button("Ändern: Schulaufgabe, 10c Mathe, Mo., 18. Jan. 2027").className).toContain("exam");
  const next = within(screen.getByRole("region", { name: "Nächste Termine" }));
  // What still goes on belongs to it, and what is over does not.
  expect(next.getAllByRole("listitem").map((one) => one.querySelector("strong")?.textContent))
    .toEqual(["Fahrt", "Schulaufgabe", "Konferenz"]);
  expect(next.getAllByRole("listitem")[2].textContent).toContain("Ohne Klasse");
});

test("enters a date with a click on its day", async () => {
  await show();
  fireEvent.click(day("20. Januar 2027").querySelector("button")!);
  const form = screen.getByRole("dialog", { name: "Neuer Termin" });
  expect(field("Tag").value).toBe("2027-01-20");
  expect(within(form).getByText(/kennt der Agent nur in einem Chat ohne Klasse/)).toBeTruthy();
  type("Titel", "Schulaufgabe Globus");
  fireEvent.click(screen.getByRole("combobox", { name: "Klasse: Ohne Klasse" }));
  fireEvent.click(screen.getByRole("option", { name: "8b Geografie" }));
  expect(within(form).queryByText(/kennt der Agent nur in einem Chat ohne Klasse/)).toBeNull();
  type("Beginn, wenn du magst", "08:00");
  type("Ende, wenn du magst", "08:45");
  type("Notiz", "Kapitel 1.7");
  overview.events = [event(1, "Schulaufgabe Globus", { first: "2027-01-20" })];
  fireEvent.click(button("Speichern"));
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  const { details } = event(0, "Schulaufgabe Globus", {
    first: "2027-01-20",
    begins: "08:00",
    ends: "08:45",
    note: "Kapitel 1.7",
  });
  expect(stored()).toEqual({ replaces: null, details });
  expect(within(day("20. Januar 2027")).getByText("Schulaufgabe Globus")).toBeTruthy();
});

test("the only class is chosen already", async () => {
  await show({ only: classes.slice(0, 1) });
  fireEvent.click(button("Neuer Termin"));
  expect(field("Tag").value).toBe("2027-01-13");
  expect(screen.getByRole("combobox", { name: "Klasse: 8b Geografie" })).toBeTruthy();
});

test("says what is wrong with a date and stores nothing", async () => {
  await show();
  fireEvent.click(button("Neuer Termin"));
  const save = () => fireEvent.submit(button("Speichern").closest("form")!);
  const wrong = () => screen.queryByRole("alert")?.textContent;
  save();
  expect(wrong()).toMatch(/einen Titel/);
  type("Titel", "Fahrt");
  expect(wrong()).toBeUndefined();
  const last = "Bis, bei mehreren Tagen";
  const [begins, ends] = ["Beginn, wenn du magst", "Ende, wenn du magst"];
  for (
    const [label, value, right, message] of [
      ["Tag", "", "2027-01-18", /Wähle den Tag/],
      [last, "2027-01-17", "", /liegt vor dem ersten/],
      [last, "2028-01-19", "", /höchstens ein Jahr/],
      [ends, "09:00", "", /wann der Termin beginnt/],
    ] as const
  ) {
    type(label, value);
    save();
    expect(wrong()).toMatch(message);
    type(label, right);
  }
  type(begins, "09:00");
  type(ends, "09:00");
  save();
  expect(wrong()).toMatch(/nach dem Beginn/);
  expect(stored()).toBeUndefined();
  // Over several days the end belongs to the last one.
  type(last, "2027-01-20");
  save();
  await waitFor(() =>
    expect(stored()).toMatchObject({
      details: { first: "2027-01-18", last: "2027-01-20", begins: "09:00", ends: "09:00" },
    })
  );
});

test("changes and deletes a date, and keeps the text when the app refuses", async () => {
  overview.events = [event(5, "Globus", { note: "Kapitel 1.7" })];
  await show();
  fireEvent.click((await screen.findAllByRole("button", { name: /Ändern: Globus/ }))[0]);
  expect(field("Notiz").value).toBe("Kapitel 1.7");
  expect(field("Bis, bei mehreren Tagen").value).toBe("");
  type("Titel", "Globus 2");
  refusals.write_event = { kind: "eventChanged" };
  fireEvent.click(button("Speichern"));
  await screen.findByText(/inzwischen geändert oder gelöscht/);
  expect(field("Titel").value).toBe("Globus 2");
  expect(stored()).toMatchObject({ replaces: 5, details: { title: "Globus 2" } });
  fireEvent.click(button("Abbrechen"));
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(screen.queryByText(/inzwischen geändert oder gelöscht/)).toBeNull();

  fireEvent.click(screen.getAllByRole("button", { name: /Ändern: Globus/ })[0]);
  fireEvent.click(button("Löschen …"));
  fireEvent.click(button("Behalten"));
  expect(called("delete_event")).toEqual([]);
  fireEvent.click(button("Löschen …"));
  overview.events = [];
  fireEvent.click(button("Termin löschen"));
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  expect(called("delete_event")).toEqual([{ event: 5 }]);
  expect(screen.queryByText("Globus")).toBeNull();
});

test("shows the holidays of the chosen state and where they come from", async () => {
  overview.holidays = withHolidays(
    holiday("Weihnachtsferien", "2026-12-24", "2027-01-08"),
    holiday("Winterferien", "2027-01-14", "2027-01-19", "berufliche Schulen"),
  );
  await show({ state: "MV" });
  await screen.findAllByText("Weihnachtsferien");
  expect(called("renew_holidays").length).toBe(1);
  const isFree = (name: string) => day(name).classList.contains("free");
  expect([isFree("8. Januar 2027"), isFree("9. Januar 2027")]).toEqual([true, false]);
  // The name stands where they begin and on each Monday, and screen readers hear it on every day.
  expect(screen.getAllByText("Winterferien (berufliche Schulen)").length).toBe(2);
  expect(button(/^Freitag, 15\. Januar 2027, Winterferien \(berufliche Schulen\):/)).toBeTruthy();
  expect(screen.getByText(/Lizenz/).textContent)
    .toContain("OpenHolidays, Lizenz ODbL 1.0, Stand 2. Januar 2027");
  fireEvent.click(button("OpenHolidays"));
  expect(called("open_page")).toEqual([{ page: "openHolidays" }]);
  expect(screen.queryByText(/sind nur vom/)).toBeNull();
  // They are not known for ever, which must not look like a month without holidays.
  for (let month = 0; month < 19; month++) fireEvent.click(button("Monat danach"));
  expect(screen.getByRole("heading", { name: "August 2028" })).toBeTruthy();
  expect(screen.getByText(/nur vom 1\. August 2025 bis zum 31\. Juli 2028 bekannt/)).toBeTruthy();
});

test("the teacher chooses their state in the calendar", async () => {
  const onChoose = vi.fn(() => Promise.resolve(null as string | null));
  const { rerender } = await show({ onChoose });
  expect(called("renew_holidays")).toEqual([]);
  expect(screen.getByText(/Wähle dein Bundesland/)).toBeTruthy();
  const choose = (name: string) => {
    fireEvent.click(screen.getByRole("combobox", { name: /^Bundesland:/ }));
    fireEvent.click(screen.getByRole("option", { name }));
  };
  onChoose.mockResolvedValueOnce("Das hat nicht geklappt.");
  choose("Bayern");
  await screen.findByText("Das hat nicht geklappt.");
  choose("Bayern");
  await waitFor(() => expect(screen.queryByText("Das hat nicht geklappt.")).toBeNull());
  expect(onChoose.mock.calls).toEqual([["BY"], ["BY"]]);
  overview.holidays = withHolidays(holiday("Frei", "2027-01-20", "2027-01-20"));
  rerender(<Page state="BY" onChoose={onChoose} />);
  await screen.findByText("Frei");
  choose("Keine Ferien");
  expect(onChoose).toHaveBeenLastCalledWith(null);
});

test("says why there are no holidays and tries it again", async () => {
  refusals.renew_holidays = "offline";
  overview.events = [event(1, "Globus")];
  await show({ state: "BY" });
  await screen.findByText(/Dafür braucht die App das Internet\.$/);
  expect(screen.getAllByText("Globus").length).toBe(2);
  overview.holidays = withHolidays(holiday("Alt", "2027-01-20", "2027-01-20"));
  refusals.renew_holidays = "noData";
  fireEvent.click(button("Noch einmal versuchen"));
  await screen.findByText(/gerade keine Ferien\. Du siehst den Stand vom 2\. Januar 2027\./);
  expect(await screen.findByText("Alt")).toBeTruthy();
  delete refusals.renew_holidays;
  fireEvent.click(button("Noch einmal versuchen"));
  await waitFor(() => expect(screen.queryByRole("alert")).toBeNull());
  expect(called("renew_holidays").length).toBe(3);
});

test("a late answer for the state before says nothing about the new one", async () => {
  let refuse = (_: HolidaysProblem) => {};
  slow = new Promise((_, reject) => refuse = reject);
  const { rerender } = await show({ state: "HE" });
  rerender(<Page state="BY" />);
  await waitFor(() => expect(called("renew_holidays").length).toBe(2));
  await act(async () => {
    refuse("offline");
    await slow.catch(() => {});
  });
  expect(screen.queryByRole("alert")).toBeNull();
});

test("a calendar that cannot be opened says so", async () => {
  refusals.read_calendar = { kind: "calendarUnavailable" };
  await show();
  await screen.findByText(/Der Kalender lässt sich gerade nicht öffnen/);
  expect(screen.queryByText(/Noch nichts eingetragen/)).toBeNull();
});

test("what has to be done stands on its day and opens there", async () => {
  const todo = (id: number, text: string, day: string | null, done: string | null = null) => ({
    id,
    place: id,
    details: { class: 7, text, due: day && { day, lesson: null }, done },
    lesson: null,
  });
  answers.read_todos = {
    today: "2027-01-13",
    all: [
      todo(1, "Kopieren", "2027-01-18"),
      todo(2, "Brief", "2027-01-18", "2027-01-12"),
      todo(3, "Ordnen", null),
    ],
  };
  await show();
  const on = within(day("18. Januar 2027"));
  await on.findByRole("button", { name: "Ändern: Brief, 8b Geografie, erledigt" });
  fireEvent.click(on.getByRole("button", { name: "Ändern: Kopieren, 8b Geografie, zu erledigen" }));
  within(screen.getByRole("dialog", { name: "Zu erledigen" })).getByDisplayValue("Kopieren");
  fireEvent.click(button("Abbrechen"));
  // Those without a day are here too, also without an AI.
  fireEvent.click(button("2 weitere Einträge anzeigen"));
  button("Ändern: Ordnen");
});

const globe = event(3, "Globus");
const moved = event(4, "Globus", { first: "2027-01-20" });
const step = (before: CalendarEvent[], after: CalendarEvent[], names: NamesInChat = null) => {
  const ways = { kind: "eventChange" as const, change: 9, before, after, names };
  return render(<EventStep {...ways} />).container;
};
const UNDO = "Rückgängig machen";

test("the chat says what the agent has changed in the calendar", () => {
  expect(step([], [globe]).textContent)
    .toContain("Kalender. Eingetragen: „Globus“, Mo., 18. Jan. 2027");
  expect(step([globe], [moved]).textContent).toContain(
    "Kalender. Geändert: „Globus“, Mi., 20. Jan. 2027 (vorher: „Globus“, Mo., 18. Jan. 2027)",
  );
  expect(step([globe], []).textContent)
    .toContain("Kalender. Gelöscht: „Globus“, Mo., 18. Jan. 2027");
});

test("a long list is folded, and what was changed stands first", async () => {
  answers = { can_undo_event: true };
  const others = [1, 2, 3, 4, 5, 6].map((id) => event(10 + id, `Termin ${id}`));
  const container = step([globe], [moved, ...others]);
  const lines = () => within(container).getAllByRole("listitem").map((one) => one.textContent);
  expect(lines()).toHaveLength(5);
  expect(lines()[0]).toMatch(/^Geändert: „Globus“, Mi/);
  expect(lines()[1]).toMatch(/^Eingetragen: „Termin 1“/);
  fireEvent.click(screen.getByRole("button", { name: "2 weitere Einträge anzeigen" }));
  expect(lines()).toHaveLength(7);
  fireEvent.click(screen.getByRole("button", { name: "Weniger anzeigen" }));
  expect(lines()).toHaveLength(5);
  // One button for all of them.
  expect(await screen.findAllByRole("button", { name: UNDO })).toHaveLength(1);
});

test("in a chat without a class each date says to what it belongs", () => {
  const names = new Map([[7, "8b Geografie"]]);
  const lines = step([], [globe, event(5, "Konferenz", { class: null })], names).textContent;
  expect(lines).toContain("„Globus“ für 8b Geografie, Mo.");
  expect(lines).toContain("„Konferenz“ ohne Klasse, Mo.");
});

test("the page says what the agent knows and that it goes to the AI", async () => {
  await show();
  const text = screen.getByText(/^Der Agent kennt die Ferien/).textContent;
  expect(text).toMatch(
    /In einem Chat ohne Klasse kennt er die Termine, die Stunden und die Schuljahrespläne aller Klassen und Bereiche und alles, was du zu erledigen hast\. Mit deinen Nachrichten geht das an die KI/,
  );
});

test("a change of the agent is taken back once", async () => {
  answers = { can_undo_event: true, undo_event: true };
  step([], [globe]);
  fireEvent.click(await screen.findByRole("button", { name: UNDO }));
  await screen.findByText("Rückgängig gemacht.");
  expect(called("undo_event")).toEqual([{ change: 9 }]);
  expect(screen.queryByRole("button")).toBeNull();
});

test("what somebody has changed since is not taken back", async () => {
  answers = { can_undo_event: false };
  step([], [globe]);
  await screen.findByText("Im Kalender steht das inzwischen anders.");
  expect(screen.queryByRole("button")).toBeNull();
  cleanup();
  // The teacher or another chat was faster than the click.
  answers = { can_undo_event: true, undo_event: false };
  step([], [globe]);
  fireEvent.click(await screen.findByRole("button", { name: UNDO }));
  await screen.findByText("Im Kalender steht das inzwischen anders.");
});

test("a broken calendar is not a change by somebody else", async () => {
  refusals = {
    can_undo_event: { kind: "calendarUnavailable" },
    undo_event: { kind: "calendarUnavailable" },
  };
  step([], [globe]);
  fireEvent.click(await screen.findByRole("button", { name: UNDO }));
  await screen.findByText(/Der Kalender lässt sich gerade nicht öffnen/);
  expect(screen.queryByText(/inzwischen anders/)).toBeNull();
  expect(screen.getByRole("button", { name: UNDO })).toBeTruthy();
});

test("a late answer about the state before shows nothing", async () => {
  const only = (name: string) => ({
    ...overview,
    holidays: withHolidays(holiday(name, "2027-01-20", "2027-01-20")),
  });
  const { rerender } = await show({ state: "BY" });
  const late: typeof waiting = [];
  waiting = late;
  rerender(<Page state="HH" />);
  await waitFor(() => expect(late.length).toBeGreaterThan(0));
  waiting = null;
  overview = only("Berliner Tag");
  rerender(<Page state="BE" />);
  expect((await screen.findAllByText("Berliner Tag")).length).toBeGreaterThan(0);
  await act(() => Promise.resolve(late.forEach((answer) => answer(only("Hamburger Tag")))));
  expect(screen.queryAllByText("Hamburger Tag")).toEqual([]);
  expect(screen.getAllByText("Berliner Tag").length).toBeGreaterThan(0);
});

test("a date without lessons says what it does, and the week is read again", async () => {
  answers = { read_week: { lessons: [], letter: null, weekly: [] } };
  render(<Page span="week" />);
  await waitFor(() => expect(called("read_week").length).toBeGreaterThan(0));
  fireEvent.click(screen.getAllByRole("button", { name: "Neuer Termin" })[0]);
  const form = screen.getByRole("dialog");
  expect(form.textContent).not.toContain("fallen die Stunden");
  fireEvent.click(within(form).getByRole("radio", { name: "Kein Unterricht" }));
  expect(form.textContent).toContain("fallen die Stunden aller Klassen aus");
  type("Titel", "Wandertag");
  const before = called("read_week").length;
  overview.events = [
    event(1, "Wandertag", { kind: "noLessons", class: null, first: "2027-01-14" }),
  ];
  fireEvent.click(button("Speichern"));
  await waitFor(() => expect(called("read_week").length).toBeGreaterThan(before));
  expect(stored()).toMatchObject({ details: { kind: "noLessons", class: null } });

  // Moved to another day it takes out other lessons.
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  fireEvent.click(await screen.findByRole("button", { name: /^Ändern: Wandertag/ }));
  const reads = called("read_week").length;
  type("Tag", "2027-01-19");
  overview.events = [
    event(2, "Wandertag", { kind: "noLessons", class: null, first: "2027-01-19" }),
  ];
  fireEvent.click(button("Speichern"));
  await waitFor(() => expect(called("read_week").length).toBeGreaterThan(reads));
  expect(stored()).toMatchObject({ replaces: 1, details: { first: "2027-01-19" } });
});

test("a date without lessons of one class is among the next dates", async () => {
  overview.events = [event(1, "Wandertag", { kind: "noLessons" })];
  await show();
  const next = within(screen.getByRole("region", { name: "Nächste Termine" }));
  fireEvent.click(await next.findByRole("button", { name: /^Wandertag/ }));
  const form = screen.getByRole("dialog", { name: "Termin ändern" });
  expect(form.textContent).toContain("fallen die Stunden der Klasse aus");
});

test.each(["month", "week"] as const)(
  "the arrows of the %s stand before the dates, whose length would move them",
  async (span) => {
    answers.read_week = { lessons: [], weekly: [], letter: null, marks: [] };
    render(<Page span={span} />);
    await waitFor(() =>
      expect(called(`read_${span === "month" ? "calendar" : "week"}`)).not.toEqual([])
    );
    const heading = document.getElementById(span)!;
    const unit = span === "month" ? "Monat" : "Woche";
    for (const name of [`${unit} davor`, `${unit} danach`, "Heute"]) {
      const place = heading.compareDocumentPosition(button(name));
      expect(place & Node.DOCUMENT_POSITION_PRECEDING).toBeTruthy();
    }
  },
);

const area: Class = { ...classes[0], id: 9, name: "Oberstufe", kind: "area" };

/** Whether the form asks for the kind of the date. */
const asksForKind = () => screen.queryByRole("group", { name: "Art" }) !== null;
const saveInArea = async () => {
  fireEvent.change(screen.getByLabelText("Titel"), { target: { value: "Infoabend" } });
  fireEvent.click(screen.getByRole("button", { name: "Speichern" }));
  await waitFor(() => expect(called("write_event").length).toBe(1));
  expect(called("write_event")[0]).toMatchObject({ details: { class: 9, kind: "other" } });
};

test("a date that was begun as an exam is none any more in an area", async () => {
  await show({ only: [...classes, area] });
  fireEvent.click(screen.getByRole("button", { name: "Neuer Termin" }));
  fireEvent.click(screen.getByRole("radio", { name: "Prüfung" }));
  expect(asksForKind()).toBe(true);
  fireEvent.click(screen.getByRole("combobox", { name: /^Klasse oder Bereich:/ }));
  fireEvent.click(screen.getByRole("option", { name: "Oberstufe" }));
  expect(asksForKind()).toBe(false);
  await saveInArea();
});

test("with an area alone, a new date is one of it from the start", async () => {
  await show({ only: [area] });
  fireEvent.click(screen.getByRole("button", { name: "Neuer Termin" }));
  expect(asksForKind()).toBe(false);
  await saveInArea();
});

test("a new exam is news for the school year, because it takes a lesson", async () => {
  answers.read_whole_year = {
    year: "2026-08-01",
    last: "2027-07-31",
    holidays: [],
    knowsHolidays: true,
    plans: [],
  };
  render(<Page span="year" />);
  await screen.findByRole("heading", { name: "Schuljahr 2026/27" });
  await act(async () => {});
  const before = called("read_whole_year").length;
  fireEvent.click(button("Neuer Termin"));
  type("Titel", "Schulaufgabe");
  overview.events = [event(1, "Schulaufgabe")];
  fireEvent.click(button("Speichern"));
  await waitFor(() => expect(called("read_whole_year").length).toBeGreaterThan(before));
});
