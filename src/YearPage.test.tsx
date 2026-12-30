import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { useState } from "react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import type {
  CalendarEvent_Serialize as CalendarEvent,
  ChatEntry_Serialize as ChatEntry,
  Occasion_Serialize as Occasion,
  PlannedSequence_Serialize as PlannedSequence,
  Problem,
  SavedYear,
  SchoolYear_Serialize as SchoolYear,
  SequenceDetails,
  YearPlan_Serialize as YearPlan,
} from "./bindings.ts";
import { explain } from "./problems.ts";
import { Unfinished } from "./useUnfinished.ts";
import { YearPage } from "./YearPage.tsx";

const YEAR = "2026-08-01";
const details = (title: string, lessons: number): SequenceDetails => ({
  title,
  lessons,
  section: "",
  note: "",
});
const sequence = (
  title: string,
  lessons: number,
  state: PlannedSequence["state"],
  first: string | null,
  last: string | null,
  rest: Partial<PlannedSequence> = {},
): PlannedSequence => ({
  details: details(title, lessons),
  state,
  had: 0,
  first,
  last,
  missing: 0,
  isEstimate: false,
  ...rest,
});
const exam = (id: number, title: string, day: string): CalendarEvent => ({
  id,
  details: {
    class: 7,
    kind: "exam",
    title,
    first: day,
    last: day,
    begins: null,
    ends: null,
    note: "",
  },
});
const PLAN: YearPlan = {
  year: YEAR,
  number: 5,
  sequences: [
    sequence("Globus", 9, "finished", "2026-09-15", "2026-10-13", { had: 9 }),
    sequence("Klima", 14, "finished", "2026-10-15", "2026-12-08", { had: 14 }),
    sequence("Wüsten", 8, "past", "2026-12-10", "2027-01-12", { had: 8 }),
    sequence("Regenwald", 10, "current", "2027-01-14", "2027-03-02", {
      had: 3,
      details: { ...details("Regenwald", 10), section: "2.3 Tropen, Seite 27", note: "Kapitel 4" },
    }),
    sequence("Städte", 9, "coming", "2027-03-04", "2027-04-29", { isEstimate: true }),
    sequence("Projekt", 16, "coming", null, null, { missing: 16 }),
  ],
  balance: { coming: 41, needed: 32, isEstimate: false },
  rate: null,
  usual: 5,
  counted: 5,
  hasGap: false,
  knownUntil: null,
  first: "2026-09-15",
  last: "2027-07-30",
  untilSummer: true,
  knowsHolidays: true,
  holidays: [
    { name: "Osterferien", only: null, first: "2027-03-22", last: "2027-04-02", isSchool: true },
    {
      name: "Tag der Arbeit",
      only: null,
      first: "2027-05-01",
      last: "2027-05-01",
      isSchool: false,
    },
  ],
  exams: [exam(1, "Schulaufgabe", "2026-12-08"), exam(2, "Netztest", "2027-03-03")],
};
const NEXT: Occasion = {
  parts: [{ kind: "weekly", id: 1, day: "2027-01-28" }],
  class: 7,
  title: null,
  first: "2027-01-28",
  last: "2027-01-28",
  begins: "08:00",
  ends: "08:45",
  room: "",
  state: "held",
  isFinished: false,
};

let known: SchoolYear;
let calls: [string, unknown][];
let refusal: Problem | null;
let saved: SavedYear;
const ways = { onPrepare: vi.fn(), onSequence: vi.fn(), onSettings: vi.fn() };
const onBegun = vi.fn();

beforeEach(() => {
  vi.useFakeTimers({
    toFake: ["Date", "setInterval", "clearInterval"],
    now: new Date(2027, 0, 27, 12),
    shouldAdvanceTime: true,
  });
  known = { plan: PLAN, years: [YEAR, "2027-08-01"], others: [], next: NEXT };
  calls = [];
  refusal = null;
  saved = { kind: "saved", path: "8b/Stoffverteilungsplan 2026-27.docx" };
  mockIPC((command, input) => {
    calls.push([command, input]);
    if (command === "read_year") {
      const { year } = input as { year: string | null };
      const plan = { ...known.plan, year: year ?? YEAR };
      // The next lesson belongs to the present school year.
      return structuredClone({ ...known, plan, next: plan.year === YEAR ? known.next : null });
    }
    if (refusal) return Promise.reject(refusal);
    if (command === "save_year") return saved;
    return command === "begin_chat" ? 1 : null;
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

/** The tab knows the school year. */
function Page(props: Omit<Parameters<typeof YearPage>[0], "classId" | "year" | "onYear">) {
  const [year, setYear] = useState<string | null>(null);
  return <YearPage classId={7} year={year} onYear={setYear} {...props} />;
}
const page = (hasAi: boolean, news: unknown = null, chats: ChatEntry[] | null = null) => (
  <Page
    classNames={new Map([[7, "8b"], [2, "8a"]])}
    chats={chats}
    news={news}
    talk={hasAi
      ? {
        access: { connected: ["chatGpt"], freeGemini: false, own: null },
        wanted: null,
        noticed: { services: ["chatGpt"], onRead: () => {} },
        unsent: { problems: new Map(), tell: () => {}, sending: new Set(), setSending: () => {} },
        onBegun,
      }
      : null}
    {...ways}
  />
);
async function show(plan: Partial<YearPlan> = {}, hasAi = true) {
  known.plan = { ...PLAN, ...plan };
  const shown = render(page(hasAi));
  await screen.findByRole("heading", { name: "Mein Schuljahr" });
  return shown;
}
const called = (command: string) =>
  calls.filter(([name]) => name === command).map(([, input]) => input);
const changes = () => called("change_year").map((input) => (input as { change: unknown }).change);
const button = (name: string | RegExp) => screen.getByRole<HTMLButtonElement>("button", { name });
const has = (name: string | RegExp) => screen.queryByRole("button", { name }) !== null;
const settled = () =>
  vi.waitFor(() => expect(document.querySelector(".year[aria-busy=false]")).toBeTruthy());
/** Clicks, and waits until everything that follows is there. */
async function click(name: string | RegExp) {
  fireEvent.click(button(name));
  await act(() => Promise.resolve());
  await settled();
}
const inRow = (title: string) => within(screen.getByRole("listitem", { name: title }));
const linesOf = (title: string) =>
  [...screen.getByRole("listitem", { name: title }).querySelectorAll("small, .where")]
    .map((line) => line.textContent);
const write = (name: string | RegExp, value: string) =>
  fireEvent.change(screen.getByRole("textbox", { name }), { target: { value } });
const balance = () => document.querySelector(".balance")!;

test("says in one line whether everything fits", async () => {
  const line = async (coming: number, needed: number, isEstimate: boolean, untilSummer = true) => {
    await show({ balance: { coming, needed, isEstimate }, untilSummer });
    const { textContent, className } = balance();
    cleanup();
    return [textContent, className];
  };
  expect(await line(41, 32, false)).toEqual([
    "Alles passt: 9 Stunden bleiben bis zu den Sommerferien frei",
    "balance",
  ]);
  expect(await line(33, 32, true)).toEqual([
    "Alles passt: ungefähr 1 Stunde bleibt bis zu den Sommerferien frei",
    "balance",
  ]);
  expect(await line(32, 32, false)).toEqual([
    "Alles passt: 0 Stunden bleiben bis zu den Sommerferien frei",
    "balance",
  ]);
  expect(await line(29, 32, false, false)).toEqual([
    "3 Stunden zu wenig bis Ende Juli",
    "balance short",
  ]);
  expect((await line(29, 32, true))[0]).toBe(
    "Ungefähr 3 Stunden zu wenig bis zu den Sommerferien",
  );
});

test("every sequence says where it is in the year", async () => {
  await show();
  expect(linesOf("Globus")).toEqual(["fertig", "9 Stunden · 15. Sept. bis 13. Okt."]);
  expect(linesOf("Klima")).toEqual([
    "fertig",
    "14 Stunden · 15. Okt. bis 8. Dez.",
    "Schulaufgabe, Di., 8. Dez.",
  ]);
  expect(linesOf("Wüsten")[0]).toBe("vorbei");
  // The exam comes after its last lesson and before the next sequence.
  expect(linesOf("Regenwald")).toEqual([
    "jetzt",
    "3 von 10 Stunden · 14. Jan. bis 2. März",
    "Lehrplan: 2.3 Tropen, Seite 27",
    "Kapitel 4",
    "Netztest, Mi., 3. März",
  ]);
  expect(linesOf("Städte")).toEqual(["9 Stunden · ungefähr 4. März bis 29. Apr."]);
  expect(linesOf("Projekt")).toEqual([
    "16 Stunden",
    "Für 16 Stunden davon ist in diesem Schuljahr kein Platz.",
  ]);
  const current = screen.getAllByRole("listitem").filter((one) => one.getAttribute("aria-current"));
  expect(current.map((one) => one.getAttribute("aria-label"))).toEqual(["Regenwald"]);
  expect(screen.queryByText(/^Vor diesen/)).toBeNull();
  cleanup();

  // An exam on the day on which a sequence begins belongs only to that one. No exam is only in the band.
  const exams = [
    exam(1, "Vorher", "2026-09-14"),
    exam(2, "Grenze", "2027-03-04"),
    exam(3, "Schluss", "2027-06-01"),
  ];
  await show({ exams });
  screen.getByText("Vor diesen Unterrichtssequenzen: Vorher, Mo., 14. Sept.");
  expect(linesOf("Regenwald").at(-1)).toBe("Kapitel 4");
  expect(linesOf("Städte").slice(1)).toEqual(["Grenze, Do., 4. März", "Schluss, Di., 1. Juni"]);
  cleanup();
  // Without lessons no sequence has a day.
  await show({ exams, sequences: PLAN.sequences.slice(-1) });
  screen.getByText(/: Vorher, .*; Grenze, .*; Schluss, /);
});

test("the band shows the sequences, the holidays, the exams and today at their places", async () => {
  await show();
  const band = document.querySelector<HTMLElement>(".year-band")!;
  const styles = (selector: string) =>
    [...band.querySelectorAll<HTMLElement>(selector)].map(({ title, style }) => {
      const [left, width] = [style.left, style.width].map((one) => Math.round(parseFloat(one)));
      return [title, left, width];
    });
  // 319 days from 15 September to 30 July. A sequence goes up to the next one, and what has no place is not there.
  expect(styles(".band > button")).toEqual([
    ["Globus", 0, 9],
    ["Klima", 9, 18],
    ["Wüsten", 27, 11],
    ["Regenwald", 38, 15],
    ["Städte", 53, 18],
  ]);
  // One free day is no gap.
  expect(styles(".free")).toEqual([["Osterferien", 59, 4]]);
  expect(styles(".exams > span").map(([title, left]) => [title, left])).toEqual([
    ["Schulaufgabe", 26],
    ["Netztest", 53],
  ]);
  expect(styles(".today")[0][1]).toBe(42);
  const numbers = () => [...band.querySelectorAll(".band > b")].map((one) => one.textContent);
  expect(numbers()).toEqual(["1", "2", "3", "4", "5"]);
  // September is too short here for its name.
  const months = [...band.querySelectorAll(".months > span")].map((one) => one.textContent);
  expect([months[0], months.at(-1), months.length]).toEqual(["Okt", "Jul", 10]);
  fireEvent.click(band.querySelector("button[title=Städte]")!);
  expect(ways.onSequence).toHaveBeenCalledWith("Städte");
  cleanup();

  // What is too short has no number, and what lies beside the year is not there.
  const short = sequence("Kurz", 1, "coming", "2027-05-04", "2027-05-07");
  const summer = { ...PLAN.holidays[0], first: "2027-08-02", last: "2027-09-13" };
  const before = { ...summer, first: "2026-08-03", last: "2026-09-14" };
  vi.setSystemTime(new Date(2027, 7, 20, 12));
  await show({ sequences: [...PLAN.sequences.slice(0, 1), short], holidays: [before, summer] });
  const all = (selector: string) => document.querySelectorAll(`.year-band ${selector}`).length;
  expect([all(".band > button"), all(".band > b"), all(".free"), all(".today")])
    .toEqual([2, 1, 0, 0]);
  cleanup();
  vi.setSystemTime(new Date(2026, 7, 20, 12));
  await show();
  expect(all(".today")).toBe(0);
});

test("a click begins a chat about a sequence or its next lesson", async () => {
  await show();
  fireEvent.click(inRow("Städte").getByRole("button", { name: "Städte" }));
  expect(ways.onSequence).toHaveBeenCalledWith("Städte");
  expect(screen.getAllByRole("button", { name: "Nächste Stunde vorbereiten" }).length).toBe(1);
  fireEvent.click(inRow("Regenwald").getByRole("button", { name: "Nächste Stunde vorbereiten" }));
  expect(ways.onPrepare).toHaveBeenCalledWith(NEXT);
  await click("2027/28");
  await vi.waitFor(() =>
    expect(called("read_year").at(-1)).toEqual({ class: 7, year: "2027-08-01" })
  );
  await vi.waitFor(() => expect(button("2027/28").getAttribute("aria-pressed")).toBe("true"));
  expect(has("Nächste Stunde vorbereiten")).toBe(false);
});

test("the teacher changes the order and says what is finished", async () => {
  await show();
  // What is finished stays before the others.
  for (
    const [title, up, down] of [
      ["Klima", false, false],
      ["Wüsten", false, true],
      ["Regenwald", true, true],
      ["Projekt", true, false],
    ] as const
  ) {
    expect([has(`Nach oben: ${title}`), has(`Nach unten: ${title}`)], title).toEqual([up, down]);
  }
  await click("Nach oben: Regenwald");
  await click("Nach unten: Regenwald");
  fireEvent.click(inRow("Regenwald").getByRole("button", { name: "Fertig" }));
  await vi.waitFor(() => expect(changes().length).toBe(3));
  await settled();
  // Only the last one that is finished can be taken back.
  expect(inRow("Globus").queryByRole("button", { name: "Doch nicht fertig" })).toBeNull();
  await click("Doch nicht fertig");
  expect(changes()).toEqual([
    { kind: "move", position: 3, to: 2 },
    { kind: "move", position: 3, to: 4 },
    { kind: "finish", position: 3 },
    { kind: "reopen" },
  ]);
  // Each change names the plan that the teacher saw.
  expect(called("change_year")[0]).toMatchObject({ class: 7, year: YEAR, seen: 5 });
  expect(called("read_year").length).toBeGreaterThan(4);
});

test("a sequence that takes longer gets the lessons that it still needs", async () => {
  await show();
  const row = inRow("Regenwald");
  fireEvent.click(row.getByRole("button", { name: "Dauert länger …" }));
  const field = row.getByRole<HTMLInputElement>("textbox");
  expect(field.value).toBe("8");
  const save = () => row.getByRole<HTMLButtonElement>("button", { name: "Speichern" });
  for (const wrong of ["", "0", "2,5", "201"]) {
    fireEvent.change(field, { target: { value: wrong } });
    expect(save().disabled, wrong).toBe(true);
  }
  fireEvent.change(field, { target: { value: "9" } });
  fireEvent.click(save());
  await vi.waitFor(() => expect(row.queryByRole("textbox")).toBeNull());
  expect(changes()).toEqual([{ kind: "stillNeeds", position: 3, lessons: 9 }]);
  // One that the app has left behind can be finished or go on too.
  const past = inRow("Wüsten");
  fireEvent.click(past.getByRole("button", { name: "Fertig" }));
  await vi.waitFor(() => expect(changes().at(-1)).toEqual({ kind: "finish", position: 2 }));
  await settled();
  fireEvent.click(past.getByRole("button", { name: "Dauert länger …" }));
  expect(past.getByRole<HTMLInputElement>("textbox").value).toBe("1");
});

test("adds a sequence, changes it and deletes it", async () => {
  await show();
  await click("Unterrichtssequenz hinzufügen");
  await click("Speichern");
  expect(screen.getByRole("alert").textContent).toMatch(/worum es/);
  write("Titel", "Europa");
  await click("Speichern");
  expect(screen.getByRole("alert").textContent).toMatch(/Zahl von 1 bis 200/);
  write("Stunden", "6");
  await click("Speichern");
  expect(changes()).toEqual([{ kind: "add", details: details("Europa", 6) }]);
  expect(screen.queryByRole("dialog")).toBeNull();

  await click("Ändern: Regenwald");
  write("Notiz", "Kapitel 5");
  await click("Speichern");
  expect(changes().at(-1)).toEqual({
    kind: "edit",
    position: 3,
    details: { ...PLAN.sequences[3].details, note: "Kapitel 5" },
  });
  await click("Ändern: Projekt");
  await click("Löschen");
  expect(changes().at(-1)).toEqual({ kind: "remove", position: 5 });
});

test("what the teacher has begun does not reach a plan that was changed meanwhile", async () => {
  await show();
  /** The agent puts the last one before all others, and the page shows it. */
  const changePlan = async () => {
    const { number, sequences } = known.plan;
    const moved = [...sequences.slice(-1), ...sequences.slice(0, -1)];
    known.plan = { ...known.plan, number: number! + 1, sequences: moved };
    fireEvent.focus(window);
    const first = () => document.querySelector(".sequences > li")!.getAttribute("aria-label");
    await vi.waitFor(() => expect(first()).toBe(moved[0].details.title));
  };
  await click("Ändern: Regenwald");
  await changePlan();
  await click("Speichern");
  expect(screen.getByRole("alert").textContent).toMatch(/wurde inzwischen geändert/);
  await click("Abbrechen");
  await click("Ändern: Regenwald");
  await changePlan();
  await click("Löschen");
  expect(screen.getByRole("alert").textContent).toMatch(/wurde inzwischen geändert/);
  await click("Abbrechen");
  fireEvent.click(inRow("Regenwald").getByRole("button", { name: "Dauert länger …" }));
  await changePlan();
  expect(screen.queryByRole("textbox")).toBeNull();
  await click("Plan löschen …");
  await changePlan();
  expect(has("Plan löschen")).toBe(false);
  expect(changes()).toEqual([]);
  // A new one comes to the end of any plan.
  await click("Unterrichtssequenz hinzufügen");
  write("Titel", "Europa");
  write("Stunden", "6");
  await changePlan();
  await click("Speichern");
  expect(called("change_year")).toEqual([
    { class: 7, year: YEAR, seen: 10, change: { kind: "add", details: details("Europa", 6) } },
  ]);
});

test("a refusal says why, and the form stays", async () => {
  await show();
  refusal = { kind: "planChanged" };
  await click("Ändern: Regenwald");
  await click("Speichern");
  const dialog = within(screen.getByRole("dialog"));
  expect(dialog.getByRole("alert").textContent).toBe(explain(refusal));
  // Why it cannot be saved gives way to why it cannot be deleted.
  write("Titel", "");
  await click("Speichern");
  expect(dialog.getByRole("alert").textContent).toMatch(/worum es/);
  await click("Löschen");
  expect(dialog.getByRole("alert").textContent).toBe(explain(refusal));
  await click("Abbrechen");
  expect(screen.queryByRole("alert")).toBeNull();
  await click("Nach oben: Regenwald");
  expect(screen.getByRole("alert").textContent).toBe(explain(refusal));
});

test("asks for the number of lessons when the timetable does not say it", async () => {
  await show();
  expect(screen.queryByRole("textbox")).toBeNull();
  cleanup();

  await show({ hasGap: true, knownUntil: "2027-02-28" });
  const field = () => screen.getByRole<HTMLInputElement>("textbox");
  screen.getByText(/ist bis zum 28\. Februar 2027 bekannt/);
  expect(field().value).toBe("2,5");
  expect(has("Speichern")).toBe(false);
  write(/pro Woche/, "2,3");
  await click("Speichern");
  screen.getByText(/^Schreib eine Zahl bis 20/);
  expect(changes()).toEqual([]);
  known.plan = { ...known.plan, rate: 7, usual: 7 };
  write(/pro Woche/, "3,5");
  await click("Speichern");
  expect(changes()).toEqual([{ kind: "rate", rate: 7 }]);
  await click("Wieder aus dem Stundenplan");
  expect(changes().at(-1)).toEqual({ kind: "rate", rate: null });
  cleanup();

  // A timetable that only begins later has a number of its own as well.
  await show({ hasGap: true, knownUntil: null, rate: 7, usual: 7 });
  expect(has("Wieder aus dem Stundenplan")).toBe(true);
  cleanup();
  for (const knownUntil of ["2027-02-28", null]) {
    await show({ hasGap: true, knownUntil, rate: 7, usual: 7, counted: null });
    expect(has("Wieder aus dem Stundenplan")).toBe(false);
    expect(
      screen.queryByText(/^Wo die App keinen Stundenplan dieser Klasse kennt, rechnet/) === null,
    )
      .toBe(knownUntil !== null);
    cleanup();
  }

  // Without a timetable and without a number nothing can be counted.
  await show({ hasGap: true, knownUntil: null, usual: null, rate: null, balance: null });
  screen.getByText(/Wie viele Stunden hat sie pro Woche\?/);
  write(/pro Woche/, "25");
  await click("Speichern");
  screen.getByText(/^Schreib eine Zahl bis 20/);
  expect(document.querySelector(".balance")).toBeNull();
});

test("says when lessons in the holidays are counted too", async () => {
  await show({ knowsHolidays: false });
  screen.getByText(/zählen Stunden in den Ferien mit/);
  await click("Bundesland wählen");
  expect(ways.onSettings).toHaveBeenCalledOnce();
});

test("lessons that drop out change the line, and the plan stays as it is", async () => {
  const { rerender } = await show();
  /** At once, and not only with the next minute. */
  const readsAgain = async (next: ReturnType<typeof page>) => {
    const count = called("read_year").length;
    rerender(next);
    await act(() => Promise.resolve());
    expect(called("read_year").length).toBe(count + 1);
  };
  known.plan = { ...PLAN, balance: { coming: 30, needed: 32, isEstimate: false } };
  await readsAgain(page(true, "other lessons"));
  await vi.waitFor(() => expect(balance().textContent).toMatch(/^2 Stunden zu wenig/));
  expect(changes()).toEqual([]);
  known.plan = { ...known.plan, balance: { coming: 31, needed: 32, isEstimate: false } };
  await act(() => vi.advanceTimersByTimeAsync(60_000));
  await vi.waitFor(() => expect(balance().textContent).toMatch(/^1 Stunde zu wenig/));
  // A chat has stored another plan.
  known.plan = { ...known.plan, balance: { coming: 32, needed: 32, isEstimate: false } };
  await readsAgain(page(true, "other lessons", []));
  await vi.waitFor(() => expect(balance().textContent).toMatch(/^Alles passt/));
});

test("the agent is asked for a plan or another one, but only with an AI", async () => {
  await show();
  screen.getByText(/in jedem Chat ohne Klasse\. Sag ihm dort, .* und er ändert ihn sofort\./);
  await click("Plan überarbeiten lassen");
  await vi.waitFor(() => expect(onBegun).toHaveBeenCalledWith(1));
  expect(called("begin_chat")[0]).toMatchObject({
    class: 7,
    text: "Überarbeite meinen Plan für das Schuljahr 2026/27, damit alles in die Stunden passt.",
  });
  cleanup();
  await show({ sequences: [], number: null, balance: null });
  await click("Mit dem Agenten planen");
  await vi.waitFor(() => expect(called("begin_chat").length).toBe(2));
  expect(called("begin_chat")[1]).toMatchObject({
    text: "Plane mit mir das Schuljahr 2026/27 für diese Klasse.",
  });
  cleanup();
  await show({}, false);
  expect(has("Plan überarbeiten lassen")).toBe(false);
  cleanup();
  // The agent does not plan a year that is over.
  const over = { first: "2025-09-16", last: "2026-07-31" };
  await show(over);
  expect(has("Plan überarbeiten lassen")).toBe(false);
  cleanup();
  await show({ ...over, sequences: [], balance: null });
  expect(has("Mit dem Agenten planen")).toBe(false);
  cleanup();
  await show({ sequences: [], number: null, balance: null }, false);
  expect(has("Mit dem Agenten planen")).toBe(false);
  expect(has("Selbst anlegen")).toBe(true);
});

test("takes the plan of another class over only with a click", async () => {
  await show({ sequences: [], number: null, balance: null });
  expect(has("Plan einer anderen Klasse übernehmen")).toBe(false);
  cleanup();
  known.others = [2];
  await show({ sequences: [], number: null, balance: null });
  await click("Plan einer anderen Klasse übernehmen");
  expect(changes()).toEqual([]);
  fireEvent.click(await screen.findByText("8a"));
  await vi.waitFor(() => expect(changes()).toEqual([{ kind: "takeOver", class: 2 }]));
  expect(called("change_year")[0]).toMatchObject({ seen: null });
});

test("saves the plan as a Word file and replaces another one only after a question", async () => {
  await show();
  fireEvent.click(button("Als Word-Datei speichern"));
  // The answer belongs to the school year that is open.
  await vi.waitFor(() => expect(button("2027/28").disabled).toBe(true));
  await settled();
  expect(button("2027/28").disabled).toBe(false);
  expect(called("save_year")).toEqual([{ class: 7, year: YEAR, replaces: null }]);
  expect(screen.getByRole("status").textContent).toMatch(/„Stoffverteilungsplan 2026-27\.docx“/);
  await click("Öffnen");
  expect(called("open_file")).toEqual([
    { class: 7, path: "8b/Stoffverteilungsplan 2026-27.docx" },
  ]);

  refusal = { kind: "failed" };
  await click("Als Word-Datei speichern");
  expect(screen.getByRole("alert").textContent).toBe(explain(refusal));
  expect(screen.queryByRole("status")).toBeNull();
  refusal = null;
  saved = { kind: "taken", path: "8b/Stoffverteilungsplan 2026-27.docx", version: "abc" };
  await click("Als Word-Datei speichern");
  expect(screen.queryByRole("status")).toBeNull();
  await click("Behalten");
  expect(called("save_year").length).toBe(3);
  await click("Als Word-Datei speichern");
  saved = { kind: "saved", path: "8b/Stoffverteilungsplan 2026-27.docx" };
  await click("Ersetzen");
  expect(called("save_year").at(-1)).toEqual({ class: 7, year: YEAR, replaces: "abc" });
  screen.getByRole("status");
});

test("deletes the plan only after a question", async () => {
  await show();
  await click("Plan löschen …");
  await click("Behalten");
  expect(changes()).toEqual([]);
  await click("Plan löschen …");
  await click("Plan löschen");
  expect(changes()).toEqual([{ kind: "discard" }]);
});

test("says what would be lost with the page", async () => {
  known.plan = { ...PLAN, hasGap: true };
  const unfinished = new Set<string>();
  render(<Unfinished value={unfinished}>{page(true)}</Unfinished>);
  await screen.findByRole("heading", { name: "Mein Schuljahr" });
  await settled();
  expect(unfinished.size).toBe(0);
  write(/pro Woche/, "4");
  expect(unfinished.size).toBe(1);
  // It does not come along into another school year.
  await click("2027/28");
  await vi.waitFor(() => expect(unfinished.size).toBe(0));
  await click("2026/27");
  fireEvent.click(screen.getAllByRole("button", { name: /^Dauert länger/ })[0]);
  expect(unfinished.size).toBe(1);
  await click("Abbrechen");
  expect(unfinished.size).toBe(0);
  await click("Unterrichtssequenz hinzufügen");
  expect(unfinished.size).toBe(1);
  await click("Abbrechen");
  expect(unfinished.size).toBe(0);
  saved = { kind: "taken", path: "8b/Plan.docx", version: "1" };
  await click("Als Word-Datei speichern");
  await screen.findByRole("button", { name: "Behalten" });
  expect(unfinished.size).toBe(1);
  await click("Behalten");
  expect(unfinished.size).toBe(0);
  // A chat that begins would otherwise come to the front of another page.
  fireEvent.click(button("Plan überarbeiten lassen"));
  expect(unfinished.size).toBe(1);
  await vi.waitFor(() => expect(unfinished.size).toBe(0));
});
