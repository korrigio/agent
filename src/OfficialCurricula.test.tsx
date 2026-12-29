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
const row = (title: string) =>
  within(
    screen.getAllByRole("listitem").find((item) =>
      item.closest(".official") && item.getAttribute("aria-label")?.endsWith(title)
    )!,
  );
const titles = () =>
  within(screen.getByRole("list", { name: "Gefundene Lehrpläne" })).queryAllByRole("listitem")
    .map((item) => item.getAttribute("aria-label"));

const pageOf = (state: "HE" | "BY" | null) => (
  <CurriculumPage
    classId={7}
    classNames={new Map([[7, "8a"]])}
    state={state}
    onSettings={() => {}}
  />
);

async function show(state: "HE" | "BY" | null = "HE") {
  const page = render(pageOf(state));
  await screen.findByRole("heading", { level: 2 });
  return page;
}

/** With the curriculum that was loaded the choice is over. This begins it again. */
const chooseOther = async () => {
  await screen.findByRole("heading", { name: "Lehrplan" });
  const last = () => screen.getAllByRole("button", { name: "Anderen Lehrplan wählen" }).at(-1)!;
  fireEvent.click(last());
};
const fromMenu = (title: string, entry: string) => {
  fireEvent.click(button(`Mehr: ${title}`));
  fireEvent.click(screen.getByRole("menuitem", { name: entry }));
};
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
  // Its own row says what happens, not a place that the teacher may not see.
  await row("(neu)").findByText(/lädt den Lehrplan von kultus\.hessen\.de/);
  expect(screen.getAllByText(/lädt den Lehrplan/)).toHaveLength(1);
  expect(button("Lädt: Kerncurriculum Physik (neu)").disabled).toBe(true);
  expect(screen.getAllByText("Lädt …")).toHaveLength(1);
  expect(screen.getAllByText("Laden")).toHaveLength(1);
  expect(button("Laden: Kerncurriculum Physik (alt)").disabled).toBe(true);
  expect(button("Auf der Seite von Hessen suchen").disabled).toBe(true);
  // The number is the one in the whole list.
  expect(calls[1]).toEqual([
    "add_official_curriculum",
    { class: 7, level: "lower", list: 4, document: 2 },
  ]);
  known.all = [loaded];
  known.lower = 9;
  end(9);
  // Now nothing is left to do, and the page shows only what counts.
  await screen.findByRole("heading", { name: "Lehrplan" });
  expect(screen.getByText("Der Agent nutzt diesen Lehrplan")).toBeTruthy();
  expect(screen.queryByRole("list", { name: "Gefundene Lehrpläne" })).toBeNull();
  // It has a good title already, so nothing looks as if the teacher still had to save.
  expect(screen.queryByRole("textbox", { name: "Titel" })).toBeNull();
  await vi.waitFor(() => expect(screen.queryByText(/lädt den Lehrplan/)).toBeNull());
  fireEvent.click(button("Geladen von kultus.hessen.de"));
  await vi.waitFor(() => expect(calls.at(-1)).toEqual(["open_link", { address: loaded.address }]));

  // The list is still there, and says which one it is.
  await chooseOther();
  expect(row("(neu)").getByText("Gilt jetzt in dieser Klasse")).toBeTruthy();
  expect(row("(neu)").queryByRole("button")).toBeNull();
  expect(button("Laden: Kerncurriculum Physik (alt)").disabled).toBe(false);
  fireEvent.click(button("Abbrechen"));

  // Only the one that counts says so.
  known.lower = null;
  fromMenu("Kerncurriculum Physik (neu)", "Herausnehmen");
  await vi.waitFor(() => expect(button("Laden: Kerncurriculum Physik (neu)")).toBeTruthy());
  expect(screen.queryByText(/^Gilt jetzt/)).toBeNull();
});

test("a refusal stands in the row, and goes when the next one is loaded", async () => {
  await show();
  find();
  await screen.findByText(/Die App wählt nicht für dich/);
  refusal = { kind: "official", detail: "noPdf" };
  fireEvent.click(button("Laden: Kerncurriculum Physik (alt)"));
  expect((await row("(alt)").findByRole("alert")).textContent).toBe(explainOfficial("noPdf"));
  expect(screen.getAllByRole("alert")).toHaveLength(1);
  refusal = null;
  loading = new Promise(() => {});
  fireEvent.click(button("Laden: Kerncurriculum Physik (neu)"));
  await row("(neu)").findByText(/lädt den Lehrplan/);
  expect(screen.queryByRole("alert")).toBeNull();
});

test("a refusal that was seen does not appear somewhere else when its row goes", async () => {
  known.year = 10;
  const page = await show();
  const refuse = async () => {
    find();
    await screen.findByText(/Die App wählt nicht für dich/);
    refusal = { kind: "official", detail: "noPdf" };
    fireEvent.click(button("Laden: Kerncurriculum Physik (alt)"));
    await row("(alt)").findByRole("alert");
    refusal = null;
  };
  const isGone = async () => {
    await vi.waitFor(() =>
      expect(screen.queryByRole("list", { name: "Gefundene Lehrpläne" })).toBeNull()
    );
    expect(screen.queryByRole("alert")).toBeNull();
  };
  await refuse();
  fireEvent.click(screen.getByRole("radio", { name: /Oberstufe/ }));
  await isGone();
  // Its row still has it.
  fireEvent.click(screen.getByRole("radio", { name: /Sekundarstufe I/ }));
  expect(row("(alt)").getByRole("alert")).toBeTruthy();
  find();
  await isGone();
  await refuse();
  known.subject = "Chemie";
  fireEvent.change(screen.getByRole("textbox", { name: "Fach" }), { target: { value: "Chemie" } });
  fireEvent.click(button("Speichern"));
  await isGone();
  await refuse();
  page.rerender(pageOf("BY"));
  await isGone();
});

test("says what happens also when the row is not there any more", async () => {
  known.year = 10;
  let refuse = (_: CurriculumProblem) => {};
  loading = new Promise((_, reject) => refuse = reject);
  await show();
  find();
  await screen.findByText(/Die App wählt nicht für dich/);
  fireEvent.click(button("Alle 3 Dokumente dieser Liste zeigen"));
  fireEvent.click(button("Laden: Leitfaden Physik"));
  await row("Leitfaden Physik").findByText(/lädt den Lehrplan/);
  fireEvent.click(screen.getByRole("radio", { name: /Oberstufe/ }));
  expect(screen.queryByRole("list", { name: "Gefundene Lehrpläne" })).toBeNull();
  expect(screen.getByText(/lädt den Lehrplan/)).toBeTruthy();
  // The app cannot search until it is finished.
  expect(button("Auf der Seite von Hessen suchen").disabled).toBe(true);
  // Back at its level the row is there again, although it does not fit.
  fireEvent.click(screen.getByRole("radio", { name: /Sekundarstufe I/ }));
  expect(row("Leitfaden Physik").getByText(/lädt den Lehrplan/)).toBeTruthy();
  fireEvent.click(screen.getByRole("radio", { name: /Oberstufe/ }));
  refuse({ kind: "official", detail: "offline" });
  expect((await screen.findByRole("alert")).textContent).toBe(explainOfficial("offline"));
  // It does not belong to a row of another list.
  found = { ...LIST, number: 5 };
  find();
  await screen.findByRole("list", { name: "Gefundene Lehrpläne" });
  expect(titles()).toHaveLength(2);
  expect(within(screen.getByRole("list", { name: "Gefundene Lehrpläne" })).queryByRole("alert"))
    .toBeNull();
});

test("only the row of the one that counts says so, whatever is loaded after it", async () => {
  known.year = 10;
  const counts = () => screen.queryAllByText(/^Gilt jetzt/).map((one) => one.textContent);
  const load = async (title: string, id: number) => {
    known.all = [...known.all, { ...loaded, id, title }];
    known.upper = id;
    loading = Promise.resolve(id);
    fireEvent.click(button(`Laden: ${title}`));
    await chooseOther();
    await row(title).findByText("Gilt jetzt für die Oberstufe");
    await vi.waitFor(() => expect(screen.queryByText(/lädt den Lehrplan/)).toBeNull());
  };
  await show();
  fireEvent.click(screen.getByRole("radio", { name: /Oberstufe/ }));
  find();
  await screen.findByText(/Die App wählt nicht für dich/);
  await load("Kerncurriculum Physik (alt)", 9);
  await load("Kerncurriculum Physik (neu)", 10);
  expect(counts()).toHaveLength(1);
  // Another one is chosen below.
  known.upper = 9;
  fireEvent.click(button("Für die Oberstufe verwenden: Kerncurriculum Physik (alt)"));
  await chooseOther();
  await row("(alt)").findByText("Gilt jetzt für die Oberstufe");
  expect(counts()).toHaveLength(1);
  // At the same place of a new list can be another document.
  found = { ...LIST, number: 5 };
  find();
  await vi.waitFor(() => expect(button("Laden: Kerncurriculum Physik (alt)").disabled).toBe(false));
  expect(counts()).toHaveLength(0);
  await load("Kerncurriculum Physik (alt)", 11);
  // While the next one is loading, it still counts.
  loading = new Promise(() => {});
  fireEvent.click(button("Laden: Kerncurriculum Physik (neu)"));
  await row("(neu)").findByText("Lädt …");
  expect(row("(alt)").getByText("Gilt jetzt für die Oberstufe")).toBeTruthy();
});

test("says for which level a loaded one counts while one of the lower years still does", async () => {
  known.year = 11;
  known.lower = 3;
  known.all = [{ ...loaded, id: 3, title: "Alter Lehrplan" }];
  await show();
  find();
  await screen.findByText(/Die App wählt nicht für dich/);
  known.all = [...known.all, loaded];
  known.upper = 9;
  fireEvent.click(button("Laden: Kerncurriculum Physik (neu)"));
  await chooseOther();
  expect(await row("(neu)").findByText("Gilt jetzt für die Oberstufe")).toBeTruthy();
});

test("can load while the teacher writes about another one", async () => {
  known.all = [{ ...loaded, id: 3, title: "Alter Lehrplan" }];
  await show();
  find();
  await screen.findByText(/Die App wählt nicht für dich/);
  fromMenu("Alter Lehrplan", "Umbenennen");
  expect(button("Datei auswählen").disabled).toBe(true);
  expect(button("Laden: Kerncurriculum Physik (neu)").disabled).toBe(false);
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
  known.year = 10;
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
  known.year = 10;
  known.lowerSearch = "incomplete";
  known.upperSearch = "byHand";
  await show();
  expect(screen.getByText(/Gib oben Schulart und Fach an/)).toBeTruthy();
  expect(screen.queryByRole("button", { name: /suchen/ })).toBeNull();
  expect(button("Datei auswählen").closest("details")!.open).toBe(false);
  fireEvent.click(screen.getByRole("radio", { name: /Oberstufe/ }));
  expect(screen.queryByText(/Gib oben Schulart und Fach an/)).toBeNull();
  // Then the way by hand is open, because there is no other.
  expect(button("Datei auswählen").closest("details")!.open).toBe(true);
  expect(button("Datei auswählen").disabled).toBe(false);
});

test("a search goes on while the teacher looks at what counts, and says why it failed", async () => {
  known.lower = 9;
  known.all = [loaded];
  let refuse = (_: CurriculumProblem) => {};
  found = new Promise((_, reject) => refuse = reject);
  await show();
  await chooseOther();
  // Nothing else on the page is as strong as the search.
  expect(document.querySelectorAll("button.primary")).toHaveLength(1);
  find();
  await screen.findByText("Die App liest die Liste von Hessen …");
  fireEvent.click(button("Abbrechen"));
  await chooseOther();
  // The app takes only one search at a time.
  expect(button("Auf der Seite von Hessen suchen").disabled).toBe(true);
  fireEvent.click(button("Abbrechen"));
  refuse({ kind: "official", detail: "offline" });
  await screen.findByText(explainOfficial("offline"));
  expect(screen.queryByRole("alert")).toBeNull();
  await chooseOther();
  expect(screen.getByRole("alert").textContent).toBe(explainOfficial("offline"));
});

test("a document that is loading says how far it is, also when the teacher goes back", async () => {
  known.lower = 3;
  known.all = [{ ...loaded, id: 3, title: "Alter Lehrplan" }];
  let refuse = (_: CurriculumProblem) => {};
  loading = new Promise((_, reject) => refuse = reject);
  await show();
  await chooseOther();
  find();
  await screen.findByText(/Die App wählt nicht für dich/);
  fireEvent.click(button("Laden: Kerncurriculum Physik (neu)"));
  await row("(neu)").findByText(/lädt den Lehrplan/);
  fireEvent.click(button("Abbrechen"));
  expect(screen.getByRole("status").textContent).toMatch(/lädt den Lehrplan/);
  refuse({ kind: "official", detail: "offline" });
  expect((await screen.findByRole("alert")).textContent).toBe(explainOfficial("offline"));
  // Taking another one ends it.
  await chooseOther();
  fireEvent.click(button("Abbrechen"));
  expect(screen.queryByRole("alert")).toBeNull();
});
