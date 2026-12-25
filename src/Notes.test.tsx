import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import { cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import type { Place, Problem, Section } from "./bindings.ts";
import { Notes } from "./Notes.tsx";

const line = (id: number, text: string, byTeacher = false) => ({ id, text, byTeacher });
const group: Place = { kind: "class", class: 7 };
const globe: Place = { kind: "series", class: 7, name: "Globus" };
const normal: Section[] = [
  { place: { kind: "teacher" }, notes: [line(1, "Gymnasium in Bayern", true)] },
  { place: { kind: "subject", name: "Geografie" }, notes: [line(2, "Buch: Terra 8")] },
  { place: group, notes: [] },
  { place: globe, notes: [line(3, "Ziel: Orte angeben")] },
];

let sections: Section[];
let calls: [string, unknown][];
let refusal: Problem | null;

beforeEach(() => {
  sections = normal;
  calls = [];
  refusal = null;
  mockIPC((command, input) => {
    if (command === "read_notes") return sections;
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

async function show(classId: number | null = 7) {
  const names = new Map([[7, "8b Geografie"], [2, "10c Mathe"]]);
  render(<Notes classId={classId} classNames={names} chats={[]} talk={null} />);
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
  ]);
  expect(section("Über dich").getByRole("listitem").textContent).toMatch(/Bayern von dir/);
  expect(section("Fach Geografie").getByRole("listitem").textContent).not.toMatch(/von dir/);
  expect(section("8b Geografie").getByText(/Prüfungstermine gehören in den Kalender/)).toBeTruthy();
});

test("shows everything there is, with the class of each series", async () => {
  await show(null);
  expect(titles().at(-1)).toBe("8b Geografie: Unterrichtssequenz „Globus“");
  // The subject belongs to a class and is chosen there.
  expect(screen.queryByRole("button", { name: "Anderes Fach" })).toBeNull();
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
