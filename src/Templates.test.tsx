import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import { cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import type { Problem, Template_Serialize as Template, TemplateProblem } from "./bindings.ts";
import { Items } from "./Items.tsx";
import { Templates } from "./Templates.tsx";

const sheet: Template = {
  id: 3,
  name: "Arbeitsblatt",
  purpose: "Für die Unterstufe",
  kind: "word",
  picture: "data:image/jpeg;base64,AAAA",
};
const slides: Template = { id: 5, name: "Folien", purpose: "", kind: "powerPoint", picture: null };

let templates: Template[];
let calls: [string, unknown][];
/** What the file that the teacher chooses becomes. */
let added: Template | null | Promise<Template | null>;
/** The list cannot be read. */
let isUnreadable: boolean;
let scrolledTo: string[];
let refusal: Problem | TemplateProblem | null;

beforeEach(() => {
  templates = [sheet, slides];
  calls = [];
  added = null;
  refusal = null;
  // jsdom has no layout to scroll in.
  scrolledTo = [];
  Element.prototype.scrollIntoView = function () {
    scrolledTo.push(this.className);
    return Promise.resolve();
  };
  isUnreadable = false;
  mockIPC(async (command, input) => {
    if (command === "read_templates") {
      return isUnreadable ? Promise.reject({ kind: "historyUnavailable" }) : templates;
    }
    calls.push([command, input]);
    if (refusal) return Promise.reject(refusal);
    if (command !== "add_template") return null;
    const one = await added;
    if (one) templates = [...templates, one];
    return one;
  });
  vi.spyOn(console, "error").mockImplementation(() => {});
});

afterEach(() => {
  cleanup();
  clearMocks();
  vi.restoreAllMocks();
});

const button = (name: string) => screen.getByRole<HTMLButtonElement>("button", { name });
const field = (name: string) => screen.queryByRole<HTMLInputElement>("textbox", { name });
const write = (name: string, value: string) =>
  fireEvent.change(field(name)!, { target: { value } });

async function show() {
  render(<Templates />);
  await vi.waitFor(() => expect(button("Vorlage hinzufügen").disabled).toBe(false));
}

test("shows each template with its first page and what it is for", async () => {
  await show();
  const [first, second] = screen.getAllByRole("listitem").map((item) => within(item));
  expect(first.getByRole("heading").textContent).toBe("Arbeitsblatt");
  expect(first.getByAltText("Erste Seite: Arbeitsblatt").getAttribute("src")).toBe(sheet.picture);
  expect(first.getByText("Für die Unterstufe")).toBeTruthy();
  expect(second.queryByRole("img")).toBeNull();
  expect(second.getByText(/kann die erste Seite nicht zeigen/)).toBeTruthy();
  expect(second.getByText(/Schreib dazu, wofür/)).toBeTruthy();
});

test("the teacher adds a template and says what it is for", async () => {
  templates = [];
  let read = (_: Template) => {};
  added = new Promise((resolve) => read = resolve);
  await show();
  expect(screen.queryByRole("list")).toBeNull();
  fireEvent.click(button("Vorlage hinzufügen"));
  expect((await screen.findByRole("status")).textContent).toMatch(/^Wähle eine Datei/);
  expect(button("Vorlage hinzufügen").disabled).toBe(true);
  read({ ...sheet, purpose: "" });
  await vi.waitFor(() => expect(field("Name")?.value).toBe("Arbeitsblatt"));
  // React scrolls a moment after the field is there.
  await vi.waitFor(() => expect(scrolledTo).toEqual(["template-text"]));
  await vi.waitFor(() => expect(screen.queryByRole("status")).toBeNull());
  // First the one is finished.
  expect(button("Vorlage hinzufügen").disabled).toBe(true);
  write("Name", " ");
  expect(button("Speichern").disabled).toBe(true);
  write("Name", "Blatt");
  write("Wofür ist sie?", "Für alle Blätter");
  fireEvent.click(button("Speichern"));
  await vi.waitFor(() => expect(field("Name")).toBeNull());
  expect(calls).toEqual([
    ["add_template", {}],
    ["change_template", { template: 3, name: "Blatt", purpose: "Für alle Blätter" }],
  ]);
});

test("a new template can be described when the list cannot be read again", async () => {
  await show();
  added = { ...sheet, id: 9, name: "Neu" };
  isUnreadable = true;
  fireEvent.click(button("Vorlage hinzufügen"));
  await vi.waitFor(() => expect(field("Name")?.value).toBe("Neu"));
  expect(screen.getByRole("alert").textContent).toMatch(/lassen sich nicht laden/);
  fireEvent.click(button("Abbrechen"));
  expect(button("Vorlage hinzufügen").disabled).toBe(false);
});

test("nothing happens when the teacher chooses no file", async () => {
  await show();
  fireEvent.click(button("Vorlage hinzufügen"));
  await vi.waitFor(() => expect(calls.length).toBe(1));
  await vi.waitFor(() => expect(screen.queryByRole("status")).toBeNull());
  expect(field("Name")).toBeNull();
  expect(screen.queryByRole("alert")).toBeNull();
});

const REFUSALS: [TemplateProblem, RegExp][] = [
  [{ kind: "wrongKind" }, /Word oder PowerPoint, ohne Makros/],
  [{ kind: "tooLarge" }, /höchstens 20 MB/],
  [{ kind: "tooMany" }, /Mehr als 15 Vorlagen/],
  [{ kind: "locked" }, /Ein Passwort schützt/],
  [{ kind: "damaged" }, /kann mit dieser Datei nicht arbeiten/],
  [{ kind: "unreadable" }, /gibt diese Datei nicht her/],
  [{ kind: "app", detail: { kind: "noSpace" } }, /nicht genug Platz/],
];
test.each(REFUSALS)("says why a file is no template: %o", async (problem, words) => {
  await show();
  refusal = problem;
  fireEvent.click(button("Vorlage hinzufügen"));
  expect((await screen.findByRole("alert")).textContent).toMatch(words);
  expect(screen.getAllByRole("listitem").length).toBe(2);
  expect(button("Vorlage hinzufügen").disabled).toBe(false);
});

test("a text stays when it could not be stored", async () => {
  await show();
  fireEvent.click(button("Ändern: Arbeitsblatt"));
  expect(field("Wofür ist sie?")!.value).toBe("Für die Unterstufe");
  write("Name", "Blatt");
  refusal = { kind: "failed" };
  fireEvent.click(button("Speichern"));
  await screen.findByRole("alert");
  expect(field("Name")!.value).toBe("Blatt");
  fireEvent.click(button("Abbrechen"));
  expect(screen.getByRole("heading", { name: "Arbeitsblatt" })).toBeTruthy();
});

test("a template is only deleted after a question", async () => {
  await show();
  fireEvent.click(button("Löschen: Folien"));
  expect(screen.getByRole("alert").textContent).toMatch(/Deine eigene Datei .* bleiben/);
  fireEvent.click(button("Behalten"));
  expect(calls).toEqual([]);
  fireEvent.click(button("Löschen: Folien"));
  templates = [sheet];
  fireEvent.click(button("Vorlage löschen"));
  await vi.waitFor(() => expect(screen.getAllByRole("listitem").length).toBe(1));
  expect(calls).toEqual([["delete_template", { template: 5 }]]);
});

test("takes no more templates than the app has room for", async () => {
  templates = Array.from({ length: 15 }, (_, id) => ({ ...sheet, id }));
  render(<Templates />);
  expect(await screen.findByText(/Mehr als 15 Vorlagen/)).toBeTruthy();
  expect(screen.queryByRole("button", { name: "Vorlage hinzufügen" })).toBeNull();
});

test("the chat says which template was used", () => {
  render(
    <Items
      items={[{ kind: "usedTemplate", name: "Test 5/6" }]}
      onOpenFile={null}
      onOpenLink={() => {}}
    />,
  );
  expect(screen.getByRole("listitem").textContent).toBe("Vorlage benutzt: „Test 5/6“");
});
