import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import { cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { App } from "./App.tsx";
import type {
  Class_Serialize as Class,
  Entry_Serialize as Entry,
  Listing_Serialize as Listing,
  Problem,
} from "./bindings.ts";
import { explain } from "./problems.ts";

const TRUNCATED = /Du siehst nur einen Teil/;
const UNREADABLE_PARTS = /lassen sich nicht öffnen. Sie fehlen hier/;

const geography: Class = {
  id: 7,
  name: "8b Geografie",
  folders: [{ name: "Unterricht 8b", location: "/home/ada/Schule/Unterricht 8b" }],
};
const maths: Class = {
  id: 2,
  name: "10c Mathe",
  folders: [
    { name: "Mathe", location: "/home/ada/Mathe" },
    { name: "Prüfungen", location: "/media/stick/Prüfungen" },
  ],
};

const listing: Listing = {
  ...geography,
  files: [
    { folder: "Unterricht 8b/Globus", name: "1.10 Zeitzonen.pptx", document: null },
    { folder: "Unterricht 8b/Globus", name: "1.9 Längengrade.pptx", document: 7 },
    { folder: "Unterricht 8b", name: "Plan.docx", document: null },
  ],
  gone: [],
  last_change: null,
  truncated: false,
  unreadable: false,
  missing: [],
};

const ACCOUNTS = {
  chatGpt: { state: "connected", email: null, free: false },
  gemini: { state: "notConnected" },
};

const AT = Date.UTC(2026, 11, 23, 12) / 1000;
const entry = (id: number, rest: Partial<Entry>): Entry => ({
  id,
  event: "edited",
  at: AT,
  description: null,
  removed: false,
  current: false,
  ...rest,
});
const entries = [
  entry(3, { event: "outside", current: true }),
  entry(2, { description: "Abschnitt 1.4 ergänzt" }),
  entry(1, { event: "original" }),
];

type Command =
  | "list_classes"
  | "create_class"
  | "rename_class"
  | "remove_class"
  | "link_folder"
  | "unlink_folder"
  | "list_files"
  | "show_history"
  | "restore_version"
  | "undo_change"
  | "open_file"
  | "open_licences"
  | "show_chat"
  | "send_message";

let calls: [string, unknown][];
let answers: Record<Command, () => unknown>;
const fail = (problem: Problem) => () => Promise.reject(problem);

beforeEach(() => {
  calls = [];
  answers = {
    list_classes: () => [geography, maths],
    create_class: () => geography,
    rename_class: () => null,
    remove_class: () => null,
    link_folder: () => null,
    unlink_folder: () => null,
    list_files: () => listing,
    show_history: () => entries,
    restore_version: () => null,
    undo_change: () => null,
    open_file: () => null,
    open_licences: () => null,
    show_chat: () => null,
    send_message: () => null,
  };
  mockIPC((command, input) => {
    calls.push([command, input]);
    if (command === "ai_accounts") return ACCOUNTS;
    return answers[command as Command]();
  });
  vi.spyOn(console, "error").mockImplementation(() => {});
});

afterEach(() => {
  cleanup();
  clearMocks();
  vi.restoreAllMocks();
});

const heading = () => screen.getByRole("heading", { level: 1 }).textContent;
const alert = () => screen.queryByRole("alert")?.textContent;
const called = (command: Command) => calls.filter(([name]) => name === command);

/** Shows the overview and opens a class. */
async function start(name: string | RegExp = /^8b Geografie/) {
  render(<App />);
  fireEvent.click(await screen.findByRole("button", { name }));
  await screen.findByRole("button", { name: "Alle Klassen" });
  await vi.waitFor(() => expect(called("list_files").length).toBe(1));
}

/** Clicks and waits until the window can be used again. */
async function click(name: string | RegExp) {
  fireEvent.click(await screen.findByRole("button", { name }));
  await vi.waitFor(() => {
    const always = screen.getByRole<HTMLButtonElement>("button", { name: /Alle Klassen|Lizenzen/ });
    expect(always.disabled).toBe(false);
  });
}

const listed = () =>
  [...document.querySelectorAll(".files ul")].map((list) => [
    list.parentElement!.querySelector("h2, h3")?.textContent,
    ...[...list.querySelectorAll(".file :first-child")].map((file) => file.textContent),
  ]);

const allFiles = [
  [undefined, "Plan.docx"],
  ["Globus", "1.9 Längengrade.pptx", "1.10 Zeitzonen.pptx"],
];

const names = () =>
  [...document.querySelectorAll(".classes button")].map((one) =>
    [...one.children].map((part) => part.textContent)
  );

test("shows all classes first and opens one with a click", async () => {
  await start();
  expect(heading()).toBe("8b Geografie");
  await vi.waitFor(() => expect(listed()).toEqual(allFiles));
  expect(called("list_files")).toEqual([["list_files", { class: 7 }]]);
  await vi.waitFor(() => expect(called("show_chat")).toEqual([["show_chat", { class: 7 }]]));
  for (const text of [TRUNCATED, UNREADABLE_PARTS, "Nicht mehr im Ordner"]) {
    expect(screen.queryByText(text)).toBeNull();
  }
  // With one folder its name says nothing new.
  expect(screen.queryByText("Unterricht 8b")).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "Alle Klassen" }));
  await screen.findByRole("heading", { name: "Deine Klassen" });
  expect(names()).toEqual([["8b Geografie", "Unterricht 8b"], ["10c Mathe", "Mathe, Prüfungen"]]);
  answers.list_files = () => ({ ...listing, ...maths });
  await click(/^10c Mathe/);
  await vi.waitFor(() => expect(called("list_files").at(-1)![1]).toEqual({ class: 2 }));
});

test("sorts twelve classes as teachers number them", async () => {
  const twelve = ["12", "5a", "10c", "9b", "8b", "8a", "11", "7d", "6a", "5c", "7a", "10a"];
  answers.list_classes = () => twelve.map((name, id) => ({ ...geography, id, name }));
  render(<App />);
  await screen.findByRole("heading", { name: "Deine Klassen" });
  const sorted = ["5a", "5c", "6a", "7a", "7d", "8a", "8b", "9b", "10a", "10c", "11", "12"];
  expect(names().map(([name]) => name)).toEqual(sorted);
});

test("leads to the first class and asks for its name", async () => {
  answers.list_classes = () => [];
  answers.create_class = () => ({ ...geography, name: "Unterricht 8b" });
  answers.list_files = () => ({ ...listing, name: "Unterricht 8b" });
  render(<App />);
  await screen.findByRole("heading", { name: "Deine erste Klasse" });
  expect(screen.getAllByRole("button").map((button) => button.textContent))
    .toEqual(["Ordner auswählen", "Lizenzen"]);
  // The teacher cancels first.
  answers.create_class = () => null;
  await click("Ordner auswählen");
  expect(alert()).toBeUndefined();
  answers.create_class = () => ({ ...geography, name: "Unterricht 8b" });
  fireEvent.click(screen.getByRole("button", { name: "Ordner auswählen" }));
  const input = await screen.findByLabelText<HTMLInputElement>("Wie heißt die Klasse?");
  expect(input.value).toBe("Unterricht 8b");
  expect(document.activeElement).toBe(input);
  expect(screen.queryByRole("button", { name: /Klasse entfernen/ })).toBeNull();
  answers.list_files = () => listing;
  fireEvent.change(input, { target: { value: "8b Geografie" } });
  await click("Name speichern");
  expect(called("rename_class")).toEqual([["rename_class", { class: 7, name: "8b Geografie" }]]);
  await vi.waitFor(() => expect(listed()).toEqual(allFiles));
  expect(heading()).toBe("8b Geografie");
  expect(screen.queryByLabelText(/Klasse/)).toBeNull();
});

test("a new class can keep the name of its folder and be changed later", async () => {
  answers.list_classes = () => [];
  render(<App />);
  fireEvent.click(await screen.findByRole("button", { name: "Ordner auswählen" }));
  await screen.findByLabelText("Wie heißt die Klasse?");
  await click("Klasse bearbeiten");
  await vi.waitFor(() => expect(listed()).toEqual(allFiles));
  await click("Klasse bearbeiten");
  await screen.findByLabelText("Name der Klasse");
  screen.getByRole("button", { name: "Ordner hinzufügen" });
  screen.getByRole("button", { name: "Klasse entfernen …" });
});

test("changes the folders of a class", async () => {
  await start();
  await click("Klasse bearbeiten");
  await screen.findByText("/home/ada/Schule/Unterricht 8b");
  // The only folder stays.
  expect(screen.queryByRole("button", { name: /aus der Klasse nehmen/ })).toBeNull();
  answers.link_folder = fail({ kind: "folderOverlaps", files: ["Unterricht 8b"] });
  await click("Ordner hinzufügen");
  expect(alert()).toMatch(/überschneidet sich mit „Unterricht 8b“ aus dieser Klasse/);
  answers.link_folder = () => null;
  answers.list_files = () => ({ ...listing, folders: maths.folders });
  await click("Ordner hinzufügen");
  expect(alert()).toBeUndefined();
  expect(called("link_folder").at(-1)![1]).toEqual({ class: 7 });
  await click("Ordner Prüfungen aus der Klasse nehmen");
  expect(called("unlink_folder")).toEqual([["unlink_folder", { class: 7, name: "Prüfungen" }]]);
});

test("removes a class only after a question", async () => {
  await start();
  await click("Klasse bearbeiten");
  await click("Klasse entfernen …");
  expect(alert()).toMatch(/Deine Dateien bleiben, wo sie sind/);
  await click("Behalten");
  expect(called("remove_class")).toEqual([]);
  await click("Klasse entfernen …");
  answers.list_classes = () => [maths];
  await click("Klasse entfernen");
  expect(called("remove_class")).toEqual([["remove_class", { class: 7 }]]);
  await screen.findByRole("heading", { name: "Deine Klassen" });
  await vi.waitFor(() => expect(names().length).toBe(1));
});

test("tells the files of several folders apart and says which folder is missing", async () => {
  answers.list_files = () => ({
    ...listing,
    ...maths,
    files: [
      { folder: "Mathe", name: "Plan.docx", document: null },
      { folder: "Mathe/Terme", name: "Blatt.docx", document: null },
      { folder: "Prüfungen/Terme", name: "Blatt.docx", document: null },
    ],
    gone: [{ folder: "Mathe/Terme", name: "Alt.docx", document: 4 }],
  });
  await start(/^10c Mathe/);
  const mathe = within(await screen.findByRole("region", { name: "Mathe" }));
  const exams = within(screen.getByRole("region", { name: "Prüfungen" }));
  expect(mathe.getAllByRole("heading").map((one) => one.textContent)).toEqual(["Mathe", "Terme"]);
  expect(exams.getAllByRole("heading").map((one) => one.textContent))
    .toEqual(["Prüfungen", "Terme"]);
  expect(listed().at(-1)).toEqual(["Nicht mehr im Ordner", "Mathe/Terme/Alt.docx"]);
  fireEvent.click(exams.getByRole("button", { name: "Blatt.docx" }));
  await vi.waitFor(() =>
    expect(called("open_file")).toEqual([["open_file", {
      class: 2,
      path: "Prüfungen/Terme/Blatt.docx",
    }]])
  );
  answers.list_files = () => ({ ...listing, ...maths, files: [], missing: ["Prüfungen"] });
  fireEvent.focus(window);
  await screen.findByText(/Der Ordner „Prüfungen“ ist gerade nicht erreichbar/);
  expect(screen.queryByRole("region", { name: "Prüfungen" })).toBeNull();
  expect(screen.queryByText("In diesem Ordner sind keine Dateien.")).not.toBeNull();
});

test("opens the licences, also without a class", async () => {
  answers.list_classes = () => [];
  render(<App />);
  await click("Lizenzen");
  expect(called("open_licences").length).toBe(1);
  expect(alert()).toBeUndefined();
  answers.open_licences = fail({ kind: "noProgram" });
  await click("Lizenzen");
  expect(alert()).toBe(explain({ kind: "noProgram" }));
});

test("says why files are missing or that there are none", async () => {
  answers.list_files = () => ({ ...listing, truncated: true });
  await start();
  await screen.findByText(TRUNCATED);
  answers.list_files = () => ({ ...listing, unreadable: true });
  fireEvent.focus(window);
  await screen.findByText(UNREADABLE_PARTS);
  expect(screen.queryByText(TRUNCATED)).toBeNull();
  answers.list_files = () => ({ ...listing, files: [] });
  fireEvent.focus(window);
  await screen.findByText("In diesem Ordner sind keine Dateien.");
});

test("renews the list when the teacher comes back", async () => {
  await start();
  await vi.waitFor(() => expect(listed()).toEqual(allFiles));
  answers.list_files = () => ({ ...listing, files: [listing.files[2]] });
  fireEvent.focus(window);
  await vi.waitFor(() => expect(listed()).toEqual([allFiles[0]]));
  // A list that cannot be renewed stays, with a message until it works again.
  answers.list_files = fail({ kind: "failed" });
  fireEvent.focus(window);
  await vi.waitFor(() => expect(alert()).toMatch(/hat nicht geklappt/));
  expect(listed()).toEqual([allFiles[0]]);
  answers.list_files = () => listing;
  fireEvent.focus(window);
  await vi.waitFor(() => expect(alert()).toBeUndefined());
  expect(listed()).toEqual(allFiles);
});

test("says at the start why nothing can be shown", async () => {
  answers.list_classes = fail({ kind: "alreadyRunning" });
  render(<App />);
  await vi.waitFor(() => expect(alert()).toMatch(/schon geöffnet. Benutze das andere Fenster/));
  answers.list_classes = fail({ kind: "historyUnavailable" });
  fireEvent.focus(window);
  await vi.waitFor(() => expect(alert()).toMatch(/Fassungen lassen sich nicht laden/));
  // It does not look as if there were no classes.
  expect(screen.queryByRole("button", { name: "Ordner auswählen" })).toBeNull();
});

test("shows a history and restores a version", async () => {
  await start();
  await click("Verlauf von 1.9 Längengrade.pptx");
  const versions = await vi.waitFor(() => {
    const found = [...document.querySelectorAll<HTMLElement>(".versions > li")];
    expect(found.length).toBe(3);
    return found;
  });
  expect(called("show_history")).toEqual([["show_history", { class: 7, document: 7 }]]);
  expect(versions[0].textContent).toMatch(/Außerhalb der App bearbeitet.*23.12.2026.*aktuelle/);
  expect(within(versions[0]).queryByRole("button")).toBeNull();
  expect(versions[1].textContent).toMatch(/Vom Agenten bearbeitet.*Abschnitt 1.4 ergänzt/);
  answers.show_history = () => [entry(4, { event: "restored", current: true }), ...entries];
  fireEvent.click(within(versions[2]).getByRole("button", { name: /wiederherstellen/ }));
  await screen.findByText(/^Wiederhergestellt/);
  expect(called("restore_version")).toEqual([["restore_version", { class: 7, entry: 1 }]]);

  await click("Verlauf von 1.9 Längengrade.pptx");
  expect(document.querySelector(".versions")).toBeNull();
});

test("lists files that are gone, with all versions that can be restored", async () => {
  const gone = { folder: "Unterricht 8b/Globus", name: "Blatt.docx", document: 9 };
  answers.list_files = () => ({ ...listing, gone: [gone] });
  answers.show_history = () => [entry(2, { event: "undone", removed: true }), entry(1, {})];
  await start();
  await vi.waitFor(() =>
    expect(listed().at(-1)).toEqual(["Nicht mehr im Ordner", "Globus/Blatt.docx"])
  );
  await click("Verlauf von Blatt.docx");
  const removed = await screen.findByText("Die Datei wurde dabei entfernt.");
  expect(within(removed.closest("li")!).queryByRole("button")).toBeNull();
  expect(screen.getAllByRole("button", { name: /wiederherstellen/ }).length).toBe(1);
});

test("undoes the last change and says why it was not possible", async () => {
  answers.list_files = () => ({
    ...listing,
    last_change: { answer: 5, description: "Arbeitsblatt erstellt", at: AT },
  });
  answers.undo_change = fail({ kind: "open", files: ["a.docx", "b.docx"] });
  await start();
  expect((await screen.findByRole("region", { name: "Letzte Änderung" })).textContent)
    .toMatch(/^Letzte Änderung: 23.12.2026.*Arbeitsblatt erstellt/);
  await click("Rückgängig machen");
  expect(alert()).toMatch(/^„a.docx“ und „b.docx“ sind noch in einem anderen Programm geöffnet/);
  // The message stays while the teacher closes the file.
  fireEvent.focus(window);
  await vi.waitFor(() => expect(called("list_files").length).toBe(3));
  expect(alert()).toBeDefined();
  answers.undo_change = () => null;
  answers.list_files = () => listing;
  await click("Rückgängig machen");
  expect(called("undo_change").at(-1)).toEqual(["undo_change", { class: 7, answer: 5 }]);
  expect(alert()).toBeUndefined();
  expect(screen.queryByRole("button", { name: "Rückgängig machen" })).toBeNull();
});

test("opens a file with a click", async () => {
  await start();
  await click("1.10 Zeitzonen.pptx");
  expect(called("open_file")).toEqual([["open_file", {
    class: 7,
    path: "Unterricht 8b/Globus/1.10 Zeitzonen.pptx",
  }]]);
  answers.open_file = fail({ kind: "noProgram" });
  await click("Plan.docx");
  expect(called("open_file").at(-1)).toEqual(["open_file", {
    class: 7,
    path: "Unterricht 8b/Plan.docx",
  }]);
  expect(alert()).toMatch(/kein passendes Programm/);
});

test("shows what went wrong and keeps the list", async () => {
  await start();
  await vi.waitFor(() => expect(listed()).toEqual(allFiles));
  for (const cause of [{ kind: "failed" }, new Error("lost"), "command not allowed"]) {
    answers.open_file = () => Promise.reject(cause);
    await click("Plan.docx");
    expect(alert()).toMatch(/hat nicht geklappt/);
    expect(listed()).toEqual(allFiles);
  }
  answers.open_file = () => null;
  await click("Plan.docx");
  expect(alert()).toBeUndefined();
});

test("explains every refusal", () => {
  const files = ["a.docx"];
  expect(explain({ kind: "open", files })).toMatch(/^„a.docx“ ist noch .* schließe sie einmal/);
  expect(explain({ kind: "changed", files })).toMatch(/^„a.docx“ ist gerade geändert worden/);
  expect(explain({ kind: "nameTaken", files })).toMatch(/^„a.docx“ ist schon im Ordner/);
  expect(explain({ kind: "missing", files })).toMatch(/^„a.docx“ ist nicht mehr an der alten/);
  expect(explain({ kind: "unfinished" })).toMatch(/noch nicht abgeschlossen/);
  expect(explain({ kind: "folderUnreadable", files: ["A"] })).toMatch(
    /^Dieser Ordner lässt .* „A“/,
  );
  expect(explain({ kind: "folderUnreadable", files: ["A", "B"] }))
    .toMatch(/^Diese Ordner lassen .* „A“ und „B“/);
});

test("a class stays open and as it is while the agent works", async () => {
  const asked = { kind: "teacher", text: "Plane eine Stunde." };
  let finish = (_: unknown) => {};
  answers.show_chat = () => ({ service: "chatGpt", items: [asked], pause: null });
  answers.send_message = () => new Promise((resolve) => finish = resolve);
  await start();
  await screen.findByText(asked.text);
  await click("Klasse bearbeiten");
  fireEvent.change(screen.getByLabelText("Nachricht"), { target: { value: "Weiter." } });
  fireEvent.click(screen.getByRole("button", { name: "Senden" }));
  const buttons = ["Alle Klassen", "Klasse bearbeiten", "Name speichern", "Ordner hinzufügen"]
    .map((name) => screen.getByRole<HTMLButtonElement>("button", { name }));
  await vi.waitFor(() => expect(buttons.map((one) => one.disabled)).not.toContain(false));
  finish({ service: "chatGpt", items: [asked], pause: null });
  await vi.waitFor(() => expect(buttons.map((one) => one.disabled)).not.toContain(true));
  // Another class has its own chat.
  answers.show_chat = () => null;
  await click("Alle Klassen");
  await click(/^10c Mathe/);
  await screen.findByText("Was möchtest du vorbereiten?");
  expect(called("show_chat").at(-1)).toEqual(["show_chat", { class: 2 }]);
  expect(screen.queryByText(asked.text)).toBeNull();
});
