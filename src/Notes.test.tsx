import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import type { Place, Problem, Remark, Section } from "./bindings.ts";
import { Notes } from "./Notes.tsx";
import { Unfinished } from "./useUnfinished.ts";

const line = (id: number, text: string, byTeacher = false) => ({ id, text, byTeacher });
const group: Place = { kind: "class", class: 7 };
const globe: Place = { kind: "series", class: 7, name: "Globus" };
const normal: Section[] = [
  { place: { kind: "teacher" }, notes: [line(1, "Gymnasium in Bayern", true)] },
  { place: { kind: "subject", name: "Geografie" }, notes: [line(2, "Buch: Terra 8")] },
  { place: group, notes: [] },
  { place: globe, notes: [line(3, "Ziel: Orte angeben")] },
];

let sections: Section[] | Promise<Section[]>;
/** Nothing if the calendar is broken. */
let remarks: Remark[] | Promise<Remark[]> | null;
let calls: [string, unknown][];
let refusal: Problem | null;

beforeEach(() => {
  sections = normal;
  remarks = [];
  calls = [];
  refusal = null;
  mockIPC((command, input) => {
    if (command === "read_notes") return sections;
    if (command === "read_remarks") {
      return remarks ?? Promise.reject({ kind: "calendarUnavailable" });
    }
    calls.push([command, input]);
    return refusal ? Promise.reject(refusal) : null;
  });
  vi.spyOn(console, "error").mockImplementation(() => {});
});

afterEach(() => {
  cleanup();
  clearMocks();
  vi.restoreAllMocks();
});

async function show(
  classId: number | null = 7,
  names = new Map([[7, "8b Geografie"], [2, "10c Mathe"]]),
  areas: ReadonlySet<number> = new Set(),
) {
  render(<Notes classId={classId} classNames={names} areas={areas} chats={[]} talk={null} />);
  await screen.findByRole("region", { name: "Über dich" });
}

const section = (name: string) => within(screen.getByRole("region", { name }));
const button = (name: string) => screen.getByRole<HTMLButtonElement>("button", { name });
const field = () => screen.queryByRole<HTMLInputElement>("textbox");
const write = (text: string) => fireEvent.change(field()!, { target: { value: text } });
const titles = () => screen.getAllByRole("heading", { level: 3 }).map((one) => one.textContent);
const renew = () => fireEvent.focus(globalThis.window);

test("shows everything that the chats of a class know", async () => {
  await show();
  expect(titles()).toEqual([
    "Über dich",
    "Fach Geografie",
    "8b Geografie",
    "Unterrichtssequenz „Globus“",
    "Wie die Stunden liefen",
  ]);
  expect(section("Über dich").getByRole("listitem").textContent).toMatch(/Bayern von dir/);
  expect(section("Fach Geografie").getByRole("listitem").textContent).not.toMatch(/von dir/);
  expect(section("8b Geografie").getByText(/Prüfungstermine gehören in den Kalender/)).toBeTruthy();
});

const row = (name: string) =>
  screen.getAllByText(name, { selector: "summary > strong" })[0].closest("details")!;
const rows = () =>
  [...document.querySelectorAll("summary")].map(({ children: [, name, amount] }) => [
    name.textContent,
    amount.textContent,
  ]);
const openRows = () =>
  [...document.querySelectorAll("details[open] > summary > strong")].map((one) => one.textContent);
const toggle = async (name: string) => {
  const wasOpen = row(name).open;
  fireEvent.click(row(name).querySelector("summary")!);
  await vi.waitFor(() => expect(row(name).open).toBe(!wasOpen));
};

const CLASSES = Array.from({ length: 10 }, (_, index) => `${index + 1}a Geografie`);
/** Ten classes and three subjects, in another order than in the bar. */
function many() {
  const of = (id: number): Section[] => [
    {
      place: { kind: "class", class: id },
      notes: id === 1 ? [line(1, "Eins"), line(2, "Zwei")] : [],
    },
    ...(id < 3 ? ["Globus", "Klima"].slice(0, id) : []).map((name, index): Section => ({
      place: { kind: "series", class: id, name },
      notes: [line(100 * id + index, `${name} in ${id}`)],
    })),
  ];
  sections = [
    { place: { kind: "teacher" }, notes: [line(3, "Gymnasium")] },
    ...["Erdkunde", "Geografie", "Mathe"].map((name): Section => ({
      place: { kind: "subject", name },
      notes: name === "Mathe" ? [line(50, "Buch: Fokus")] : [],
    })),
    ...CLASSES.flatMap((_, index) => of(CLASSES.length - index)),
  ];
  return new Map(CLASSES.map((name, index) => [index + 1, name]));
}

test("in the settings, every subject and class is a closed row that says how much is in it", async () => {
  await show(null, many());
  expect(titles()).toEqual(["Über dich", "Fächer", "Klassen"]);
  expect(rows()).toEqual([
    ["Erdkunde", "noch leer"],
    ["Geografie", "noch leer"],
    ["Mathe", "1 Zeile"],
    ["1a Geografie", "2 Zeilen, 1 Unterrichtssequenz"],
    ["2a Geografie", "2 Unterrichtssequenzen"],
    ...CLASSES.slice(2).map((name) => [name, "noch leer"]),
  ]);
  expect(openRows()).toEqual([]);
  expect(section("Über dich").getByText("Gymnasium").closest("details")).toBeNull();
  await toggle("1a Geografie");
  const lines = within(row("1a Geografie")).getAllByRole("listitem").map((one) => one.textContent);
  expect(lines).toEqual(["Eins ", "Zwei ", "Globus in 1 "]);
  await toggle("1a Geografie");
  await toggle("2a Geografie");
  expect(openRows()).toEqual(["2a Geografie"]);
  const inside = within(row("2a Geografie"));
  expect(inside.getAllByRole("heading").map((one) => one.textContent))
    .toEqual(["Unterrichtssequenz „Globus“", "Unterrichtssequenz „Klima“"]);
  // The subject belongs to a class and is chosen there.
  expect(screen.queryByRole("button", { name: "Anderes Fach" })).toBeNull();
});

test("the teacher writes, changes and deletes in a row", async () => {
  await show(null, many());
  await toggle("2a Geografie");
  fireEvent.click(button("Zeile ergänzen: 2a Geografie: Unterrichtssequenz „Klima“"));
  write("Drei Stunden");
  fireEvent.click(button("Speichern"));
  await vi.waitFor(() => expect(field()).toBeNull());
  fireEvent.click(button("Löschen: Globus in 2"));
  await vi.waitFor(() => expect(calls.length).toBe(2));
  expect(calls).toEqual([
    ["write_note", {
      place: { kind: "series", class: 2, name: "Klima" },
      replaces: null,
      text: "Drei Stunden",
    }],
    ["delete_note", { note: 200 }],
  ]);
  expect(openRows()).toEqual(["2a Geografie"]);
});

test("what is open stays open when the agent changes something, also while the teacher writes", async () => {
  await show(null, many());
  await toggle("Mathe");
  await toggle("1a Geografie");
  fireEvent.click(button("Ändern: Globus in 1"));
  write("Globus, neu");
  // The agent has deleted the whole Unterrichtssequenz, and there is news in a closed row.
  const isGlobus = ({ place }: Section) => place.kind === "series" && place.class === 1;
  sections = (sections as Section[]).filter((one) => !isGlobus(one)).map((one) =>
    one.place.kind === "subject" ? { ...one, notes: [line(60, "Neu"), line(61, "Neu 2")] } : one
  );
  renew();
  await vi.waitFor(() => expect(rows()[0]).toEqual(["Erdkunde", "2 Zeilen"]));
  expect(openRows()).toEqual(["Mathe", "1a Geografie"]);
  expect(row("1a Geografie").contains(field())).toBe(true);
  expect(field()!.value).toBe("Globus, neu");
  // Closed by the teacher, the row says why no other line can be changed.
  await toggle("1a Geografie");
  expect(rows()[3]).toEqual(["1a Geografie", "Du schreibst hier gerade"]);
  await toggle("1a Geografie");
  expect(field()!.value).toBe("Globus, neu");
});

test("the only subject and the only class are open, and stay so when another one comes", async () => {
  await show(null);
  expect(openRows()).toEqual(["Geografie", "8b Geografie"]);
  sections = [
    ...normal,
    { place: { kind: "subject", name: "Mathe" }, notes: [] },
    { place: { kind: "class", class: 2 }, notes: [] },
  ];
  renew();
  await vi.waitFor(() => expect(rows().length).toBe(4));
  expect(openRows()).toEqual(["Geografie", "8b Geografie"]);
});

test("the teacher writes, changes and deletes lines", async () => {
  await show();
  fireEvent.click(button("Zeile ergänzen: 8b Geografie"));
  write("Laute Klasse");
  fireEvent.click(button("Speichern"));
  await vi.waitFor(() => expect(field()).toBeNull());
  fireEvent.click(button("Ändern: Ziel: Orte angeben"));
  expect(field()!.value).toBe("Ziel: Orte angeben");
  write("Ziel: Karten lesen");
  fireEvent.click(button("Speichern"));
  await vi.waitFor(() => expect(field()).toBeNull());
  fireEvent.click(button("Löschen: Buch: Terra 8"));
  await vi.waitFor(() => expect(calls.length).toBe(3));
  expect(calls).toEqual([
    ["write_note", { place: group, replaces: null, text: "Laute Klasse" }],
    ["write_note", { place: globe, replaces: 3, text: "Ziel: Karten lesen" }],
    ["delete_note", { note: 2 }],
  ]);
});

test("a text stays when it could not be stored or its line is gone", async () => {
  await show();
  fireEvent.click(button("Ändern: Ziel: Orte angeben"));
  write("Ziel: Karten lesen");
  refusal = { kind: "notesFull" };
  fireEvent.click(button("Speichern"));
  expect((await screen.findByRole("alert")).textContent).toMatch(/^Hier ist kein Platz mehr/);
  expect(field()!.value).toBe("Ziel: Karten lesen");
  // The agent has deleted the whole series meanwhile.
  sections = normal.slice(0, 3);
  renew();
  await vi.waitFor(() => expect(screen.queryByText("Buch: Terra 8")).toBeTruthy());
  await vi.waitFor(() =>
    expect(section("Unterrichtssequenz „Globus“").queryAllByRole("listitem")).toEqual([])
  );
  expect(field()!.value).toBe("Ziel: Karten lesen");
  fireEvent.click(button("Abbrechen"));
  expect(titles()).not.toContain("Unterrichtssequenz „Globus“");
});

test("a full place takes no more lines", async () => {
  const notes = Array.from({ length: 15 }, (_, id) => line(id, `Zeile ${id}`));
  sections = [{ place: { kind: "teacher" }, notes }];
  await show(null);
  expect(screen.queryByRole("button", { name: /^Zeile ergänzen/ })).toBeNull();
  expect(screen.getByText("Hier ist kein Platz mehr für eine neue Zeile.")).toBeTruthy();
});

test("asks for the subject of a class and can change it", async () => {
  sections = normal.filter(({ place }) => place.kind !== "subject");
  await show();
  expect(button("Speichern").disabled).toBe(true);
  write("Geografie");
  sections = normal;
  fireEvent.click(button("Speichern"));
  fireEvent.click(await screen.findByRole("button", { name: "Anderes Fach" }));
  write("Erdkunde");
  fireEvent.click(button("Speichern"));
  await vi.waitFor(() => expect(field()).toBeNull());
  expect(calls).toEqual([
    ["set_subject", { class: 7, name: "Geografie" }],
    ["set_subject", { class: 7, name: "Erdkunde" }],
  ]);
});

const remark = (day: number, text: string): Remark => ({
  lesson: { kind: "program", id: day },
  class: 7,
  day: `2027-01-${`${day}`.padStart(2, "0")}`,
  begins: "08:00",
  text,
});
const sentences = () => section("Wie die Stunden liefen").queryAllByRole("listitem");

test("shows how the lessons went, and the teacher changes and deletes a sentence", async () => {
  remarks = Array.from({ length: 12 }, (_, index) => remark(12 - index, `Satz ${12 - index}`));
  await show();
  await vi.waitFor(() => expect(sentences().length).toBe(10));
  expect(sentences()[0].textContent).toBe("Di., 12. Jan. 2027: Satz 12");
  fireEvent.click(button("2 frühere Sätze zeigen"));
  expect(sentences().length).toBe(12);

  fireEvent.click(button("Ändern: Satz 11"));
  const changing = () => section("Wie die Stunden liefen").queryByRole("textbox");
  expect(field()!.value).toBe("Satz 11");
  write("Aufgabe 3 fehlt noch.");
  refusal = { kind: "calendarUnavailable" };
  fireEvent.click(button("Speichern"));
  // What was written stays there.
  await section("Wie die Stunden liefen").findByRole("alert");
  expect(field()!.value).toBe("Aufgabe 3 fehlt noch.");
  refusal = null;
  calls = [];
  fireEvent.click(button("Speichern"));
  await vi.waitFor(() => expect(changing()).toBeNull());
  const changed = remark(11, "Aufgabe 3 fehlt noch.");
  expect(calls).toEqual([["write_remark", { remark: changed }]]);

  calls = [];
  fireEvent.click(button("Löschen: Satz 12"));
  await vi.waitFor(() =>
    expect(calls).toEqual([["delete_remark", { lesson: remark(12, "").lesson }]])
  );
});

test("the memory works without the calendar", async () => {
  remarks = null;
  await show();
  const broken = section("Wie die Stunden liefen");
  await broken.findByRole("alert");
  expect(broken.queryByText(/Der Agent kennt|Nach einer Stunde/)).toBeNull();
  expect(screen.getAllByRole("alert").length).toBe(1);
  expect(section("Unterrichtssequenz „Globus“").getByRole("listitem").textContent)
    .toMatch(/Ziel: Orte angeben/);
});

test("the settings have no sentences about lessons", async () => {
  remarks = [remark(1, "Gut.")];
  await show(null);
  expect(screen.queryByRole("region", { name: "Wie die Stunden liefen" })).toBeNull();
});

test("the answer to an earlier question does not come back", async () => {
  await show();
  const refused = () => Promise.reject<never>({ kind: "failed" });
  for (const [round, isRefused] of [false, true].entries()) {
    let answer = () => {};
    const asked = new Promise<void>((done) => answer = done);
    sections = asked.then(() => isRefused ? refused() : normal);
    remarks = asked.then(() => isRefused ? refused() : [remark(1, "Alt.")]);
    renew();
    sections = [{ place: { kind: "teacher" }, notes: [line(1, `Zeile ${round}`)] }];
    remarks = [remark(2, `Satz ${round}`)];
    renew();
    await screen.findByText(`Zeile ${round}`);
    await vi.waitFor(() => expect(sentences()[0]?.textContent).toMatch(`Satz ${round}`));
    await act(() => Promise.resolve(answer()));
    expect(section("Über dich").getByRole("listitem").textContent).toMatch(`Zeile ${round}`);
    expect(sentences().map((one) => one.textContent)).toEqual([`Sa., 2. Jan. 2027: Satz ${round}`]);
    expect(screen.queryByRole("alert")).toBeNull();
  }
});

test("says which lines and sentences would be lost with the page", async () => {
  const lesson = { kind: "weekly" as const, id: 1, day: "2027-01-11" };
  remarks = [{ lesson, class: 7, day: "2027-01-11", begins: "08:00", text: "Lief gut." }];
  const unfinished = new Set<string>();
  render(
    <Unfinished value={unfinished}>
      <Notes classId={7} classNames={new Map()} areas={new Set()} chats={[]} talk={null} />
    </Unfinished>,
  );
  fireEvent.click(await screen.findByRole("button", { name: "Zeile ergänzen: Über dich" }));
  expect(unfinished.size).toBe(0);
  write("Realschule");
  expect(unfinished.size).toBe(1);
  fireEvent.click(button("Abbrechen"));
  expect(unfinished.size).toBe(0);
  const sentences = within(await screen.findByRole("region", { name: "Wie die Stunden liefen" }));
  fireEvent.click(await sentences.findByRole("button", { name: /^Ändern/ }));
  expect(unfinished.size).toBe(1);
  // Each one counts for itself.
  fireEvent.click(button("Zeile ergänzen: Über dich"));
  fireEvent.change(screen.getByLabelText("Neue Zeile"), { target: { value: "Realschule" } });
  expect(unfinished.size).toBe(2);
  fireEvent.click(section("Über dich").getByRole("button", { name: "Abbrechen" }));
  expect(unfinished.size).toBe(1);
  cleanup();
  expect(unfinished.size).toBe(0);
});

/** Another task of the teacher, with one project. */
const ofArea = (id: number): Section[] => [
  { place: { kind: "class", class: id }, notes: [] },
  { place: { kind: "series", class: id, name: "Kurswahl" }, notes: [line(90, "Briefe sind raus")] },
];

test("an area has projects, but no subject and no lessons", async () => {
  sections = [{ place: { kind: "teacher" }, notes: [line(3, "Gymnasium")] }, ...ofArea(9)];
  await show(9, new Map([[9, "Oberstufe"]]), new Set([9]));
  expect(titles()).toEqual(["Über dich", "Oberstufe", "Projekt „Kurswahl“"]);
  expect(section("Oberstufe").getByText(/^Zum Beispiel was zu dieser Aufgabe gehört/)).toBeTruthy();
  expect(screen.getByText(/in jedem Chat dieses Bereichs/)).toBeTruthy();
  expect(screen.queryByText("Welches Fach hat die Klasse?")).toBeNull();
  expect(field()).toBeNull();
});

test("the settings have the areas apart from the classes", async () => {
  sections = [
    { place: { kind: "teacher" }, notes: [] },
    { place: { kind: "class", class: 7 }, notes: [line(1, "Laut")] },
    ...ofArea(9),
  ];
  await show(null, new Map([[7, "8b Geografie"], [9, "Oberstufe"]]), new Set([9]));
  expect(titles()).toEqual(["Über dich", "Klassen", "Bereiche"]);
  expect(section("Bereiche").getByText("1 Projekt")).toBeTruthy();
  expect(rows().map(([name]) => name)).toEqual(["8b Geografie", "Oberstufe"]);
});
