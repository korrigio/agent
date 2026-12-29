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
/** Begins to choose another one than that which counts. */
const chooseOther = () => fireEvent.click(button("Anderen Lehrplan wählen"));
/** Chooses from the menu of a curriculum. */
const fromMenu = (title: string, entry: string) => {
  fireEvent.click(button(`Mehr: ${title}`));
  fireEvent.click(screen.getByRole("menuitem", { name: entry }));
};
const heading = () => screen.getByRole("heading", { level: 2 }).textContent;
/** Whether what is already in the app can be seen. */
const isListOpen = () =>
  screen.getByRole("list", { name: "Schon in der App" }).closest("details")!.open;
const listed = () => within(screen.getByRole("list", { name: "Schon in der App" }));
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
  await screen.findByRole("heading", { level: 2 });
  return onSettings;
}

async function choose(menu: RegExp, option: string) {
  fireEvent.click(screen.getByRole("combobox", { name: menu }));
  fireEvent.click(await screen.findByRole("option", { name: option }));
}

test("shows only the one that counts, and everything else when the teacher wants another one", async () => {
  await show();
  expect(heading()).toBe("Lehrplan");
  expect(part("In dieser Klasse gilt").getByRole("listitem").textContent).toBe(
    "Der Agent nutzt diesen LehrplanFachlehrplan PhysikGilt auch in: 8b" +
      "Hinzugefügt am 26. Dezember 2026Anderen Lehrplan wählen",
  );
  // Nothing on the page looks as if something was left to do.
  expect(screen.queryByRole("region", { name: "Welcher Lehrplan gilt?" })).toBeNull();
  expect(screen.queryByRole("combobox")).toBeNull();
  expect(screen.getByText("Bayern, 8. Klasse, Physik")).toBeTruthy();
  expect(screen.queryByRole("status")).toBeNull();
  chooseOther();
  expect(heading()).toBe("Lehrplan wählen");
  // The keyboard goes on here, because its button is gone.
  expect(document.activeElement).toBe(screen.getByRole("heading", { level: 2 }));
  expect(screen.queryByRole("region", { name: "In dieser Klasse gilt" })).toBeNull();
  // The one that counts is only named, and does not stand among the others.
  expect(listed().getByRole("listitem").textContent).toMatch(
    /^Alter Lehrplanhinzugefügt am .*Gilt in keiner Klasse.*Seiten sind nur Bilder.*verwenden$/,
  );
  expect(isListOpen()).toBe(false);
  expect(screen.getByText("Schon in der App").closest("summary")!.textContent).toBe(
    "Schon in der App1",
  );
  button("Abbrechen").focus();
  fireEvent.click(button("Abbrechen"));
  expect(heading()).toBe("Lehrplan");
  expect(document.activeElement).toBe(screen.getByRole("heading", { level: 2 }));
  expect(calls).toEqual([]);
});

test("what the teacher is writing about one in the list is neither hidden nor lost", async () => {
  await show();
  chooseOther();
  fromMenu("Alter Lehrplan", "Umbenennen");
  expect(isListOpen()).toBe(true);
  fireEvent.click(screen.getByText("Schon in der App"));
  await vi.waitFor(() => expect(isListOpen()).toBe(true));
  const [ofPage, ofForm] = screen.getAllByRole<HTMLButtonElement>("button", { name: "Abbrechen" });
  expect(ofPage.disabled).toBe(true);
  fireEvent.click(ofForm);
  expect(ofPage.disabled).toBe(false);
  expect(heading()).toBe("Lehrplan wählen");
});

test("the question before one in the list is deleted stays when the level changes", async () => {
  known.year = 10;
  await show();
  chooseOther();
  fromMenu("Alter Lehrplan", "Löschen");
  expect(isListOpen()).toBe(true);
  fireEvent.click(screen.getByText("Schon in der App"));
  await vi.waitFor(() => expect(isListOpen()).toBe(true));
  fireEvent.click(screen.getByRole("radio", { name: /^Oberstufe/ }));
  expect(button("Lehrplan löschen")).toBeTruthy();
});

test("taking one that is there already ends an old refusal, and the keyboard goes on", async () => {
  await show();
  chooseOther();
  refusal = { kind: "locked" };
  fireEvent.click(button("Datei auswählen"));
  await screen.findByRole("alert");
  refusal = null;
  const use = button("In dieser Klasse verwenden: Alter Lehrplan");
  use.focus();
  fireEvent.click(use);
  await screen.findByRole("heading", { name: "Lehrplan" });
  expect(document.activeElement).toBe(screen.getByRole("heading", { level: 2 }));
  expect(screen.queryByRole("alert")).toBeNull();
  chooseOther();
  expect(screen.queryByRole("alert")).toBeNull();
});

test("one in the list leads to its page", async () => {
  known.all = [physics, { ...scan, address: "https://kultus.hessen.de/alt.pdf" }];
  await show();
  chooseOther();
  fromMenu("Alter Lehrplan", "Auf kultus.hessen.de ansehen");
  await settled(1);
  expect(calls).toEqual([["open_link", { address: "https://kultus.hessen.de/alt.pdf" }]]);
});

test("without one the page begins with the choice, and there is nothing to cancel", async () => {
  known.lower = null;
  await show();
  expect(heading()).toBe("Lehrplan wählen");
  expect(screen.getByText(/Ohne Lehrplan sucht er im Internet/)).toBeTruthy();
  expect(screen.queryByRole("button", { name: "Abbrechen" })).toBeNull();
  // Nobody has clicked here, so the keyboard stays where it is.
  expect(document.activeElement).toBe(document.body);
});

test("those for the subject of the class come first", async () => {
  known.lower = null;
  known.all = [scan, { ...physics, subject: "physik" }];
  await show();
  expect(listed().getAllByRole("listitem").map((one) => one.getAttribute("aria-label"))).toEqual([
    "Fachlehrplan Physik",
    "Alter Lehrplan",
  ]);
});

test("the details of the class open below the curriculum, and stay while something is not saved", async () => {
  await show();
  fireEvent.click(button("Angaben zur Klasse ändern"));
  fireEvent.change(field("Fach"), { target: { value: "Chemie" } });
  expect(screen.queryByRole("button", { name: "Fertig" })).toBeNull();
  // Going to the choice and back keeps it as well.
  chooseOther();
  expect(field("Fach").value).toBe("Chemie");
  fireEvent.click(button("Abbrechen"));
  expect(field("Fach").value).toBe("Chemie");
  fireEvent.change(field("Fach"), { target: { value: "Physik" } });
  expect(screen.queryByRole("textbox", { name: "Fach" })).toBeNull();
  fireEvent.click(button("Angaben zur Klasse ändern"));
  fireEvent.click(button("Fertig"));
  expect(screen.queryByRole("textbox", { name: "Fach" })).toBeNull();
});

test("the teacher says what kind of class it is, and can take it back", async () => {
  await show();
  chooseOther();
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
  chooseOther();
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
  chooseOther();
  fireEvent.click(screen.getByRole("combobox", { name: /^Schulart/ }));
  const [, ...names] = screen.getAllByRole("option").map((option) => option.textContent!);
  expect(names).toEqual([...new Set(names)].sort((a, b) => a.localeCompare(b, "de")));
  expect(names).toContain("Regelschule");
  expect(names).toContain("Stadtteilschule");
});

test("leads to the page of the state, or first to the choice of the state", async () => {
  await show("NW");
  chooseOther();
  fireEvent.click(button("Seite für Nordrhein-Westfalen öffnen"));
  await settled(1);
  expect(calls).toEqual([["open_page", { page: { curricula: "NW" } }]]);
  refusal = "noBrowser";
  fireEvent.click(button("Seite für Nordrhein-Westfalen öffnen"));
  expect((await screen.findByRole("alert")).textContent).toBe(explainAi("noBrowser"));
  refusal = null;
  cleanup();
  const onSettings = await show(null);
  chooseOther();
  fireEvent.click(button("Bundesland wählen"));
  fireEvent.click(button("Bundesland in den Einstellungen wählen"));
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
  expect(screen.queryByRole("list", { name: "Schon in der App" })).toBeNull();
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
  // It counts now, so the choice is over.
  expect(heading()).toBe("Lehrplan");
  act(() => drag("dropped"));
  fireEvent.click(button("Abbrechen"));
  await settled(2);
  // The form does not open again.
  act(() => void globalThis.dispatchEvent(new Event("focus")));
  await act(async () => {});
  expect(screen.queryByRole("textbox", { name: "Titel" })).toBeNull();
  fromMenu("Fachlehrplan Physik", "Umbenennen");
  // Of a long title the beginning is there to read, not the end.
  expect(field("Titel").selectionEnd).toBe(0);
  expect(screen.queryByText(news)).toBeNull();
});

test("one that the app has already keeps its title", async () => {
  added = 5;
  await show();
  chooseOther();
  fireEvent.click(button("Datei auswählen"));
  await settled(1);
  expect(screen.queryByRole("textbox", { name: "Titel" })).toBeNull();
});

test("a file can be dropped while the teacher chooses, and replaces the one that counts", async () => {
  await show();
  // Nothing is replaced by accident.
  act(() => drag("over"));
  expect(screen.queryByText(/^Loslassen/)).toBeNull();
  act(() => drag("dropped"));
  chooseOther();
  expect(screen.getByText(/^Der neue ersetzt „Fachlehrplan Physik“ in dieser Klasse/)).toBeTruthy();
  act(() => drag("over"));
  expect(screen.getByText(/^Loslassen/)).toBeTruthy();
  added = 3;
  act(() => drag("dropped"));
  expect(screen.queryByText(/^Loslassen/)).toBeNull();
  await settled(1);
  expect(calls).toEqual([["add_curriculum", { class: 7, level: "lower", isDropped: true }]]);
  expect(heading()).toBe("Lehrplan");
});

test("a file goes to the level that is chosen, and the page waits for the other one", async () => {
  known.year = 10;
  known.all = [physics];
  let end = (_: number) => {};
  added = new Promise((resolve) => end = resolve);
  await show();
  fireEvent.click(button("Lehrplan wählen"));
  expect(screen.getByRole<HTMLInputElement>("radio", { name: /^Oberstufe/ }).checked).toBe(true);
  fireEvent.click(button("Datei auswählen"));
  fireEvent.click(screen.getByRole("radio", { name: /^Sekundarstufe I/ }));
  known.all = [physics, scan];
  known.upper = 5;
  end(5);
  await settled(1);
  expect(calls).toEqual([["add_curriculum", { class: 7, level: "upper", isDropped: false }]]);
  // The teacher is choosing the other one by now.
  expect(heading()).toBe("Lehrplan wählen");
  // Its form stays, also when the teacher goes back to its level.
  expect(field("Titel").value).toBe("Alter Lehrplan");
  fireEvent.change(field("Titel"), { target: { value: "Neuer" } });
  fireEvent.click(screen.getByRole("radio", { name: /^Oberstufe/ }));
  expect(field("Titel").value).toBe("Neuer");
  fireEvent.click(screen.getByRole("radio", { name: /^Sekundarstufe I/ }));
  const form = within(field("Titel").closest("form")!);
  fireEvent.click(form.getByRole("button", { name: "Abbrechen" }));
  expect(part("In dieser Klasse gilt").getByRole("listitem").textContent).toMatch(
    /^Oberstufe: Der Agent nutzt diesen LehrplanAlter Lehrplan.*Herausnehmen$/,
  );
});

test("the end of the choice does not take the keyboard from what the teacher is writing", async () => {
  known.year = 10;
  known.upper = 5;
  let end = (_: number) => {};
  added = new Promise((resolve) => end = resolve);
  await show();
  fireEvent.click(screen.getAllByRole("button", { name: "Anderen Lehrplan wählen" })[0]);
  fireEvent.click(button("Datei auswählen"));
  field("Fach").focus();
  fireEvent.change(field("Fach"), { target: { value: "Chem" } });
  end(3);
  await screen.findByRole("heading", { name: "Lehrplan" });
  expect(field("Fach").value).toBe("Chem");
  expect(document.activeElement).toBe(field("Fach"));
});

test("a refusal and how far it is stay there when the teacher goes back, until they cancel", async () => {
  let refuse = (_: CurriculumProblem) => {};
  added = new Promise((_, reject) => refuse = reject);
  await show();
  chooseOther();
  fireEvent.click(button("Datei auswählen"));
  fireEvent.click(button("Abbrechen"));
  expect(heading()).toBe("Lehrplan");
  expect(screen.getByRole("status").textContent).toMatch(/liest den Lehrplan/);
  refuse({ kind: "locked" });
  expect((await screen.findByRole("alert")).textContent).toMatch(/Ein Passwort schützt/);
  chooseOther();
  expect(screen.getByRole("alert")).toBeTruthy();
  fireEvent.click(button("Abbrechen"));
  expect(screen.queryByRole("alert")).toBeNull();
});

test("a new one does not take the place of what the teacher is writing", async () => {
  let end = (_: number) => {};
  added = new Promise((resolve) => end = resolve);
  await show();
  chooseOther();
  fireEvent.click(button("Datei auswählen"));
  fromMenu("Alter Lehrplan", "Umbenennen");
  fireEvent.change(field("Titel"), { target: { value: "Von früher" } });
  known.all = [...known.all, { ...physics, id: 9, title: "Neu" }];
  end(9);
  await screen.findByRole("listitem", { name: "Neu" });
  expect(field("Titel").value).toBe("Von früher");
  // Its form comes afterwards.
  const form = within(field("Titel").closest("form")!);
  fireEvent.click(form.getByRole("button", { name: "Abbrechen" }));
  await vi.waitFor(() => expect(field("Titel").value).toBe("Neu"));
});

test("a refused file stays named while something else goes wrong", async () => {
  await show();
  chooseOther();
  refusal = { kind: "locked" };
  fireEvent.click(button("Datei auswählen"));
  const adding = part("Welcher Lehrplan gilt?");
  expect((await adding.findByRole("alert")).textContent).toMatch(/Ein Passwort schützt/);
  refusal = { kind: "failed" };
  fireEvent.click(button("In dieser Klasse verwenden: Alter Lehrplan"));
  await vi.waitFor(() => expect(screen.getAllByRole("alert").length).toBe(2));
  const failed = explain({ kind: "failed" });
  expect(screen.getAllByRole("alert").map((alert) => alert.textContent)).toContain(failed);
  const locked = adding.getByRole("alert").textContent;
  expect(locked).toMatch(/Ein Passwort schützt/);
  // The page goes to each of them once, and not again while the teacher writes.
  const seen = () => scrolledTo.filter((text) => text === failed || text === locked);
  expect(seen()).toEqual([locked, failed]);
  fromMenu("Alter Lehrplan", "Umbenennen");
  fireEvent.change(field("Titel"), { target: { value: "Von früher" } });
  expect(seen()).toEqual([locked, failed]);
});

test("adding a file leaves everything else on the page as it is", async () => {
  await show();
  chooseOther();
  refusal = { kind: "failed" };
  fireEvent.click(button("In dieser Klasse verwenden: Alter Lehrplan"));
  const failed = (await screen.findByRole("alert")).textContent;
  refusal = null;
  added = 3;
  fromMenu("Alter Lehrplan", "Löschen");
  fireEvent.click(button("Datei auswählen"));
  await settled(2);
  expect(screen.getAllByRole("alert").map((alert) => alert.textContent)).toContain(failed);
  expect(button("Lehrplan löschen")).toBeTruthy();
});

test("nothing changes when the teacher chooses no file", async () => {
  await show();
  chooseOther();
  fromMenu("Alter Lehrplan", "Löschen");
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
  expect(screen.queryByRole("region", { name: "In dieser Klasse gilt" })).toBeNull();
  expect(screen.queryByText(/ersetzt/)).toBeNull();
  fireEvent.click(button("In dieser Klasse verwenden: Fachlehrplan Physik"));
  await settled(1);
  expect(calls).toEqual([["use_curriculum", { class: 7, level, curriculum: 3 }]]);
});

test.each([10, null])("in year %s each level has its own curriculum", async (year) => {
  known.year = year;
  await show();
  const counting = part("In dieser Klasse gilt").getAllByRole("listitem");
  expect(counting.map((one) => one.textContent)).toEqual([
    expect.stringMatching(/^Sekundarstufe I: Der Agent nutzt diesen LehrplanFachlehrplan Physik/),
    "Oberstufe: Kein LehrplanLehrplan wählen",
  ]);
  chooseOther();
  const lower = screen.getByRole<HTMLInputElement>("radio", { name: /^Sekundarstufe I/ });
  expect(lower.checked).toBe(true);
  expect(button("Für die Sekundarstufe I verwenden: Alter Lehrplan")).toBeTruthy();
  expect(screen.getByText(/^Der neue ersetzt „Fachlehrplan Physik“/)).toBeTruthy();
  fireEvent.click(screen.getByRole("radio", { name: /^Oberstufe/ }));
  expect(screen.queryByText(/ersetzt/)).toBeNull();
  known.upper = 5;
  fireEvent.click(button("Für die Oberstufe verwenden: Alter Lehrplan"));
  await settled(1);
  expect(calls).toEqual([["use_curriculum", { class: 7, level: "upper", curriculum: 5 }]]);
  expect(heading()).toBe("Lehrplan");
  // As soon as the year says it, what was chosen before does not count.
  known.upper = null;
  known.year = 8;
  fireEvent.click(button("Angaben zur Klasse ändern"));
  await choose(/^Jahrgangsstufe/, "8. Klasse");
  await settled(2);
  chooseOther();
  fireEvent.click(button("In dieser Klasse verwenden: Alter Lehrplan"));
  await settled(3);
  expect(calls.at(-1)).toEqual(["use_curriculum", { class: 7, level: "lower", curriculum: 5 }]);
});

test("one from the lower years stays visible in the upper ones until it is taken out", async () => {
  known.year = 11;
  await show();
  expect(heading()).toBe("Lehrplan wählen");
  expect(part("In dieser Klasse gilt").getByRole("listitem").textContent).toMatch(
    /^Sekundarstufe I: Der Agent nutzt diesen LehrplanFachlehrplan Physik.*Herausnehmen$/,
  );
  expect(screen.queryByRole("radio")).toBeNull();
  // Both levels are there, so the button says for which one it is.
  expect(button("Für die Oberstufe verwenden: Alter Lehrplan")).toBeTruthy();
  known.lower = null;
  fireEvent.click(button("Herausnehmen"));
  await settled(1);
  expect(calls).toEqual([["use_curriculum", { class: 7, level: "lower", curriculum: null }]]);
  expect(screen.queryByRole("region", { name: "In dieser Klasse gilt" })).toBeNull();
  expect(button("In dieser Klasse verwenden: Alter Lehrplan")).toBeTruthy();
});

test("says in which classes each one counts", async () => {
  known.all.push({ ...physics, id: 9, title: "Fachlehrplan Mathematik", classes: [8] });
  await show();
  chooseOther();
  expect(listed().getAllByText(/^Gilt in/).map((one) => one.textContent)).toEqual([
    "Gilt in: 8b",
    "Gilt in keiner Klasse",
  ]);
  cleanup();
  known.all = [{ ...physics, classes: [7, 99] }];
  await show();
  expect(screen.getByText("Gilt auch in: einer anderen Klasse")).toBeTruthy();
  chooseOther();
  expect(screen.queryByRole("list", { name: "Schon in der App" })).toBeNull();
});

test("one that counts for both levels has one form, and can be taken out of each", async () => {
  known = { ...known, year: 10, lower: 3, upper: 3, all: [{ ...physics, classes: [7] }, scan] };
  await show();
  const [lower, upper] = part("In dieser Klasse gilt").getAllByRole("listitem");
  expect(lower.textContent).toMatch(/^Sekundarstufe I: .*Fachlehrplan PhysikHinzugefügt/);
  expect(upper.textContent).toBe(
    "Oberstufe: Der Agent nutzt diesen LehrplanFachlehrplan PhysikAnderen Lehrplan wählen",
  );
  expect(screen.queryByText(/^Gilt auch in/)).toBeNull();
  const fromCard = (card: HTMLElement, entry: string) => {
    fireEvent.click(within(card).getByRole("button", { name: /^Mehr/ }));
    fireEvent.click(screen.getByRole("menuitem", { name: entry }));
  };
  fromCard(lower, "Löschen");
  fireEvent.click(button("Behalten"));
  fromCard(lower, "Umbenennen");
  expect(field("Titel").value).toBe("Fachlehrplan Physik");
  // The form would be gone in the choice.
  expect(button("Anderen Lehrplan wählen").disabled).toBe(true);
  fireEvent.click(within(upper).getByRole("button", { name: /^Mehr/ }));
  expect(screen.getAllByRole("menuitem")).toHaveLength(1);
  fireEvent.click(screen.getByRole("menuitem", { name: "Herausnehmen" }));
  await settled(1);
  expect(calls).toEqual([["use_curriculum", { class: 7, level: "upper", curriculum: null }]]);
});

test("one of the other level does not stand among the others", async () => {
  known = { ...known, year: 11, lower: 5, upper: 3 };
  await show();
  const [lower, upper] = part("In dieser Klasse gilt").getAllByRole("listitem");
  // The year says that the next one is for the upper level, so the other one can only be taken out.
  expect(within(lower).getByRole("button", { name: "Herausnehmen" })).toBeTruthy();
  expect(within(lower).queryByRole("button", { name: "Anderen Lehrplan wählen" })).toBeNull();
  fireEvent.click(within(upper).getByRole("button", { name: "Anderen Lehrplan wählen" }));
  expect(screen.queryByRole("list", { name: "Schon in der App" })).toBeNull();
});

test("one that is there already can be taken, and one that counts can be taken out", async () => {
  await show();
  chooseOther();
  fireEvent.click(button("In dieser Klasse verwenden: Alter Lehrplan"));
  await settled(1);
  expect(heading()).toBe("Lehrplan");
  fromMenu("Fachlehrplan Physik", "Herausnehmen");
  await settled(2);
  expect(calls).toEqual([
    ["use_curriculum", { class: 7, level: "lower", curriculum: 5 }],
    ["use_curriculum", { class: 7, level: "lower", curriculum: null }],
  ]);
});

test("title and subject can be changed, and stay in the form when that fails", async () => {
  await show();
  chooseOther();
  fromMenu("Alter Lehrplan", "Umbenennen");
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
  chooseOther();
  fromMenu("Alter Lehrplan", "Löschen");
  expect(screen.getByRole("alert").textContent).not.toMatch(/gilt dann/);
  fireEvent.click(button("Abbrechen"));
  expect(screen.queryByRole("alert")).toBeNull();
  fromMenu("Fachlehrplan Physik", "Löschen");
  expect(screen.getByRole("alert").textContent).toMatch(/Er gilt dann auch nicht mehr in: 8b\./);
  expect(calls).toEqual([]);
  fireEvent.click(button("Lehrplan löschen"));
  await settled(1);
  expect(calls).toEqual([["delete_curriculum", { curriculum: 3 }]]);
});

test("takes no more than the app has room for", async () => {
  known.all = Array.from({ length: 20 }, (_, id) => ({ ...physics, id }));
  await show();
  chooseOther();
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
  chooseOther();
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
  await screen.findByRole("heading", { name: "Lehrplan" });
  fromMenu("Fachlehrplan Physik", "Umbenennen");
  expect(unfinished.size).toBe(1);
  fireEvent.click(button("Abbrechen"));
  expect(unfinished.size).toBe(0);
  // Something that goes on.
  fromMenu("Fachlehrplan Physik", "Herausnehmen");
  expect(unfinished.size).toBe(1);
  await settled(1);
  expect(unfinished.size).toBe(0);
});
