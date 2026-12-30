import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import type {
  ChatEntry_Serialize as ChatEntry,
  Occasion_Serialize as Occasion,
  Part,
  Preparation_Serialize as Preparation,
  Problem,
  Remark,
  Upcoming_Serialize as LessonsAndExams,
} from "./bindings.ts";
import { LessonsOfChat } from "./LessonsOfChat.tsx";
import { Upcoming } from "./Upcoming.tsx";

const TODAY = "2027-01-11";
const names = new Map([[7, "8b Geografie"], [2, "10c Mathe"]]);

const part = (id: number): Part => ({ kind: "program", id });
const lesson = (id: number, rest: Partial<Occasion> = {}): Occasion => ({
  parts: [part(id)],
  class: 7,
  title: null,
  first: TODAY,
  last: TODAY,
  begins: "08:00",
  ends: "09:30",
  room: "R 203",
  state: "held",
  isFinished: false,
  ...rest,
});
const exam = (id: number, rest: Partial<Occasion> = {}) =>
  lesson(id, {
    parts: [{ kind: "date", id }],
    title: "Globus",
    begins: null,
    ends: null,
    room: "",
    first: "2027-01-18",
    last: "2027-01-18",
    ...rest,
  });
const planned = (occasion: Occasion, rest: Partial<Preparation> = {}): Preparation => ({
  occasion,
  chats: [],
  chosen: [],
  files: [],
  ...rest,
});
const chat = (id: number, name: string): ChatEntry => ({
  id,
  class: 7,
  name,
  at: null,
  state: "finished",
  isNew: false,
});
const remarkOf = (id: number, text: string): Remark => ({
  lesson: part(id),
  class: 7,
  day: TODAY,
  begins: "08:00",
  text,
});

let known: LessonsAndExams;
/** What the next question gets instead, when the test has the answer. */
let late: Promise<LessonsAndExams> | null;
let offered: Preparation[];
/** Why nothing can be read. */
let broken: Problem | null;
/** Why nothing is stored. */
let refusal: Problem | null;
let calls: [string, unknown][];
const events = {
  onPrepare: vi.fn(),
  onOpenChat: vi.fn(),
  onOpenFile: vi.fn(),
};

beforeEach(() => {
  known = { today: TODAY, lessons: [], exams: [], dates: [], over: [] };
  offered = [];
  [broken, refusal, late] = [null, null, null];
  calls = [];
  // `findBy…` looks again with `setInterval`. In a clock that stands still it would only see changes of the page.
  vi.useFakeTimers({ toFake: ["setInterval", "clearInterval"], shouldAdvanceTime: true });
  Element.prototype.scrollIntoView = () => {};
  mockIPC((command, input) => {
    if (command === "read_upcoming") {
      const answer = late;
      late = null;
      return answer ?? (broken ? Promise.reject(broken) : known);
    }
    if (command === "read_occasions") return broken ? Promise.reject(broken) : offered;
    calls.push([command, input]);
    return refusal ? Promise.reject(refusal) : null;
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

const page = (chats: ChatEntry[] = [], news: unknown = null) => (
  <Upcoming classNames={names} chats={chats} news={news} {...events} />
);
const NEXT = { name: "Nächste Stunden" };
async function show(chats: ChatEntry[] = []) {
  const shown = render(page(chats));
  await screen.findByRole("region", NEXT);
  return shown;
}
const minute = () => act(() => vi.advanceTimersByTimeAsync(60_000));
const region = (name: string) => within(screen.getByRole("region", { name }));
const rows = (name: string) => region(name).getAllByRole("listitem").map((row) => row.textContent);
const headings = () => screen.getAllByRole("heading").map((one) => one.textContent);
const button = (name: string | RegExp) => screen.getByRole<HTMLButtonElement>("button", { name });
const field = () => screen.queryByRole<HTMLInputElement>("textbox");
const write = (text: string) => fireEvent.change(field()!, { target: { value: text } });

test("shows the days, the exams and what is prepared for each", async () => {
  const globe = chat(1, "Globus");
  const tomorrow = { first: "2027-01-12", last: "2027-01-12" };
  const paths = ["a.pptx", "b.docx", "c.pdf", "d.docx", "e.docx"];
  known.lessons = [
    planned(lesson(1), {
      chats: [1, 99],
      files: paths.map((name) => ({ path: `8b/Globus/${name}`, chat: 1 })),
    }),
    planned(lesson(2, { class: 2, begins: "10:00", ends: "10:45", room: "", state: "moved" })),
    planned(lesson(3, { ...tomorrow, isFinished: true })),
    planned(lesson(4, { ...tomorrow, state: "cancelled" }), { chats: [1] }),
    planned(lesson(5, { ...tomorrow, state: "cancelled" })),
  ];
  known.exams = [
    planned(exam(1)),
    planned(exam(2, { class: null, last: "2027-01-20", begins: "08:00" })),
  ];
  await show([globe]);
  expect(headings()).toEqual(["Heute", "Morgen", "Prüfungen"]);
  expect(rows("Heute")).toEqual([
    "8:00bis 9:308b GeografieR 203Globusa.pptxb.docxc.pdfund 2 weitere DateienFertig",
    "10:00bis 10:4510c MatheverlegtNoch nichts vorbereitetFertig",
  ]);
  // What is cancelled does not ask for anything, and what is finished neither.
  expect(rows("Morgen")).toEqual([
    "8:00bis 9:308b GeografieR 203Fertig",
    "8:00bis 9:308b GeografieR 203, fällt ausGlobus",
    "8:00bis 9:308b GeografieR 203, fällt aus",
  ]);
  expect(rows("Prüfungen")).toEqual([
    "Mo., 18. Jan.Globus8b GeografieNoch nichts vorbereitetFertig",
    "Mo., 18. Jan.bis Mi., 20. Jan.8:00GlobusOhne Klasse",
  ]);

  fireEvent.click(region("Heute").getByRole("button", { name: "Globus" }));
  expect(events.onOpenChat).toHaveBeenCalledWith(globe);
  fireEvent.click(button("b.docx"));
  expect(events.onOpenFile).toHaveBeenCalledWith(
    globe,
    "8b/Globus/b.docx",
    known.lessons[0].occasion,
  );
  fireEvent.click(region("Prüfungen").getByRole("button", { name: "Noch nichts vorbereitet" }));
  expect(events.onPrepare).toHaveBeenCalledWith(known.exams[0].occasion);
});

test("other dates that are near stand below the exams", async () => {
  const date = {
    class: null,
    kind: "other" as const,
    title: "Konferenz",
    first: "2027-01-12",
    last: "2027-01-12",
    begins: "14:00",
    ends: "16:00",
    note: "",
  };
  known.dates = [
    { id: 1, details: { ...date, class: 7, title: "Fahrt", last: "2027-01-14", ends: null } },
    { id: 2, details: date },
  ];
  await show();
  expect(headings()).toEqual(["Termine"]);
  expect(rows("Termine")).toEqual([
    "Morgenbis Do., 14. Jan.14:00Fahrt8b Geografie",
    "Morgen14:00bis 16:00KonferenzOhne Klasse",
  ]);
});

test("without lessons and exams there is nothing", async () => {
  render(page());
  await act(() => vi.advanceTimersByTimeAsync(0));
  expect(screen.queryByRole("region")).toBeNull();
  known.exams = [planned(exam(1))];
  await minute();
  expect(headings()).toEqual(["Prüfungen"]);
});

test("the day turns while the page is open", async () => {
  const next = { first: "2027-01-14", last: "2027-01-14" };
  known.lessons = [planned(lesson(1)), planned(lesson(2, next))];
  await show();
  expect(headings()).toEqual(["Heute", "Donnerstag, 14. Januar"]);
  known = { ...known, today: "2027-01-14", lessons: [planned(lesson(2, next))] };
  await minute();
  expect(headings()).toEqual(["Heute"]);
});

test("other lessons and chats show at once, and an old answer does not come back", async () => {
  known.lessons = [planned(lesson(1), { chats: [1] })];
  const { rerender } = await show();
  const chats = [chat(1, "Globus")];
  const shown = async (text: string) => {
    await vi.waitFor(() => expect(rows("Heute").join()).toContain(text));
  };
  rerender(page(chats));
  await shown("Globus");
  known = { ...known, lessons: [planned(lesson(1, { room: "R 7" }), { chats: [1] })] };
  rerender(page([...chats]));
  await shown("R 7");
  known = { ...known, lessons: [planned(lesson(1, { room: "R 8" }), { chats: [1] })] };
  rerender(page(chats, "other"));
  await shown("R 8");

  // The answer to an earlier question comes after that to a later one.
  const old = known;
  let answer = (_: LessonsAndExams) => {};
  late = new Promise((done) => answer = done);
  rerender(page(chats, "one"));
  known = { ...known, lessons: [planned(lesson(1, { room: "R 9" }), { chats: [1] })] };
  rerender(page(chats, "two"));
  await shown("R 9");
  await act(() => Promise.resolve(answer(old)));
  await shown("R 9");
});

test("a tick is stored at once, and a refusal shows", async () => {
  const occasion = lesson(1, { parts: [part(1), part(2)] });
  known.lessons = [planned(occasion)];
  await show();
  const tick = () => screen.getByRole<HTMLInputElement>("checkbox", { name: "Fertig" });
  refusal = { kind: "calendarUnavailable" };
  fireEvent.click(tick());
  await screen.findByRole("alert");
  expect(tick().checked).toBe(false);
  refusal = null;
  known = { ...known, lessons: [planned({ ...occasion, isFinished: true })] };
  fireEvent.click(tick());
  await vi.waitFor(() => expect(tick().checked).toBe(true));
  expect(screen.queryByRole("alert")).toBeNull();
  const input = { class: 7, parts: occasion.parts, isFinished: true };
  expect(calls).toEqual([["set_finished", input], ["set_finished", input]]);
  known = { ...known, lessons: [planned(occasion)] };
  fireEvent.click(tick());
  await vi.waitFor(() => expect(tick().checked).toBe(false));
  expect(calls[2]).toEqual(["set_finished", { ...input, isFinished: false }]);
});

test("what was there stays when the calendar cannot be read, and it is logged once", async () => {
  known.lessons = [planned(lesson(1))];
  await show();
  broken = { kind: "calendarUnavailable" };
  await minute();
  await minute();
  expect(screen.getByRole("alert").textContent).toMatch(/Kalender/);
  expect(headings()).toEqual(["Heute"]);
  expect(console.error).toHaveBeenCalledTimes(1);
  broken = null;
  await minute();
  expect(screen.queryByRole("alert")).toBeNull();
});

test("the teacher says how a lesson went, changes it and deletes it", async () => {
  known.over = [
    { occasion: lesson(1, { parts: [part(1), part(2)] }), remark: null },
    { occasion: lesson(3, { class: 2, first: "2027-01-07" }), remark: null },
  ];
  await show();
  const asked = region("Wie lief es?").getAllByRole("button").map((one) => one.textContent);
  expect(asked).toEqual(["8b Geografie Heute", "10c Mathe Do., 7. Jan."]);
  expect(field()).toBeNull();
  fireEvent.click(button("8b Geografie, Heute"));
  write("Aufgabe 3 fehlt noch.");
  const said = remarkOf(1, "Aufgabe 3 fehlt noch.");
  known = { ...known, over: [{ ...known.over[0], remark: said }, known.over[1]] };
  fireEvent.click(button("Speichern"));
  await vi.waitFor(() => expect(field()).toBeNull());
  expect(calls).toEqual([["write_remark", { remark: said }]]);

  // A sentence that was stored for another half stays there.
  const other = remarkOf(2, "Aufgabe 3 fehlt noch.");
  known = { ...known, over: [{ ...known.over[0], remark: other }, known.over[1]] };
  await minute();
  fireEvent.click(button("8b Geografie, Heute, beantwortet"));
  expect(field()!.value).toBe("Aufgabe 3 fehlt noch.");
  write("Alles fertig.");
  fireEvent.click(button("Speichern"));
  await vi.waitFor(() => expect(field()).toBeNull());
  expect(calls[1]).toEqual(["write_remark", { remark: { ...other, text: "Alles fertig." } }]);
  fireEvent.click(button("8b Geografie, Heute, beantwortet"));
  fireEvent.click(button("Löschen"));
  await vi.waitFor(() => expect(field()).toBeNull());
  expect(calls[2]).toEqual(["delete_remark", { lesson: part(2) }]);
});

test("a sentence stays when the next lesson begins or it cannot be stored", async () => {
  known.over = [{ occasion: lesson(1), remark: null }];
  await show();
  fireEvent.click(button("8b Geografie, Heute"));
  write("Zu wenig Zeit.");
  known = { ...known, over: [] };
  await minute();
  expect(field()!.value).toBe("Zu wenig Zeit.");
  button("8b Geografie, Heute");
  refusal = { kind: "calendarUnavailable" };
  fireEvent.click(button("Speichern"));
  await screen.findByRole("alert");
  expect(field()!.value).toBe("Zu wenig Zeit.");
  refusal = null;
  fireEvent.click(button("Speichern"));
  // Then nothing is left to ask.
  await vi.waitFor(() => expect(screen.queryByRole("region")).toBeNull());
  expect(calls.at(-1)).toEqual(["write_remark", { remark: remarkOf(1, "Zu wenig Zeit.") }]);
});

test("a chat is given to several lessons", async () => {
  const parts = [part(1), part(2)];
  offered = [
    planned(lesson(1, { parts }), { chats: [4] }),
    planned(lesson(3, { state: "cancelled", first: "2027-01-12", last: "2027-01-12" })),
    planned(exam(5)),
  ];
  render(<LessonsOfChat chat={5} />);
  fireEvent.click(button("Stunden zuordnen"));
  const ticks = async () => {
    const ticks = await screen.findAllByRole<HTMLInputElement>("checkbox");
    return ticks.map(({ checked }) => checked);
  };
  // Another chat belongs to the first one.
  expect(await ticks()).toEqual([false, false, false]);
  expect(screen.getAllByRole("listitem").map((row) => row.textContent)).toEqual([
    "Mo., 11. Jan. 2027, 8:00 bis 9:30 Uhr",
    "Di., 12. Jan. 2027, 8:00 bis 9:30 Uhrfällt aus",
    "Mo., 18. Jan. 2027Prüfung: Globus",
  ]);
  offered = [{ ...offered[0], chats: [4, 5] }, ...offered.slice(1)];
  fireEvent.click(screen.getAllByRole("checkbox")[0]);
  await vi.waitFor(async () => expect(await ticks()).toEqual([true, false, false]));
  refusal = { kind: "unknown" };
  fireEvent.click(screen.getAllByRole("checkbox")[2]);
  await screen.findByRole("alert");
  expect(await ticks()).toEqual([true, false, false]);
  refusal = null;
  offered = [{ ...offered[0], chats: [4] }, ...offered.slice(1)];
  fireEvent.click(screen.getAllByRole("checkbox")[0]);
  await vi.waitFor(async () => expect(await ticks()).toEqual([false, false, false]));
  const date = [{ kind: "date", id: 5 }];
  expect(calls).toEqual([
    ["set_prepares", { chat: 5, parts, isWanted: true }],
    ["set_prepares", { chat: 5, parts: date, isWanted: true }],
    ["set_prepares", { chat: 5, parts, isWanted: false }],
  ]);
  fireEvent.click(button("Schließen"));
  expect(screen.queryByRole("dialog")).toBeNull();
});

test("the dialog says why there is nothing to choose", async () => {
  render(<LessonsOfChat chat={5} />);
  fireEvent.click(button("Stunden zuordnen"));
  await screen.findByText(/keine Stunde und keine Prüfung/);
  cleanup();
  broken = { kind: "calendarUnavailable" };
  render(<LessonsOfChat chat={5} />);
  fireEvent.click(button("Stunden zuordnen"));
  await screen.findByRole("alert");
  expect(screen.queryByText(/keine Stunde und keine Prüfung/)).toBeNull();
});
