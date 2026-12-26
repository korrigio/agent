import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import { cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import type {
  ClassCurricula_Serialize as ClassCurricula,
  Curriculum_Serialize as Curriculum,
  CurriculumProblem,
  OfficialList,
  OfficialProblem,
} from "./bindings.ts";
import { CurriculumPage } from "./CurriculumPage.tsx";
import { explainOfficial } from "./OfficialCurricula.tsx";

const LIST: OfficialList = {
  number: 4,
  host: "kultus.hessen.de",
  documents: [
    { title: "Leitfaden Physik", about: [], fits: false },
    { title: "Kerncurriculum Physik (alt)", about: ["Gymnasium", "bis 2030"], fits: true },
    { title: "Kerncurriculum Physik (neu)", about: ["Gymnasium"], fits: true },
  ],
  outOfReach: [],
};
const loaded: Curriculum = {
  id: 9,
  title: "Kerncurriculum Physik (neu)",
  subject: "Physik",
  state: "HE",
  school: "Gymnasium",
  added: "2026-12-26",
  hasText: true,
  address: "https://kultus.hessen.de/physik.pdf",
  classes: [7],
};

let known: ClassCurricula;
let calls: [string, unknown][];
let found: OfficialList | Promise<OfficialList>;
let refusal: CurriculumProblem | null;
let loading: Promise<number>;

beforeEach(() => {
  Element.prototype.scrollIntoView = () => Promise.resolve();
  known = {
    school: "Gymnasium",
    year: 8,
    subject: "Physik",
    lower: null,
    upper: null,
    all: [],
    isDue: false,
    lowerSearch: "possible",
    upperSearch: "possible",
  };
  calls = [];
  found = LIST;
  refusal = null;
  loading = Promise.resolve(9);
  mockIPC((command, input) => {
    if (command === "watch_drops") return null;
    if (command === "read_curricula") return structuredClone(known);
    calls.push([command, input]);
    if (refusal) return Promise.reject(refusal);
    if (command === "find_official_curricula") return found;
    return command === "add_official_curriculum" ? loading : null;
  });
});

afterEach(() => {
  cleanup();
  clearMocks();
  vi.restoreAllMocks();
});

const button = (name: string | RegExp) => screen.getByRole<HTMLButtonElement>("button", { name });
const titles = () =>
  within(screen.getByRole("list", { name: "Gefundene Lehrpläne" })).queryAllByRole("listitem")
    .map((item) => item.getAttribute("aria-label"));

async function show(state: "HE" | "BY" | null = "HE") {
  render(
    <CurriculumPage
      classId={7}
      classNames={new Map([[7, "8a"]])}
      state={state}
      onSettings={() => {}}
    />,
  );
  await screen.findByRole("heading", { name: "Lehrplan" });
}

const find = () => fireEvent.click(button("Auf der Seite von Hessen suchen"));

test("shows what fits, and the teacher chooses between the old and the new one", async () => {
  await show();
  // Nothing is asked before the teacher wants it.
  expect(calls).toEqual([]);
  find();
  await screen.findByText(/Die App wählt nicht für dich/);
  expect(calls).toEqual([["find_official_curricula", { class: 7, level: "lower" }]]);
  expect(titles()).toEqual(["Kerncurriculum Physik (alt)", "Kerncurriculum Physik (neu)"]);
  expect(screen.getByText("bis 2030")).toBeTruthy();
  // The way by hand stays.
  expect(button("Datei auswählen").disabled).toBe(false);

  let end = (_: number) => {};
  loading = new Promise((resolve) => end = resolve);
  fireEvent.click(button("Laden: Kerncurriculum Physik (neu)"));
  await screen.findByText(/lädt den Lehrplan von kultus\.hessen\.de/);
  expect(button("Laden: Kerncurriculum Physik (alt)").disabled).toBe(true);
  // The number is the one in the whole list.
  expect(calls[1]).toEqual([
    "add_official_curriculum",
    { class: 7, level: "lower", list: 4, document: 2 },
  ]);
  known.all = [loaded];
  known.lower = 9;
  end(9);
  expect((await screen.findByRole<HTMLInputElement>("textbox", { name: "Titel" })).value)
    .toBe(loaded.title);
  fireEvent.click(button("Abbrechen"));
  fireEvent.click(button("Geladen von kultus.hessen.de"));
  await vi.waitFor(() => expect(calls.at(-1)).toEqual(["open_link", { address: loaded.address }]));
});

test("names what fits but cannot be loaded", async () => {
  // Two of them can have the same name.
  const outOfReach = ["Physik (V2)", "Physik (V2)"];
  found = { ...LIST, outOfReach };
  await show();
  find();
  const names = await screen.findByRole("list", { name: "Kann die App nicht laden" });
  expect(within(names).getAllByText("Physik (V2)")).toHaveLength(2);
  expect(titles()).toHaveLength(2);
  // Then the subject is right, and only the app cannot load it.
  found = { ...LIST, documents: [], outOfReach };
  find();
  await screen.findByText(/steht nichts, was die App für diese Klasse laden kann/);
  expect(screen.queryByText(/heißt das Fach dort anders/)).toBeNull();
});

test("everything in the list is one click away, also when nothing fits", async () => {
  found = {
    ...LIST,
    documents: LIST.documents.map((one) => ({ ...one, fits: false })),
  };
  await show();
  find();
  await screen.findByText(/steht nichts, was zu Schulart, Jahrgangsstufe und Fach passt/);
  expect(titles()).toEqual([]);
  expect(screen.queryByText(/die App kann es nicht laden/)).toBeNull();
  fireEvent.click(button("Alle 3 Dokumente dieser Liste zeigen"));
  expect(titles()).toHaveLength(3);
  expect(screen.queryByRole("button", { name: /Dokumente dieser Liste/ })).toBeNull();
});

test("a late list is not shown for another level", async () => {
  let end = (_: OfficialList) => {};
  found = new Promise((resolve) => end = resolve);
  await show();
  find();
  await screen.findByText("Die App liest die Liste von Hessen …");
  fireEvent.click(screen.getByRole("radio", { name: /Oberstufe/ }));
  end(LIST);
  await new Promise((resolve) => setTimeout(resolve, 20));
  expect(screen.queryByRole("list", { name: "Gefundene Lehrpläne" })).toBeNull();
  expect(button("Auf der Seite von Hessen suchen").disabled).toBe(false);
});

test("says why there is nothing, and the way by hand stays", async () => {
  await show();
  const problems: OfficialProblem[] = [
    "byHand",
    "incomplete",
    "busy",
    "offline",
    "refused",
    "changed",
    "noSubject",
    "outdated",
    "noPdf",
  ];
  expect(new Set(problems.map(explainOfficial)).size).toBe(problems.length);
  for (const problem of problems) {
    refusal = { kind: "official", detail: problem };
    find();
    expect((await screen.findByText(explainOfficial(problem))).closest("[role=alert]"))
      .toBeTruthy();
    expect(button("Datei auswählen").disabled).toBe(false);
    expect(button("Seite für Hessen öffnen").disabled).toBe(false);
  }
});

test("offers no search that cannot work", async () => {
  known.lowerSearch = "incomplete";
  known.upperSearch = "byHand";
  await show();
  expect(screen.getByText(/Gib oben Schulart und Fach an/)).toBeTruthy();
  expect(screen.queryByRole("button", { name: /suchen/ })).toBeNull();
  fireEvent.click(screen.getByRole("radio", { name: /Oberstufe/ }));
  expect(screen.queryByText(/Gib oben Schulart und Fach an/)).toBeNull();
  expect(screen.queryByText("Oder füge die Datei selbst hinzu:")).toBeNull();
  expect(button("Datei auswählen").disabled).toBe(false);
});
