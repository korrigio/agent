import type { Channel } from "@tauri-apps/api/core";
import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import type {
  AiProblem,
  ClassCurricula_Serialize as ClassCurricula,
  Curriculum_Serialize as Curriculum,
  CurriculumProblem,
  Drag,
  FederalState,
  Problem,
} from "./bindings.ts";
import { CurriculumPage, NewSchoolYear } from "./CurriculumPage.tsx";
import { explain, explainAi } from "./problems.ts";
import { Unfinished } from "./useUnfinished.ts";

const physics: Curriculum = {
  id: 3,
  title: "Fachlehrplan Physik",
  subject: "Physik",
  state: "BY",
  school: "Gymnasium",
  added: "2026-12-26",
  hasText: true,
  address: null,
  classes: [7, 8],
};
const scan: Curriculum = {
  ...physics,
  id: 5,
  title: "Alter Lehrplan",
  subject: "",
  state: null,
  school: "",
  hasText: false,
  classes: [],
};
const EMPTY: ClassCurricula = {
  school: "",
  year: null,
  subject: null,
  lower: null,
  upper: null,
  all: [],
  isDue: false,
  lowerSearch: "byHand",
  upperSearch: "byHand",
};

let known: ClassCurricula;
let calls: [string, unknown][];
/** What becomes of the file that the teacher adds. */
let added: number | null | Promise<number | null>;
let refusal: Problem | CurriculumProblem | AiProblem | null;
/** The page itself cannot be read. */
let isUnreadable: boolean;
let reads: number;
let scrolledTo: (string | null)[];
let drag: (step: Drag) => void;

beforeEach(() => {
  // jsdom has no layout to scroll in.
  scrolledTo = [];
  Element.prototype.scrollIntoView = function () {
    scrolledTo.push(this.textContent);
    return Promise.resolve();
  };
  known = { ...EMPTY, year: 8, subject: "Physik", lower: 3, all: [physics, scan] };
  calls = [];
  added = null;
  refusal = null;
  isUnreadable = false;
  reads = 0;
  mockIPC((command, input) => {
    if (command === "watch_drops") {
      const { drag: channel } = input as { drag: Channel<Drag> };
      drag = (step) => channel.onmessage(step);
      return null;
    }
    if (command === "read_curricula") {
      reads += 1;
      return isUnreadable ? Promise.reject({ kind: "historyUnavailable" }) : structuredClone(known);
    }
    calls.push([command, input]);
    if (refusal) return Promise.reject(refusal);
    return command === "add_curriculum" ? added : null;
  });
  vi.spyOn(console, "error").mockImplementation(() => {});
});

afterEach(() => {
  cleanup();
  clearMocks();
  vi.restoreAllMocks();
});

const button = (name: string) => screen.getByRole<HTMLButtonElement>("button", { name });
const part = (name: string) => within(screen.getByRole("region", { name }));
const field = (name: string) => screen.getByRole<HTMLInputElement>("textbox", { name });
/** So many commands were sent, and the page is ready for the next one. */
const settled = async (count: number) =>
  await vi.waitFor(() => {
    expect(calls.length).toBe(count);
    expect(document.querySelector(".curriculum")!.getAttribute("aria-busy")).toBe("false");
  });

async function show(state: FederalState | null = "BY") {
  const onSettings = vi.fn();
  render(
    <CurriculumPage
      classId={7}
      classNames={new Map([[7, "8a"], [8, "8b"]])}
      state={state}
      onSettings={onSettings}
    />,
  );
  await screen.findByRole("heading", { name: "Lehrplan" });
  return onSettings;
}

async function choose(menu: RegExp, option: string) {
  fireEvent.click(screen.getByRole("combobox", { name: menu }));
  fireEvent.click(await screen.findByRole("option", { name: option }));
}

test("shows what counts for the class and everything that the app has", async () => {
  await show();
  expect(part("In dieser Klasse gilt").getByRole("listitem").textContent).toBe(
    "Fachlehrplan PhysikBayern, Gymnasium, Physik, hinzugefügt am 26. Dezember 2026" +
      "Gilt auch in: 8bHerausnehmen",
  );
  // The one that counts does not stand among the others a second time.
  expect(part("Weitere Lehrpläne in der App").getByRole("listitem").textContent).toMatch(
    /^Alter Lehrplanhinzugefügt am .*Gilt in keiner Klasse.*Seiten sind nur Bilder.*verwenden$/,
  );
  expect(screen.queryByRole("status")).toBeNull();
});

test("the teacher says what kind of class it is, and can take it back", async () => {
  await show();
  known.school = "Mittelschule";
  await choose(/^Schulart/, "Mittelschule");
  await settled(1);
  await screen.findByRole("combobox", { name: "Schulart: Mittelschule" });
  fireEvent.click(screen.getByRole("combobox", { name: /^Schulart/ }));
  expect(screen.getAllByRole("option", { name: "Mittelschule" }).length).toBe(1);
  fireEvent.click(screen.getByRole("combobox", { name: /^Schulart/ }));
  await choose(/^Jahrgangsstufe/, "9. Klasse");
  await settled(2);
  await choose(/^Jahrgangsstufe/, "Keine Angabe");
  await settled(3);
  expect(screen.queryByRole("button", { name: "Speichern" })).toBeNull();
  fireEvent.change(field("Fach"), { target: { value: "" } });
  known.subject = null;
  fireEvent.click(button("Speichern"));
  await vi.waitFor(() => expect(screen.queryByRole("button", { name: "Speichern" })).toBeNull());
  await settled(4);
  expect(calls).toEqual([
    ["describe_class", { class: 7, school: "Mittelschule", year: 8 }],
    ["describe_class", { class: 7, school: "Mittelschule", year: 9 }],
    ["describe_class", { class: 7, school: "Mittelschule", year: null }],
    ["set_subject", { class: 7, name: "" }],
  ]);
});

test("offers the types of schools of the state, and the one that was chosen in another state", async () => {
  known.school = "Stadtteilschule";
  await show("SL");
  fireEvent.click(screen.getByRole("combobox", { name: "Schulart: Stadtteilschule" }));
  expect(screen.getAllByRole("option").map((option) => option.textContent)).toEqual([
    "Keine Angabe",
    "Förderschule",
    "Gemeinschaftsschule",
    "Gymnasium",
    "Stadtteilschule",
  ]);
});

test("without a state it offers the types of all states, each once and in order", async () => {
  await show(null);
  fireEvent.click(screen.getByRole("combobox", { name: /^Schulart/ }));
  const [, ...names] = screen.getAllByRole("option").map((option) => option.textContent!);
  expect(names).toEqual([...new Set(names)].sort((a, b) => a.localeCompare(b, "de")));
  expect(names).toContain("Regelschule");
  expect(names).toContain("Stadtteilschule");
});

test("leads to the page of the state, or first to the choice of the state", async () => {
  await show("NW");
  fireEvent.click(button("Seite für Nordrhein-Westfalen öffnen"));
  await settled(1);
  expect(calls).toEqual([["open_page", { page: { curricula: "NW" } }]]);
  refusal = "noBrowser";
  fireEvent.click(button("Seite für Nordrhein-Westfalen öffnen"));
  expect((await screen.findByRole("alert")).textContent).toBe(explainAi("noBrowser"));
  refusal = null;
  cleanup();
  const onSettings = await show(null);
  fireEvent.click(button("Bundesland wählen"));
  fireEvent.click(button("In den Einstellungen wählen"));
  expect(onSettings).toHaveBeenCalledTimes(2);
  // Everything else works without one.
  fireEvent.click(button("Datei auswählen"));
  await settled(3);
});

test("adds a file for the chosen level and says what happens meanwhile", async () => {
  known = EMPTY;
  let end = (_: number) => {};
  added = new Promise((resolve) => end = resolve);
  await show();
  expect(screen.queryByRole("region", { name: "Weitere Lehrpläne in der App" })).toBeNull();
  expect(screen.getByText(/einen alten und einen neuen/)).toBeTruthy();
  fireEvent.click(screen.getByRole("radio", { name: /^Oberstufe/ }));
  fireEvent.click(button("Datei auswählen"));
  expect((await screen.findByRole("status")).textContent).toMatch(/liest den Lehrplan/);
  expect(button("Datei auswählen").disabled).toBe(true);
  // A second one has to wait, but the teacher can go on with everything else.
  act(() => drag("over"));
  expect(screen.queryByText(/^Loslassen/)).toBeNull();
  act(() => drag("dropped"));
  await choose(/^Jahrgangsstufe/, "11. Klasse");
  await vi.waitFor(() => expect(calls.length).toBe(2));
  known = { ...EMPTY, upper: 3, all: [physics] };
  end(3);
  await vi.waitFor(() => expect(field("Titel").value).toBe("Fachlehrplan Physik"));
  expect(screen.queryByRole("status")).toBeNull();
  expect(calls).toEqual([
    ["add_curriculum", { class: 7, level: "upper", isDropped: false }],
    ["describe_class", { class: 7, school: "", year: 11 }],
  ]);
  // The form alone would look as if it was not stored yet.
  const news = "Der Lehrplan ist hinzugefügt. Du kannst den Titel noch ändern.";
  expect(screen.getByText(news)).toBeTruthy();
  // First the teacher finishes this one.
  expect(button("Datei auswählen").disabled).toBe(true);
  act(() => drag("dropped"));
  fireEvent.click(button("Abbrechen"));
  await settled(2);
  // The form does not open again.
  act(() => void globalThis.dispatchEvent(new Event("focus")));
  await act(async () => {});
  expect(screen.queryByRole("textbox", { name: "Titel" })).toBeNull();
  fireEvent.click(button("Ändern: Fachlehrplan Physik"));
  // Of a long title the beginning is there to read, not the end.
  expect(field("Titel").selectionEnd).toBe(0);
  expect(screen.queryByText(news)).toBeNull();
});

test("one that the app has already keeps its title", async () => {
  added = 5;
  await show();
  fireEvent.click(button("Datei auswählen"));
  await settled(1);
  expect(screen.queryByRole("textbox", { name: "Titel" })).toBeNull();
});

test("a file can be dropped on the page and replaces the one that counts", async () => {
  known.year = 10;
  await show();
  expect(screen.getByText(/^Er ersetzt „Fachlehrplan Physik“ in dieser Klasse/)).toBeTruthy();
  act(() => drag("over"));
  expect(screen.getByText(/^Loslassen/)).toBeTruthy();
  act(() => drag("dropped"));
  expect(screen.queryByText(/^Loslassen/)).toBeNull();
  await settled(1);
  fireEvent.click(screen.getByRole("radio", { name: /^Oberstufe/ }));
  act(() => drag("dropped"));
  await settled(2);
  expect(calls).toEqual([
    ["add_curriculum", { class: 7, level: "lower", isDropped: true }],
    ["add_curriculum", { class: 7, level: "upper", isDropped: true }],
  ]);
});

test("a new one does not take the place of what the teacher is writing", async () => {
  let end = (_: number) => {};
  added = new Promise((resolve) => end = resolve);
  await show();
  fireEvent.click(button("Datei auswählen"));
  fireEvent.click(button("Ändern: Alter Lehrplan"));
  fireEvent.change(field("Titel"), { target: { value: "Von früher" } });
  known.all = [...known.all, { ...physics, id: 9, title: "Neu" }];
  end(9);
  await screen.findByRole("listitem", { name: "Neu" });
  expect(field("Titel").value).toBe("Von früher");
  // Its form comes afterwards.
  fireEvent.click(button("Abbrechen"));
  await vi.waitFor(() => expect(field("Titel").value).toBe("Neu"));
});

test("a refused file stays named while something else goes wrong", async () => {
  await show();
  refusal = { kind: "locked" };
  fireEvent.click(button("Datei auswählen"));
  const adding = part("Lehrplan hinzufügen");
  expect((await adding.findByRole("alert")).textContent).toMatch(/Ein Passwort schützt/);
  refusal = { kind: "failed" };
  fireEvent.click(button("Herausnehmen"));
  await vi.waitFor(() => expect(screen.getAllByRole("alert").length).toBe(2));
  const failed = explain({ kind: "failed" });
  expect(screen.getAllByRole("alert").map((alert) => alert.textContent)).toContain(failed);
  const locked = adding.getByRole("alert").textContent;
  expect(locked).toMatch(/Ein Passwort schützt/);
  // The page goes to each of them once, and not again while the teacher writes.
  const seen = () => scrolledTo.filter((text) => text === failed || text === locked);
  expect(seen()).toEqual([locked, failed]);
  fireEvent.click(button("Ändern: Alter Lehrplan"));
  fireEvent.change(field("Titel"), { target: { value: "Von früher" } });
  expect(seen()).toEqual([locked, failed]);
});

test("adding a file leaves everything else on the page as it is", async () => {
  await show();
  refusal = { kind: "failed" };
  fireEvent.click(button("Herausnehmen"));
  const failed = (await screen.findByRole("alert")).textContent;
  refusal = null;
  added = 3;
  fireEvent.click(button("Löschen: Alter Lehrplan"));
  fireEvent.click(button("Datei auswählen"));
  await settled(2);
  expect(screen.getAllByRole("alert").map((alert) => alert.textContent)).toContain(failed);
  expect(button("Lehrplan löschen")).toBeTruthy();
});

test("nothing changes when the teacher chooses no file", async () => {
  await show();
  fireEvent.click(button("Löschen: Alter Lehrplan"));
  fireEvent.click(button("Datei auswählen"));
  await settled(1);
  expect(reads).toBe(1);
  expect(button("Lehrplan löschen")).toBeTruthy();
});

test("a page that cannot be read says why and takes no file", async () => {
  isUnreadable = true;
  render(<CurriculumPage classId={7} classNames={new Map()} state="BY" onSettings={() => {}} />);
  const message = explain({ kind: "historyUnavailable" });
  expect((await screen.findByRole("alert")).textContent).toBe(message);
  act(() => drag("dropped"));
  expect(calls).toEqual([]);
  // It is there as soon as it can be read, and stays when it cannot be read again.
  const comeBack = () => act(() => void globalThis.dispatchEvent(new Event("focus")));
  isUnreadable = false;
  comeBack();
  await screen.findByRole("heading", { name: "Lehrplan" });
  expect(screen.queryByRole("alert")).toBeNull();
  isUnreadable = true;
  comeBack();
  expect((await screen.findByRole("alert")).textContent).toBe(message);
  expect(screen.getByRole("heading", { name: "Lehrplan" })).toBeTruthy();
});

test.each([
  [9, "lower"],
  [11, "upper"],
])("in year %i nobody is asked for the level", async (year, level) => {
  known = { ...known, year, lower: null };
  await show();
  expect(screen.queryByRole("radio")).toBeNull();
  expect(document.body.innerHTML).not.toMatch(/Sekundarstufe|Oberstufe/);
  expect(part("In dieser Klasse gilt").getByRole("listitem").textContent).toBe("Kein Lehrplan");
  expect(screen.queryByText(/ersetzt/)).toBeNull();
  fireEvent.click(button("In dieser Klasse verwenden: Fachlehrplan Physik"));
  await settled(1);
  expect(calls).toEqual([["use_curriculum", { class: 7, level, curriculum: 3 }]]);
});

test.each([10, null])("in year %s the teacher says the level", async (year) => {
  known.year = year;
  await show();
  const counting = part("In dieser Klasse gilt").getAllByRole("listitem");
  expect(counting.map((one) => one.textContent)).toEqual([
    expect.stringMatching(/^Sekundarstufe IFachlehrplan Physik/),
    "OberstufeKein Lehrplan",
  ]);
  const upper = screen.getByRole<HTMLInputElement>("radio", { name: /^Oberstufe/ });
  expect(upper.checked).toBe(false);
  expect(button("Für die Sekundarstufe I verwenden: Alter Lehrplan")).toBeTruthy();
  expect(screen.getByText(/^Mit „Für die Sekundarstufe I verwenden“ ersetzt du/)).toBeTruthy();
  fireEvent.click(upper);
  expect(screen.queryByText(/ersetzt/)).toBeNull();
  fireEvent.click(button("Für die Oberstufe verwenden: Alter Lehrplan"));
  await settled(1);
  expect(calls).toEqual([["use_curriculum", { class: 7, level: "upper", curriculum: 5 }]]);
  // As soon as the year says it, what was chosen before does not count.
  known.year = 8;
  await choose(/^Jahrgangsstufe/, "8. Klasse");
  await settled(2);
  fireEvent.click(button("In dieser Klasse verwenden: Alter Lehrplan"));
  await settled(3);
  expect(calls.at(-1)).toEqual(["use_curriculum", { class: 7, level: "lower", curriculum: 5 }]);
});

test("one from the lower years stays visible in the upper ones until it is taken out", async () => {
  known.year = 11;
  await show();
  const counting = part("In dieser Klasse gilt").getAllByRole("listitem");
  expect(counting.map((one) => one.textContent)).toEqual([
    expect.stringMatching(/^Sekundarstufe IFachlehrplan Physik/),
    "OberstufeKein Lehrplan",
  ]);
  expect(screen.queryByRole("radio")).toBeNull();
  // Both levels are there, so the button says for which one it is.
  expect(button("Für die Oberstufe verwenden: Alter Lehrplan")).toBeTruthy();
  known.lower = null;
  fireEvent.click(button("Herausnehmen"));
  await settled(1);
  expect(calls).toEqual([["use_curriculum", { class: 7, level: "lower", curriculum: null }]]);
  expect(part("In dieser Klasse gilt").getByRole("listitem").textContent).toBe("Kein Lehrplan");
  expect(button("In dieser Klasse verwenden: Alter Lehrplan")).toBeTruthy();
});

test("says what is replaced, and in which classes each one counts", async () => {
  known.all.push({ ...physics, id: 9, title: "Fachlehrplan Mathematik", classes: [8] });
  await show();
  const further = part("Weitere Lehrpläne in der App");
  const hint =
    "Mit „In dieser Klasse verwenden“ ersetzt du „Fachlehrplan Physik“ in dieser Klasse. " +
    "Für andere Klassen ändert sich nichts.";
  expect(further.getByText(hint)).toBeTruthy();
  expect(further.getAllByText(/^Gilt in/).map((one) => one.textContent)).toEqual([
    "Gilt in keiner Klasse",
    "Gilt in: 8b",
  ]);
  cleanup();
  // Without others there is no button that could replace it.
  known.all = [{ ...physics, classes: [7, 99] }];
  await show();
  expect(screen.queryByRole("region", { name: "Weitere Lehrpläne in der App" })).toBeNull();
  expect(screen.getByText("Gilt auch in: einer anderen Klasse")).toBeTruthy();
});

test("one that counts for both levels has one form, and can be taken out of each", async () => {
  known = { ...known, year: 10, lower: 3, upper: 3, all: [{ ...physics, classes: [7] }, scan] };
  await show();
  const [lower, upper] = part("In dieser Klasse gilt").getAllByRole("listitem");
  expect(lower.textContent).toMatch(/^Sekundarstufe IFachlehrplan Physik/);
  expect(upper.textContent).toBe("OberstufeFachlehrplan PhysikHerausnehmen");
  expect(screen.queryByText(/^Gilt auch in/)).toBeNull();
  fireEvent.click(button("Löschen: Fachlehrplan Physik"));
  fireEvent.click(button("Behalten"));
  fireEvent.click(button("Ändern: Fachlehrplan Physik"));
  expect(field("Titel").value).toBe("Fachlehrplan Physik");
  fireEvent.click(within(upper).getByRole("button", { name: "Herausnehmen" }));
  await settled(1);
  expect(calls).toEqual([["use_curriculum", { class: 7, level: "upper", curriculum: null }]]);
});

test("one of the upper level does not stand among the others", async () => {
  known = { ...known, year: 11, lower: 5, upper: 3 };
  await show();
  expect(part("In dieser Klasse gilt").getAllByRole("listitem")).toHaveLength(2);
  expect(screen.queryByRole("region", { name: "Weitere Lehrpläne in der App" })).toBeNull();
});

test("one that is there already can be taken, and one that counts can be taken out", async () => {
  await show();
  fireEvent.click(button("In dieser Klasse verwenden: Alter Lehrplan"));
  await settled(1);
  fireEvent.click(button("Herausnehmen"));
  await settled(2);
  expect(calls).toEqual([
    ["use_curriculum", { class: 7, level: "lower", curriculum: 5 }],
    ["use_curriculum", { class: 7, level: "lower", curriculum: null }],
  ]);
});

test("title and subject can be changed, and stay in the form when that fails", async () => {
  await show();
  fireEvent.click(button("Ändern: Alter Lehrplan"));
  fireEvent.change(field("Titel"), { target: { value: " " } });
  expect(button("Speichern").disabled).toBe(true);
  fireEvent.change(field("Titel"), { target: { value: "Von früher" } });
  const form = within(field("Titel").closest("form")!);
  fireEvent.change(form.getByRole("textbox", { name: "Fach" }), { target: { value: "Chemie" } });
  refusal = { kind: "failed" };
  fireEvent.click(button("Speichern"));
  await screen.findByRole("alert");
  expect(field("Titel").value).toBe("Von früher");
  refusal = null;
  await settled(1);
  fireEvent.click(button("Speichern"));
  await vi.waitFor(() => expect(screen.queryByRole("textbox", { name: "Titel" })).toBeNull());
  expect(calls.at(-1)).toEqual([
    "change_curriculum",
    { curriculum: 5, title: "Von früher", subject: "Chemie" },
  ]);
});

test("deleting asks first and names the other classes", async () => {
  await show();
  fireEvent.click(button("Löschen: Alter Lehrplan"));
  expect(screen.getByRole("alert").textContent).not.toMatch(/gilt dann/);
  fireEvent.click(button("Behalten"));
  fireEvent.click(button("Löschen: Fachlehrplan Physik"));
  expect(screen.getByRole("alert").textContent).toMatch(/Er gilt dann auch nicht mehr in: 8b\./);
  expect(calls).toEqual([]);
  fireEvent.click(button("Lehrplan löschen"));
  await settled(1);
  expect(calls).toEqual([["delete_curriculum", { curriculum: 3 }]]);
});

test("takes no more than the app has room for", async () => {
  known.all = Array.from({ length: 20 }, (_, id) => ({ ...physics, id }));
  await show();
  expect(button("Datei auswählen").disabled).toBe(true);
  expect(screen.getByText(/Mehr als 20 Lehrpläne/)).toBeTruthy();
  act(() => drag("over"));
  expect(screen.queryByText(/^Loslassen/)).toBeNull();
  act(() => drag("dropped"));
  expect(calls).toEqual([]);
});

const REFUSALS: [CurriculumProblem, RegExp][] = [
  [{ kind: "wrongKind" }, /Nimm ein PDF/],
  [{ kind: "several" }, /immer nur eine Datei/],
  [{ kind: "tooLarge" }, /höchstens 50 MB und 1000 Seiten/],
  [{ kind: "tooMany" }, /Mehr als 20 Lehrpläne/],
  [{ kind: "locked" }, /Ein Passwort schützt/],
  [{ kind: "damaged" }, /kann diese Datei nicht lesen/],
  [{ kind: "empty" }, /steht nichts/],
  [{ kind: "unreadable" }, /gibt diese Datei nicht her/],
  [{ kind: "app", detail: { kind: "noSpace" } }, /nicht genug Platz/],
];
test.each(REFUSALS)("says why a file is no curriculum: %o", async (problem, words) => {
  await show();
  refusal = problem;
  fireEvent.click(button("Datei auswählen"));
  expect((await screen.findByRole("alert")).textContent).toMatch(words);
  expect(screen.queryByRole("status")).toBeNull();
});

test("asks once before a new school year", async () => {
  known.isDue = true;
  await show();
  expect(screen.getByRole("status").textContent).toMatch(/^Ein neues Schuljahr/);
  expect(screen.queryByRole("button", { name: "Ansehen" })).toBeNull();
  known.isDue = false;
  fireEvent.click(button("Stimmt noch"));
  await vi.waitFor(() => expect(screen.queryByRole("status")).toBeNull());
  expect(calls).toEqual([["confirm_curricula", { class: 7 }]]);
});

test("a new chat shows the question and leads to the page", async () => {
  const onLook = vi.fn();
  render(<NewSchoolYear classId={7} onLook={onLook} />);
  await act(async () => {});
  expect(screen.queryByRole("status")).toBeNull();
  cleanup();
  known.isDue = true;
  render(<NewSchoolYear classId={7} onLook={onLook} />);
  fireEvent.click(await screen.findByRole("button", { name: "Ansehen" }));
  expect(onLook).toHaveBeenCalled();
  refusal = { kind: "failed" };
  fireEvent.click(button("Stimmt noch"));
  await screen.findByRole("alert");
  refusal = null;
  known.isDue = false;
  fireEvent.click(button("Stimmt noch"));
  await vi.waitFor(() => expect(screen.queryByRole("status")).toBeNull());
});

test("says that the form of a curriculum would be lost with the page", async () => {
  const unfinished = new Set<string>();
  render(
    <Unfinished value={unfinished}>
      <CurriculumPage classId={7} classNames={new Map()} state="BY" onSettings={() => {}} />
    </Unfinished>,
  );
  fireEvent.click(await screen.findByRole("button", { name: "Ändern: Fachlehrplan Physik" }));
  expect(unfinished.size).toBe(1);
  fireEvent.click(button("Abbrechen"));
  expect(unfinished.size).toBe(0);
  // Something that goes on.
  fireEvent.click(button("Herausnehmen"));
  expect(unfinished.size).toBe(1);
  await settled(1);
  expect(unfinished.size).toBe(0);
});
