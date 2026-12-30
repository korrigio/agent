import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { useState } from "react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import type {
  CalendarEvent_Serialize as CalendarEvent,
  Class_Serialize as Class,
  EventDetails_Serialize as EventDetails,
  FederalState,
  ListedTodo_Serialize as ListedTodo,
  PlannedSequence_Serialize as PlannedSequence,
  Problem,
  TodoDetails_Serialize as TodoDetails,
  WholeYear_Serialize as KnownYear,
} from "./bindings.ts";
import { useTodos } from "./Todos.tsx";
import { type Hidden, WholeYear } from "./WholeYear.tsx";

const one = (id: number, name: string, kind: Class["kind"] = "class"): Class => ({
  id,
  name,
  kind,
  colour: "blue",
  folders: [],
});
const classes = [one(9, "Schulentwicklung", "area"), one(7, "8b Geografie"), one(2, "10c Mathe")];
const event = (id: number, title: string, rest: Partial<EventDetails> = {}): CalendarEvent => ({
  id,
  details: {
    class: null,
    kind: "other",
    title,
    first: "2027-01-18",
    last: rest.first ?? "2027-01-18",
    begins: null,
    ends: null,
    note: "",
    ...rest,
  },
});
const todo = (id: number, text: string, rest: Partial<TodoDetails> = {}): ListedTodo => ({
  id,
  details: { class: null, text, due: { day: "2027-01-20", lesson: null }, done: null, ...rest },
  place: 1,
  lesson: null,
});
const sequence = (title: string, first: string | null, last: string | null) => ({
  details: { title, lessons: 6, section: "", note: "" },
  state: "coming",
  had: 0,
  first,
  last,
  missing: 0,
  isEstimate: false,
} satisfies PlannedSequence);
const CHRISTMAS = {
  name: "Weihnachtsferien",
  only: null,
  first: "2026-12-24",
  last: "2027-01-08",
  isSchool: true,
};
const yearOf = (year: string, rest: Partial<KnownYear> = {}): KnownYear => ({
  year,
  last: `${Number(year.slice(0, 4)) + 1}-07-31`,
  holidays: [],
  knowsHolidays: true,
  plans: [],
  ...rest,
});

let calls: unknown[];
let years: Record<string, KnownYear>;
let events: CalendarEvent[];
let todos: ListedTodo[];
let refusal: Problem | null;
/** The answers, if the test lets them go. */
let waiting: (() => void)[] | null;
const ways = { onEvent: vi.fn(), onEnter: vi.fn(), onYear: vi.fn(), onHide: vi.fn() };

beforeEach(() => {
  vi.useFakeTimers({ toFake: ["Date"], now: new Date(2027, 0, 13, 12) });
  calls = [];
  years = { present: yearOf("2026-08-01") };
  [events, todos, refusal, waiting] = [[], [], null, null];
  mockIPC((command, input) => {
    if (command === "read_todos") return { today: "2027-01-13", all: todos };
    if (command !== "read_whole_year") return null;
    calls.push(input);
    if (refusal) return Promise.reject(refusal);
    const { year } = input as { year: string | null };
    const answer = years[year ?? "present"] ?? yearOf(year!);
    return waiting ? new Promise((go) => waiting!.push(() => go(answer))) : answer;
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

function Page({ state = "BY", begin = [], only = classes }: {
  state?: FederalState | null;
  begin?: Hidden;
  only?: Class[];
}) {
  const [hidden, setHidden] = useState(begin);
  return (
    <WholeYear
      classes={only}
      state={state}
      events={events}
      todos={useTodos(null)}
      news={null}
      hidden={hidden}
      {...ways}
      onHide={(next) => {
        ways.onHide(next);
        setHidden(next);
      }}
    />
  );
}
async function show(props: Parameters<typeof Page>[0] = {}) {
  const shown = render(<Page {...props} />);
  await screen.findByRole("heading", { name: /^Schuljahr/ });
  return shown;
}
const button = (name: string | RegExp) => screen.getByRole<HTMLButtonElement>("button", { name });
/** The part in words, one box for each row. */
const boxes = () => [...document.querySelectorAll<HTMLDetailsElement>(".year-words details")];
const names = () => boxes().map((box) => box.querySelector("strong")!.textContent);
const box = (name: string) => boxes()[names().indexOf(name)];
const lines = (name: string) => within(box(name)).queryAllByRole("listitem", { hidden: true });
const words = (name: string) => lines(name).map((line) => line.textContent);
/** The picture of a row. */
const band = (name: string) =>
  button(`Ausblenden: ${name}`).closest(".year-row")!.querySelector<HTMLElement>(".band")!;
const titles = (name: string) =>
  [...band(name).querySelectorAll("[title]")].map((part) => part.getAttribute("title"));

test("has a row for the school, each class and each area, with everything that belongs to it", async () => {
  years.present = yearOf("2026-08-01", {
    holidays: [CHRISTMAS],
    plans: [{
      class: 7,
      sequences: [
        { ...sequence("Klima", "2026-09-15", "2026-12-15"), state: "finished" },
        { ...sequence("Globus", "2027-01-11", "2027-02-01"), state: "current" },
        sequence("Erdbeben", "2027-02-08", "2027-03-01"),
      ],
    }],
  });
  events = [
    event(1, "Konferenz", { begins: "14:00" }),
    event(2, "Schulaufgabe", { class: 7, kind: "exam", first: "2027-02-01" }),
    event(3, "Schulkonzept", { class: 9, first: "2027-05-03" }),
  ];
  todos = [
    todo(1, "Antrag abgeben", { class: 9 }),
    todo(2, "Schlüssel holen"),
    todo(3, "Ohne Tag", { due: null }),
    todo(4, "Schon erledigt", { done: "2027-01-12" }),
    todo(5, "Im Jahr danach", { due: { day: "2027-08-01", lesson: null } }),
    todo(6, "Im Jahr davor", { due: { day: "2026-07-31", lesson: null } }),
    todo(7, "Kopieren", { class: 2, due: { day: "2027-01-13", lesson: null } }),
  ];
  await show();
  await screen.findByText("Schlüssel holen");
  expect(names()).toEqual(["Schule", "8b Geografie", "10c Mathe", "Schulentwicklung"]);
  expect(words("Schule")).toEqual([
    "Weihnachtsferien24. Dez. bis 8. Jan.",
    "KonferenzMo., 18. Jan. 2027, 14:00 Uhr",
    "Schlüssel holenMi., 20. Jan.",
  ]);
  expect(words("8b Geografie")).toEqual([
    "Klima15. Sept. bis 15. Dez.",
    "Globus11. Jan. bis 1. Feb., jetzt",
    "SchulaufgabeMo., 1. Feb. 2027",
    "Erdbeben8. Feb. bis 1. März",
  ]);
  expect(words("Schulentwicklung")).toEqual([
    "Antrag abgebenMi., 20. Jan.",
    "SchulkonzeptMo., 3. Mai 2027",
  ]);
  // The first line of each says where the teacher is.
  expect(box("8b Geografie").querySelector("summary")!.textContent)
    .toBe("8b GeografieJetzt: Globus · Als Nächstes: Schulaufgabe, Mo., 1. Feb. 2027");

  expect(box("10c Mathe").querySelector("summary")!.textContent).toBe("10c MatheJetzt: Kopieren");
  // The app decides which school year is shown at first.
  expect(calls[0]).toEqual({ state: "BY", year: null });

  // The picture shows the same, and the holidays are in every row.
  expect(titles("8b Geografie")).toEqual([
    "Klima, 15. Sept. bis 15. Dez.",
    "Globus, 11. Jan. bis 1. Feb.",
    "Erdbeben, 8. Feb. bis 1. März",
    "Weihnachtsferien, 24. Dez. bis 8. Jan.",
    "Schulaufgabe, Mo., 1. Feb. 2027",
  ]);
  expect(titles("Schulentwicklung")).toEqual([
    "Weihnachtsferien, 24. Dez. bis 8. Jan.",
    "Schulkonzept, Mo., 3. Mai 2027",
    "Antrag abgeben, Mi., 20. Jan.",
  ]);
  const left = (selector: string) =>
    parseFloat(band("8b Geografie").querySelector<HTMLElement>(selector)!.style.left);
  expect(left(".today")).toBeCloseTo(165 / 365 * 100, 3);
  expect(left(".exam")).toBeCloseTo(184 / 365 * 100, 3);
  // The first sequence goes on until the second one begins.
  const width = band("8b Geografie").querySelector<HTMLElement>(".sequence")!.style.width;
  expect(parseFloat(width)).toBeCloseTo(118 / 365 * 100, 3);
});

test("a click leads to the details, from the picture and from the words", async () => {
  years.present = yearOf("2026-08-01", {
    plans: [{ class: 7, sequences: [sequence("Globus", "2027-01-11", "2027-02-01")] }],
  });
  events = [event(2, "Schulaufgabe", { class: 7, kind: "exam" })];
  await show();
  const click = (part: Element | null | undefined) => fireEvent.click(part!);
  const inWords = (name: string, text: string) =>
    lines(name).find((line) => line.textContent!.includes(text))!.querySelector("button");
  click(band("8b Geografie").querySelector(".exam"));
  click(inWords("8b Geografie", "Schulaufgabe"));
  expect(ways.onEvent.mock.calls).toEqual([[events[0]], [events[0]]]);
  click(band("8b Geografie").querySelector(".sequence"));
  click(within(box("8b Geografie")).getByRole("button", { name: "Plan öffnen", hidden: true }));
  // A class without a plan leads to where one is made.
  click(within(band("10c Mathe")).getByText("Noch kein Plan"));
  click(within(box("10c Mathe")).getByRole("button", { name: "Plan anlegen", hidden: true }));
  expect(ways.onYear.mock.calls).toEqual([7, 7, 2, 2].map((id) => [id, "2026-08-01"]));
  click(button("Neuer Termin"));
  expect(ways.onEnter).toHaveBeenCalledOnce();
});

test("rows can be hidden and come back", async () => {
  // A class that is not there any more changes nothing.
  await show({ begin: [2, 99] });
  expect(names()).toEqual(["Schule", "8b Geografie", "Schulentwicklung"]);
  fireEvent.click(button("Ausblenden: Schule"));
  expect(ways.onHide).toHaveBeenLastCalledWith([2, 99, null]);
  expect(names()).toEqual(["8b Geografie", "Schulentwicklung"]);
  const away = within(screen.getByRole("group", { name: "Ausgeblendet" }));
  expect(away.getAllByRole("button").map((one) => one.textContent)).toEqual([
    "Schule",
    "10c Mathe",
  ]);
  fireEvent.click(button("Wieder einblenden: 10c Mathe"));
  expect(ways.onHide).toHaveBeenLastCalledWith([99, null]);
  for (const name of names()) fireEvent.click(button(`Ausblenden: ${name}`));
  expect(names()).toEqual([]);
  expect(screen.queryByRole("heading", { name: "Das Schuljahr in Worten" })).toBeNull();
  fireEvent.click(button("Wieder einblenden: Schule"));
  expect(names()).toEqual(["Schule"]);
});

test("without a timetable, a plan and holidays every row is still there", async () => {
  years.present = yearOf("2026-08-01", {
    knowsHolidays: false,
    plans: [{ class: 7, sequences: [sequence("Klima", null, null)] }],
  });
  const shown = await show();
  expect(names().length).toBe(4);
  expect(words("8b Geografie")).toEqual(["KlimaZeitraum nicht bekannt"]);
  // It has a plan, so the picture does not say that there is none.
  expect(band("8b Geografie").textContent).toBe("");
  expect(within(box("10c Mathe")).getByText(/noch nichts/)).toBeTruthy();
  expect(screen.getByText(/nicht alle Ferien bekannt/)).toBeTruthy();
  shown.unmount();
  // The page asks for the state already.
  await show({ state: null, only: [] });
  expect(names()).toEqual(["Schule"]);
  expect(screen.queryByText(/nicht alle Ferien bekannt/)).toBeNull();
});

test("goes over the turn of the school year and back", async () => {
  events = [
    event(1, "Fahrt", { first: "2027-07-30", last: "2027-08-02" }),
    event(2, "Erster Schultag", { first: "2027-08-01" }),
    event(3, "Letzter Tag", { first: "2027-07-31" }),
  ];
  await show();
  expect(screen.getByRole("heading", { name: "Schuljahr 2026/27" })).toBeTruthy();
  expect(titles("Schule").map((title) => title!.split(",")[0])).toEqual(["Fahrt", "Letzter Tag"]);
  waiting = [];
  fireEvent.click(button("Schuljahr danach"));
  // What belongs to the old year does not stand under the new one.
  expect(screen.getByRole("heading", { name: "Schuljahr 2027/28" })).toBeTruthy();
  expect(names()).toEqual([]);
  await waitFor(() => expect(waiting!.length).toBeGreaterThan(0));
  waiting.forEach((go) => go());
  waiting = null;
  await waitFor(() => expect(names().length).toBe(4));
  expect(calls.at(-1)).toEqual({ state: "BY", year: "2027-08-01" });
  expect(titles("Schule").map((title) => title!.split(",")[0]))
    .toEqual(["Fahrt", "Erster Schultag"]);
  // Today is in another year.
  expect(document.querySelector(".today")).toBeNull();
  expect(box("Schule").querySelector("summary")!.textContent).toBe("Schule");
  fireEvent.click(button("Heute"));
  await waitFor(() => expect(names().length).toBe(4));
  expect(screen.getByRole("heading", { name: "Schuljahr 2026/27" })).toBeTruthy();
});

test("says why it cannot be read", async () => {
  refusal = { kind: "calendarUnavailable" };
  render(<Page />);
  expect((await screen.findByRole("alert")).textContent).toContain("Kalender");
});
