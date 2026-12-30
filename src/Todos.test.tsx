import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import type {
  Class_Serialize as Class,
  Due_Serialize as Due,
  LessonOfTodo,
  ListedTodo_Serialize as ListedTodo,
  Occasion_Serialize as Occasion,
  Problem,
  TodoDetails_Serialize as TodoDetails,
} from "./bindings.ts";
import { TodoStep } from "./EventStep.tsx";
import type { NamesInChat } from "./Items.tsx";
import { TodosOfStart } from "./Todos.tsx";

const TODAY = "2027-01-13";
const classes: Class[] = [
  { id: 7, name: "8b Geografie", kind: "class", colour: "blue", folders: [] },
  { id: 2, name: "10c Mathe", kind: "class", colour: "orange", folders: [] },
  { id: 9, name: "Oberstufe", kind: "area", colour: "green", folders: [] },
];
const onDay = (day: string): Due => ({ day, lesson: null });
const inLesson = (day: string, id = 4): Due => ({ day, lesson: { kind: "program", id } });
const details = (text: string, rest: Partial<TodoDetails> = {}): TodoDetails => ({
  class: 7,
  text,
  due: null,
  done: null,
  ...rest,
});
const todo = (
  id: number,
  text: string,
  rest: Partial<TodoDetails> = {},
  lesson: LessonOfTodo | null = null,
): ListedTodo => ({ id, place: id, details: details(text, rest), lesson });
const lesson = (id: number, day: string): Occasion => ({
  parts: [{ kind: "program", id }, { kind: "program", id: id + 100 }],
  class: 7,
  title: null,
  first: day,
  last: day,
  begins: "08:00",
  ends: "09:30",
  room: "",
  state: "held",
  isFinished: false,
});

let all: ListedTodo[];
let lessons: Occasion[];
let refusals: Record<string, Problem>;
let answers: Record<string, unknown>;
let calls: [string, unknown][];
const onAbout = vi.fn();

beforeEach(() => {
  [all, lessons, refusals, answers, calls] = [[], [], {}, {}, []];
  mockIPC((command, input) => {
    calls.push([command, input]);
    if (command in refusals) return Promise.reject(refusals[command]);
    if (command === "read_todos") return structuredClone({ today: TODAY, all });
    if (command === "read_lessons_ahead") return lessons;
    return answers[command] ?? null;
  });
  vi.spyOn(console, "error").mockImplementation(() => {});
});
afterEach(() => {
  cleanup();
  clearMocks();
  vi.restoreAllMocks();
  vi.clearAllMocks();
});

const called = (command: string) =>
  calls.filter(([name]) => name === command).map(([, input]) => input);
const page = (only: Class[] = classes, news: unknown = null) => (
  <TodosOfStart classes={only} chats={null} news={news} onAbout={onAbout} />
);
async function show(only?: Class[]) {
  const shown = render(page(only));
  await screen.findByRole("button", { name: "Eintragen" });
  return shown;
}
const button = (name: string | RegExp) => screen.getByRole<HTMLButtonElement>("button", { name });
const click = (name: string | RegExp) => fireEvent.click(button(name));
/** The groups with what stands in them. */
const groups = () =>
  screen.getAllByRole("region").slice(1).map((group) => [
    group.getAttribute("aria-label"),
    ...within(group).getAllByRole("checkbox").map((one) =>
      one.getAttribute("aria-label")!.replace("Erledigt: ", "")
    ),
  ]);
const type = (text: string) =>
  fireEvent.change(screen.getByRole("textbox", { name: "In einer Zeile" }), {
    target: { value: text },
  });
const choose = (menu: RegExp, option: string) => {
  fireEvent.click(screen.getByRole("combobox", { name: menu }));
  fireEvent.click(screen.getByRole("option", { name: option }));
};
const written = () => called("write_todo").at(-1);

test("shows what is urgent and folds the rest away", async () => {
  all = [
    todo(1, "Gestern", { due: onDay("2027-01-12") }),
    todo(2, "Heute", { due: onDay(TODAY) }),
    todo(3, "Morgen", { due: onDay("2027-01-14") }),
    todo(4, "In einer Woche", { due: onDay("2027-01-20") }),
    todo(5, "In acht Tagen", { due: onDay("2027-01-21") }),
    todo(6, "Irgendwann"),
    todo(7, "Eben abgehakt", { due: onDay("2027-01-11"), done: TODAY }),
    todo(8, "Gestern abgehakt", { due: onDay(TODAY), done: "2027-01-12" }),
  ];
  await show();
  const near = [
    ["Überfällig", "Gestern", "Eben abgehakt"],
    ["Heute", "Heute"],
    ["Nächste Tage", "Morgen", "In einer Woche"],
  ];
  expect(groups()).toEqual(near);
  click("3 weitere Einträge anzeigen");
  expect(groups()).toEqual([
    ...near,
    ["Später", "In acht Tagen"],
    ["Ohne Tag", "Irgendwann"],
    ["Erledigt", "Gestern abgehakt"],
  ]);
  click("Weniger anzeigen");
  expect(groups()).toEqual(near);
});

test("says for what it is and what has become of its lesson", async () => {
  all = [
    todo(1, "Kopieren", { due: inLesson("2027-01-14") }, "takesPlace"),
    todo(2, "Karten", { due: inLesson("2027-01-14") }, "cancelled"),
    todo(3, "Globus", { due: inLesson("2027-01-14") }, "gone"),
    todo(4, "Atlas", { due: inLesson("2027-01-14"), done: TODAY }, "cancelled"),
    todo(5, "Formular", { class: null, due: onDay(TODAY) }),
  ];
  await show();
  const text = (name: string) => button(`Ändern: ${name}`).textContent;
  expect(text("Kopieren")).toBe("Kopieren8b Geografie, Do., 14. Jan., mit der Stunde");
  expect(text("Karten")).toBe("Karten8b Geografie, Do., 14. Jan., Stunde fällt aus");
  expect(text("Globus")).toContain("Stunde nicht mehr im Stundenplan");
  expect(text("Atlas")).not.toContain("fällt aus");
  expect(text("Formular")).toBe("Formular");
});

test("a tick is stored and taken back", async () => {
  all = [todo(1, "Kopieren", { due: onDay(TODAY) })];
  await show();
  const box = () => screen.getByRole<HTMLInputElement>("checkbox", { name: "Erledigt: Kopieren" });
  const kopieren = details("Kopieren", { due: onDay(TODAY) });
  all = [todo(2, "Kopieren", { due: onDay(TODAY), done: TODAY })];
  fireEvent.click(box());
  await waitFor(() => expect(box().checked).toBe(true));
  expect(written()).toEqual({ replaces: 1, details: { ...kopieren, done: TODAY } });
  expect(screen.queryByRole("button", { name: /^Chat beginnen/ })).toBeNull();
  await waitFor(() => expect(box().disabled).toBe(false));
  fireEvent.click(box());
  await waitFor(() => expect(called("write_todo").length).toBe(2));
  expect(written()).toEqual({ replaces: 2, details: kopieren });
});

test("enters something new, and shows it although it has no day", async () => {
  await show([classes[0]]);
  click("Eintragen");
  click("Speichern");
  screen.getByText("Schreib, was zu erledigen ist.");
  type("Raum buchen");
  all = [todo(1, "Raum buchen")];
  click("Speichern");
  await screen.findByRole("button", { name: "Ändern: Raum buchen" });
  expect(written()).toEqual({ replaces: null, details: details("Raum buchen") });
  expect(screen.queryByRole("dialog")).toBeNull();
});

test("a day has to be one", async () => {
  await show();
  click("Eintragen");
  type("Raum buchen");
  fireEvent.click(screen.getByRole("radio", { name: "An einem Tag" }));
  const day = screen.getByLabelText<HTMLInputElement>("Tag");
  expect(day.value).toBe(TODAY);
  fireEvent.change(day, { target: { value: "" } });
  click("Speichern");
  screen.getByText("Wähle den Tag.");
  expect(called("write_todo")).toEqual([]);
  fireEvent.change(day, { target: { value: "2027-01-15" } });
  click("Speichern");
  await waitFor(() =>
    expect(written()).toEqual({
      replaces: null,
      details: details("Raum buchen", { class: null, due: onDay("2027-01-15") }),
    })
  );
});

test("the day comes back after another choice", async () => {
  all = [todo(1, "Kopieren", { due: onDay("2027-01-15") })];
  await show();
  click("Ändern: Kopieren");
  const until = (name: string) => fireEvent.click(screen.getByRole("radio", { name }));
  for (const other of ["Zu einer Stunde", "Kein Tag"]) {
    until(other);
    until("An einem Tag");
    expect(screen.getByLabelText<HTMLInputElement>("Tag").value).toBe("2027-01-15");
  }
});

test("belongs to a lesson of its class, and only a class has lessons", async () => {
  lessons = [lesson(4, "2027-01-14"), lesson(5, "2027-01-21")];
  await show();
  click("Eintragen");
  type("Kopieren");
  const forLesson = () => screen.queryByRole("radio", { name: "Zu einer Stunde" });
  expect(forLesson()).toBeNull();
  choose(/^Klasse oder Bereich/, "Oberstufe");
  expect(forLesson()).toBeNull();
  choose(/^Klasse oder Bereich/, "8b Geografie");
  fireEvent.click(forLesson()!);
  click("Speichern");
  screen.getByText("Wähle die Stunde.");
  await waitFor(() => expect(called("read_lessons_ahead")).toEqual([{ class: 7 }]));
  await screen.findByRole("combobox", { name: /^Stunde/ });
  choose(/^Stunde/, "Do., 21. Jan. 2027, 8:00 bis 9:30 Uhr");
  click("Speichern");
  await waitFor(() =>
    expect(written()).toEqual({
      replaces: null,
      details: details("Kopieren", { due: inLesson("2027-01-21", 5) }),
    })
  );
});

test("keeps a lesson that is gone, and not the one of another class", async () => {
  // The second half of a double lesson is chosen, and the other lesson is not in the timetable any more.
  lessons = [lesson(4, "2027-01-14")];
  all = [
    todo(1, "Kopieren", { due: inLesson("2027-01-14", 104) }, "takesPlace"),
    todo(2, "Globus", { due: inLesson("2027-01-15", 6) }, "gone"),
  ];
  await show();
  const chosen = async () => (await screen.findByRole("combobox", { name: /^Stunde/ })).textContent;
  click("Ändern: Kopieren");
  await waitFor(async () => expect(await chosen()).toBe("Do., 14. Jan. 2027, 8:00 bis 9:30 Uhr"));
  click("Abbrechen");
  click("Ändern: Globus");
  expect(await chosen()).toBe("Fr., 15. Jan. 2027");
  type("Großer Globus");
  click("Speichern");
  await waitFor(() =>
    expect(written()).toEqual({
      replaces: 2,
      details: details("Großer Globus", { due: inLesson("2027-01-15", 6) }),
    })
  );
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  click("Ändern: Globus");
  choose(/^Klasse oder Bereich/, "10c Mathe");
  click("Speichern");
  await waitFor(() =>
    expect(written()).toEqual({
      replaces: 2,
      details: details("Globus", { class: 2, due: onDay("2027-01-15") }),
    })
  );
});

test("is deleted after a question, and leads to a chat", async () => {
  all = [todo(1, "Kopieren", { due: onDay(TODAY) })];
  await show();
  click("Chat beginnen: Kopieren");
  expect(onAbout).toHaveBeenLastCalledWith(all[0].details);
  click("Ändern: Kopieren");
  click("Chat dazu beginnen");
  expect(onAbout).toHaveBeenCalledTimes(2);
  expect(screen.queryByRole("dialog")).toBeNull();
  click("Ändern: Kopieren");
  click("Löschen …");
  expect(called("delete_todo")).toEqual([]);
  all = [];
  click("Löschen");
  await waitFor(() => expect(called("delete_todo")).toEqual([{ todo: 1 }]));
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
});

test("says why something was not stored", async () => {
  all = [todo(1, "Kopieren", { due: onDay(TODAY) })];
  refusals.write_todo = { kind: "todoChanged" };
  await show();
  fireEvent.click(screen.getByRole("checkbox"));
  await screen.findByText(/Dieser Eintrag wurde inzwischen geändert oder gelöscht/);
  refusals.write_todo = { kind: "todoInvalid" };
  click("Ändern: Kopieren");
  expect(screen.queryByText(/Dieser Eintrag wurde/)).toBeNull();
  click("Speichern");
  await within(screen.getByRole("dialog")).findByText(/höchstens 200 Zeichen/);
});

test("a list that cannot be read does not look like an empty one", async () => {
  refusals.read_todos = { kind: "calendarUnavailable" };
  const { rerender } = render(page());
  await screen.findByText("Diese Liste lässt sich gerade nicht lesen.");
  expect(screen.queryByRole("button", { name: "Eintragen" })).toBeNull();
  // What only this list has, stands nowhere else.
  refusals.read_todos = { kind: "noSpace" };
  rerender(page(classes, "Voll"));
  await waitFor(() => expect(screen.getByRole("alert").textContent).toMatch(/Platz/));
  refusals = {};
  rerender(page(classes, "Neues"));
  await screen.findByRole("button", { name: "Eintragen" });
  expect(screen.queryByText(/nicht lesen/)).toBeNull();
});

const UNDO = "Rückgängig machen";
const step = (before: ListedTodo[], after: ListedTodo[], names: NamesInChat = null) => {
  const ways = { kind: "todoChange" as const, change: 3, before, after, names };
  return render(<TodoStep {...ways} />).container;
};

test("the chat says in one line what the agent has done", () => {
  const open = todo(1, "Kopieren", { due: onDay("2027-01-18") });
  const done = { ...open, id: 2, details: { ...open.details, done: TODAY } };
  const other = { ...open, id: 3, details: { ...open.details, text: "Drucken" } };
  const name = "„Kopieren“, bis Mo., 18. Jan. 2027";
  expect(step([], [open]).textContent).toContain(`Zu erledigen. Eingetragen: ${name}`);
  expect(step([open], [done]).textContent).toContain(`Abgehakt: ${name}`);
  expect(step([done], [open]).textContent).toContain(`Wieder offen: ${name}`);
  expect(step([open], []).textContent).toContain(`Gelöscht: ${name}`);
  expect(step([open], [other]).textContent)
    .toContain(`Geändert: „Drucken“, bis Mo., 18. Jan. 2027 (vorher: ${name})`);
});

test("in a chat without a class it says to what it belongs", () => {
  const names = new Map([[7, "8b Geografie"]]);
  const open = todo(1, "Kopieren", { due: onDay("2027-01-18") });
  expect(step([], [open], names).textContent)
    .toContain("Eingetragen: „Kopieren“ für 8b Geografie, bis Mo., 18. Jan. 2027");
});

test("several steps are one change and are taken back together", async () => {
  answers = { can_undo_todos: true, undo_todos: true };
  const changed = { ...todo(5, "Zwei neu"), place: 2 };
  // The new one stands before the changed one, as the agent has named them.
  step([todo(2, "Zwei")], [todo(4, "Drei"), changed]);
  expect(screen.getAllByRole("listitem").map((one) => one.textContent)).toEqual([
    "Geändert: „Zwei neu“ (vorher: „Zwei“)",
    "Eingetragen: „Drei“",
  ]);
  fireEvent.click(await screen.findByRole("button", { name: UNDO }));
  await screen.findByText("Rückgängig gemacht.");
  expect(called("undo_todos")).toEqual([{ change: 3 }]);
  cleanup();
  answers = { can_undo_todos: false };
  step([], [todo(4, "Drei")]);
  await screen.findByText("In deiner Liste steht das inzwischen anders.");
});
