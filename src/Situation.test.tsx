import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import type {
  CalendarEvent_Serialize as CalendarEvent,
  CalendarSpan,
  ChatEntry_Serialize as ChatEntry,
  Lesson_Serialize as Lesson,
  MarkedDates_Serialize as MarkedDates,
  MarkedWeek_Serialize as MarkedWeek,
  Occasion_Serialize as Occasion,
  Part,
  Problem,
  Readiness,
  Situation_Serialize as Situation,
} from "./bindings.ts";
import { CalendarPage } from "./CalendarPage.tsx";
import type { Timetable } from "./useTimetable.ts";

const timetable: Timetable = {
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
const DAY = "2027-01-14";
const lesson = (id: number, begins: string, rest: Partial<Lesson> = {}): Lesson => ({
  origin: { kind: "weekly", id, day: DAY },
  class: 7,
  title: null,
  number: null,
  day: DAY,
  begins,
  ends: `${begins.slice(0, 2)}:45`,
  room: "",
  state: "held",
  ...rest,
});
const mark = (readiness: Readiness, ...ids: number[]) => ({
  parts: ids.map((id): Part => ({ kind: "weekly", id, day: DAY })),
  readiness,
});
const chat = (id: number, name: string): ChatEntry => ({
  id,
  class: 7,
  name,
  at: null,
  state: "finished",
  isNew: false,
});
const globe = chat(1, "Globus");
const occasion: Occasion = {
  parts: [{ kind: "weekly", id: 1, day: DAY }, { kind: "weekly", id: 2, day: DAY }],
  class: 7,
  title: null,
  first: DAY,
  last: DAY,
  begins: "08:00",
  ends: "09:45",
  room: "",
  state: "held",
  isFinished: false,
};
const nothing: Situation = {
  preparation: { occasion, chats: [], chosen: [], files: [] },
  isOver: false,
  remark: null,
  before: null,
  notes: [],
  exam: null,
  sequence: null,
};
const exam: CalendarEvent = {
  id: 5,
  details: {
    class: 7,
    kind: "exam",
    title: "Netztest",
    first: "2027-01-20",
    last: "2027-01-20",
    begins: null,
    ends: null,
    note: "",
  },
};

let calls: [string, unknown][];
let dates: MarkedDates;
let week: MarkedWeek;
let situation: Situation;
let files: unknown;
let refusals: Record<string, Problem>;
const ways = {
  onPrepare: vi.fn(),
  onSubstitute: vi.fn(),
  onOpenChat: vi.fn(),
  onOpenFile: vi.fn(),
  onNotes: vi.fn(),
  onAboutTodo: vi.fn(),
};
const onSpan = vi.fn();

beforeEach(() => {
  vi.useFakeTimers({
    toFake: ["Date", "setInterval", "clearInterval"],
    now: new Date(2027, 0, 13, 12),
    shouldAdvanceTime: true,
  });
  calls = [];
  refusals = {};
  dates = { events: [], holidays: null, marks: [], hasTimetable: true };
  week = {
    letter: null,
    weekly: [],
    lessons: [
      lesson(1, "08:00"),
      lesson(2, "09:00"),
      lesson(3, "10:00", { class: 2 }),
      lesson(4, "11:00"),
      lesson(5, "12:00", { state: "cancelled" }),
      lesson(6, "13:00", { class: null, title: "AG", origin: { kind: "program", id: 6 } }),
      lesson(7, "14:00", { class: 2 }),
    ],
    marks: [mark("nothing", 1, 2), mark("begun", 3), mark("finished", 4), mark("past", 7)],
  };
  situation = nothing;
  files = {
    folders: [{ name: "8b", location: "/8b", shared: [] }],
    files: ["Folien.pptx", "Karte.pdf"].map((name) => ({
      folder: "8b/Globus",
      name,
      document: null,
    })),
    missing: [],
    gone: [],
    truncated: false,
    unreadable: false,
    last_change: null,
  };
  Element.prototype.scrollIntoView = () => {};
  mockIPC((command, input) => {
    calls.push([command, input]);
    if (command in refusals) return Promise.reject(refusals[command]);
    if (command === "read_calendar") return structuredClone(dates);
    if (command === "read_week") return structuredClone(week);
    if (command === "read_situation") return structuredClone(situation);
    if (command === "list_files") return files;
    return null;
  });
  vi.spyOn(console, "error").mockImplementation(() => {});
});
afterEach(() => {
  cleanup();
  clearMocks();
  vi.useRealTimers();
  vi.restoreAllMocks();
  vi.clearAllMocks();
});

const page = (chats: ChatEntry[] = [globe], span: CalendarSpan | null = null) => (
  <CalendarPage
    classes={classes}
    chats={chats}
    holidays={{
      state: "BY",
      isUnreadable: false,
      onChoose: () => Promise.resolve(null),
      loading: { isLoading: false, problem: null, renewed: 0, onRetry: () => {} },
    }}
    timetable={timetable}
    span={span}
    onSpan={onSpan}
    onSettings={() => {}}
    hidden={[]}
    onHide={() => {}}
    onYear={() => {}}
    {...ways}
  />
);
const called = (command: string) =>
  calls.filter(([name]) => name === command).map(([, input]) => input);
const button = (name: string | RegExp) => screen.getByRole<HTMLButtonElement>("button", { name });
const has = (name: string | RegExp) => screen.queryByRole("button", { name }) !== null;
const click = (name: string | RegExp) => fireEvent.click(button(name));
const dialog = () => within(screen.getByRole("dialog"));
const headings = () =>
  dialog().getAllByRole("heading", { level: 3 }).map((heading) => heading.textContent);
const FIRST = /^8b Geografie, .*, 8:00 bis/;
/** Opens a lesson, and waits for what the app knows about it. */
async function open(name: RegExp = FIRST) {
  const shown = render(page());
  fireEvent.click(await screen.findByRole("button", { name }));
  await vi.waitFor(() => expect(called("read_situation").length).toBeGreaterThan(0));
  await act(() => Promise.resolve());
  return shown;
}

test("the week says in words how far each lesson is prepared, and counts what is missing", async () => {
  const { rerender } = render(page());
  await screen.findByText("1 Stunde ist noch nicht vorbereitet.");
  const names = screen.getAllByRole("button", { name: / bis \d+:45 Uhr/ })
    .map((one) => one.getAttribute("aria-label")!.replace(/^.* Uhr/, ""));
  expect(names).toEqual([
    ", noch nicht vorbereitet",
    ", noch nicht vorbereitet",
    ", Vorbereitung begonnen",
    ", fertig vorbereitet",
    ", fällt aus",
    ", noch ohne Klasse",
    ", mit Vorbereitung",
  ]);
  const icons = [...document.querySelectorAll(".readiness")].map((icon) => icon.classList);
  expect(icons.map((names) => names.contains("lucide-circle-check"))).toEqual([
    false,
    false,
    false,
    true,
    false,
  ]);
  // A chat is deleted while the week is open.
  week.marks[1] = mark("nothing", 3);
  rerender(page([]));
  await screen.findByText("2 Stunden sind noch nicht vorbereitet.");
  // Without anything missing the line goes, also when only the time has gone on.
  week.marks = [];
  await act(() => vi.advanceTimersByTimeAsync(60_000));
  await vi.waitFor(() => expect(screen.queryByText(/nicht vorbereitet\./)).toBeNull());
});

test("begins with the week when there is a timetable, until the teacher chooses", async () => {
  const pressed = () =>
    ["Monat", "Woche"].filter((name) => button(name).getAttribute("aria-pressed") === "true");
  const { rerender } = render(page());
  expect(pressed()).toEqual([]);
  await vi.waitFor(() => expect(pressed()).toEqual(["Woche"]));
  click("Monat");
  expect(onSpan).toHaveBeenCalledWith("month");
  rerender(page([], "month"));
  expect(pressed()).toEqual(["Monat"]);
  cleanup();
  dates.hasTimetable = false;
  render(page());
  await vi.waitFor(() => expect(pressed()).toEqual(["Monat"]));
  cleanup();
  refusals.read_calendar = { kind: "calendarUnavailable" };
  render(page());
  await vi.waitFor(() => expect(pressed()).toEqual(["Monat"]));
  screen.getByRole("alert");
});

test("a calendar that cannot be read is logged once", async () => {
  refusals = {
    read_calendar: { kind: "calendarUnavailable" },
    read_week: { kind: "calendarUnavailable" },
  };
  render(page([], "week"));
  for (let minute = 0; minute < 3; minute++) {
    await act(() => vi.advanceTimersByTimeAsync(60_000));
  }
  expect(called("read_week").length).toBeGreaterThan(3);
  expect(console.error).toHaveBeenCalledTimes(2);
});

test("a class of which nothing is known gets only the way to begin", async () => {
  await open();
  expect(called("read_situation")[0]).toEqual({
    part: { kind: "weekly", id: 1, day: DAY },
    day: DAY,
  });
  expect(headings()).toEqual(["Für diese Stunde"]);
  button("Fällt aus");
  expect(button("Stunde vorbereiten").className).toBe("primary");
  click("Stunde vorbereiten");
  expect(ways.onPrepare).toHaveBeenCalledWith(occasion);
  click("Vertretung vorbereiten");
  expect(ways.onSubstitute).toHaveBeenCalledWith(occasion);
});

test("shows where the class stands", async () => {
  const before = { ...occasion, first: "2027-01-07", last: "2027-01-07" };
  const notes = ["Eins", "Zwei", "Drei", "Vier"].map((text, id) => ({
    id,
    text,
    byTeacher: false,
  }));
  situation = {
    ...nothing,
    before: {
      preparation: { ...nothing.preparation, occasion: before, chats: [1, 99] },
      remark: {
        lesson: before.parts[0],
        class: 7,
        day: before.first,
        begins: "08:00",
        text: "Zu laut.",
      },
    },
    notes: [
      { place: { kind: "class", class: 7 }, notes: notes.slice(0, 1) },
      { place: { kind: "series", class: 7, name: "Gradnetz" }, notes },
    ],
    exam: { event: exam, lessons: 3, isMinimum: true },
    sequence: { title: "Regenwald", first: 5, last: 5, lessons: 8 },
  };
  await open();
  expect(headings()).toEqual(["Hier stehst du", "Für diese Stunde", "Nächste Prüfung"]);
  const standing = within(screen.getByRole("region", { name: "Hier stehst du" }));
  const plan = () => screen.getByText(/^Nach deinem Schuljahresplan/).textContent;
  expect(plan()).toBe("Nach deinem Schuljahresplan: „Regenwald“, Stunde 5 von 8");
  standing.getByText("Die Stunde davor war am Do., 7. Jan.");
  standing.getByText("Zu laut.");
  standing.getByText("Unterrichtssequenz „Gradnetz“");
  expect(standing.getAllByRole("listitem").map((line) => line.textContent)).toEqual([
    "Eins",
    "Zwei",
    "Drei",
    "Vier",
  ]);
  expect(screen.getByRole("region", { name: "Nächste Prüfung" }).textContent).toMatch(
    /Netztest, Mi., 20. Jan. 2027. Von jetzt an sind es bis dahin mindestens 3 Stunden\.$/,
  );
  fireEvent.click(standing.getByRole("button", { name: "Globus" }));
  expect(ways.onOpenChat).toHaveBeenCalledWith(globe);
  click("Alles, was sich der Agent merkt");
  expect(ways.onNotes).toHaveBeenCalledWith(7);

  // Without anything else the place in the plan is reason enough. A double lesson has two places.
  cleanup();
  situation = { ...nothing, sequence: { title: "Regenwald", first: 5, last: 6, lessons: 8 } };
  await open();
  expect(plan()).toMatch(/Stunden 5 und 6 von 8$/);
  cleanup();
  situation = { ...nothing, sequence: { title: "Regenwald", first: 5, last: 7, lessons: 8 } };
  await open();
  expect(plan()).toMatch(/Stunden 5 bis 7 von 8$/);
});

test("shows chats, files and the tick, and changes them", async () => {
  const slides = { path: "8b/Globus/Folien.pptx", whereabouts: "there" as const };
  situation = {
    ...nothing,
    preparation: {
      occasion: { ...occasion, isFinished: true },
      chats: [1],
      chosen: [
        slides,
        { path: "8b/Weg.pdf", whereabouts: "missing" },
        { path: "Stick/Film.mp4", whereabouts: "unreachable" },
      ],
      files: [{ path: "8b/Globus/Blatt.docx", chat: 1 }],
    },
  };
  await open();
  expect(has("Stunde vorbereiten")).toBe(false);
  // Also when the teacher has prepared it for themselves.
  button("Vertretung vorbereiten");
  click("Folien.pptx");
  expect(ways.onOpenFile).toHaveBeenCalledWith(globe, slides.path, {
    ...occasion,
    isFinished: true,
  });
  dialog().getByText("nicht gefunden");
  dialog().getByText("gerade nicht erreichbar");
  expect(has("Weg.pdf")).toBe(false);
  // What a chat has saved is not chosen, so it cannot be taken off.
  click("und 1 weitere Datei");
  button("Blatt.docx");
  expect(has("Blatt.docx gehört nicht mehr dazu")).toBe(false);

  const read = called("read_week").length;
  click("Weg.pdf gehört nicht mehr dazu");
  await vi.waitFor(() => expect(called("read_week").length).toBeGreaterThan(read));
  const { parts } = occasion;
  expect(called("choose_file")).toEqual([
    { class: 7, parts, path: "8b/Weg.pdf", isWanted: false },
  ]);
  await vi.waitFor(() =>
    expect(dialog().getByRole<HTMLInputElement>("checkbox").disabled).toBe(false)
  );
  fireEvent.click(dialog().getByRole("checkbox", { name: "Fertig" }));
  await vi.waitFor(() =>
    expect(called("set_finished")).toEqual([{ class: 7, parts, isFinished: false }])
  );
});

test("a file of the class is chosen for the lesson", async () => {
  await open();
  const taken = { path: "8b/Globus/Karte.pdf", whereabouts: "there" as const };
  click("Datei hinzufügen");
  await screen.findByRole("button", { name: /Karte\.pdf/ });
  const search = (words: string) =>
    fireEvent.change(screen.getByRole("searchbox"), { target: { value: words } });
  search("glob fol");
  expect(has(/Karte\.pdf/)).toBe(false);
  search("nirgends");
  screen.getByText("Keine Datei heißt so.");
  search("");
  refusals.choose_file = { kind: "missing", files: [taken.path] };
  click(/Karte\.pdf/);
  await vi.waitFor(() => expect(dialog().getByRole("alert").textContent).toMatch(/Karte\.pdf/));
  delete refusals.choose_file;
  situation = { ...nothing, preparation: { ...nothing.preparation, chosen: [taken] } };
  await vi.waitFor(() => expect(button(/Karte\.pdf/).disabled).toBe(false));
  click(/Karte\.pdf/);
  await vi.waitFor(() => expect(screen.queryByRole("searchbox")).toBeNull());
  expect(called("choose_file")).toHaveLength(2);
  // Without a chat it opens beside a new one, and the lesson can still be prepared.
  click("Karte.pdf");
  expect(ways.onOpenFile).toHaveBeenCalledWith(null, taken.path, occasion);
  button("Stunde vorbereiten");
  // What is chosen is not offered again.
  click("Datei hinzufügen");
  await screen.findByRole("button", { name: /Folien\.pptx/ });
  expect(screen.getAllByRole("button", { name: /Karte\.pdf/ })).toHaveLength(2);
});

test("says why files of the class are missing in the list", async () => {
  await open();
  files = { ...files as object, files: [], missing: ["Stick"], unreadable: true };
  click("Datei hinzufügen");
  await vi.waitFor(() => expect(dialog().getByRole("alert").textContent).toMatch(/„Stick“/));
  screen.getByText(/Einige Unterordner oder Dateien lassen sich nicht öffnen/);
  click("Auswahl schließen");
  refusals.list_files = { kind: "failed" };
  click("Datei hinzufügen");
  await vi.waitFor(() => expect(dialog().getAllByRole("alert")).toHaveLength(1));
});

test("a past lesson asks how it went", async () => {
  situation = { ...nothing, isOver: true };
  await open(/^10c Mathe, .*14:00/);
  expect(headings()).toEqual(["Wie lief es?"]);
  expect(has("Stunde vorbereiten") || has("Datei hinzufügen")).toBe(false);
  expect(has("Vertretung vorbereiten")).toBe(false);
  fireEvent.change(dialog().getByRole("textbox"), { target: { value: "Gut." } });
  const remark = { lesson: occasion.parts[0], class: 7, day: DAY, begins: "08:00", text: "Gut." };
  situation = { ...situation, remark };
  click("Speichern");
  await screen.findByText("Gut.");
  expect(called("write_remark")).toEqual([{ remark }]);
  click("Ändern");
  fireEvent.change(dialog().getByRole("textbox"), { target: { value: "Sehr gut." } });
  click("Abbrechen");
  screen.getByText("Gut.");
  situation = { ...situation, remark: null };
  click("Löschen");
  await vi.waitFor(() => expect(called("delete_remark")).toEqual([{ lesson: remark.lesson }]));
  await vi.waitFor(() => expect(dialog().getByRole<HTMLInputElement>("textbox").value).toBe(""));
});

test("a cancelled lesson only shows what is there", async () => {
  const cancelled = { ...occasion, state: "cancelled" as const };
  situation = { ...nothing, preparation: { ...nothing.preparation, occasion: cancelled } };
  const { unmount } = await open(/fällt aus/);
  expect(dialog().queryByRole("heading", { level: 3 })).toBeNull();
  unmount();
  situation = {
    ...situation,
    isOver: true,
    preparation: { ...situation.preparation, chats: [1] },
  };
  await open(/fällt aus/);
  expect(headings()).toEqual(["Für diese Stunde"]);
  button("Globus");
  expect(has("Datei hinzufügen") || has("Speichern")).toBe(false);
});

test("a lesson without a class has nothing to read, and a problem leaves the rest", async () => {
  render(page());
  fireEvent.click(await screen.findByRole("button", { name: /^AG, / }));
  await act(() => Promise.resolve());
  expect(called("read_situation")).toEqual([]);
  click("Schließen");
  refusals.read_situation = { kind: "lessonGone" };
  click(FIRST);
  await vi.waitFor(() => expect(dialog().getByRole("alert").textContent).toMatch(/gibt es/));
  click("Verlegen …");
  expect(dialog().queryByRole("alert")).toBeNull();
  dialog().getByLabelText("Neuer Tag");
});

test("an exam shows its preparation above the form, which is stored first", async () => {
  const date: Part = { kind: "date", id: 5 };
  dates = { ...dates, events: [exam], marks: [{ parts: [date], readiness: "begun" }] };
  const { title, first, last } = exam.details;
  const of = { ...occasion, parts: [date], title, first, last, begins: null, ends: null };
  situation = { ...nothing, preparation: { ...nothing.preparation, occasion: of } };
  render(page([globe], "month"));
  fireEvent.click(
    await screen.findByRole("button", { name: /^Ändern: .*, Vorbereitung begonnen$/ }),
  );
  await screen.findByRole("heading", { name: "Für diese Prüfung" });
  expect(called("read_situation")[0]).toEqual({ part: date, day: "2027-01-20" });
  const prepare = () => button("Prüfung vorbereiten");
  expect(has("Vertretung vorbereiten")).toBe(false);
  expect(prepare().disabled).toBe(false);
  const write = (text: string) =>
    fireEvent.change(dialog().getByLabelText("Titel"), { target: { value: text } });
  write("Karte");
  expect(prepare().disabled).toBe(true);
  dialog().getByText(/Speichere zuerst/);
  write(title);
  fireEvent.click(prepare());
  expect(ways.onPrepare).toHaveBeenCalledWith(of);
  // A new date has nothing yet.
  click("Abbrechen");
  click("Neuer Termin");
  expect(screen.queryByRole("heading", { name: "Für diese Prüfung" })).toBeNull();
});
