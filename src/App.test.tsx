import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import { cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { App } from "./App.tsx";
import type { Entry_Serialize as Entry, Folder_Serialize as Folder, Problem } from "./bindings.ts";
import { explain } from "./problems.ts";

const TRUNCATED = /Du siehst nur einen Teil/;
const UNREADABLE_PARTS = /lassen sich nicht öffnen. Sie fehlen hier/;

const folder: Folder = {
  name: "8b Geografie",
  files: [
    { folder: "Globus", name: "1.10 Zeitzonen.pptx", document: null },
    { folder: "Globus", name: "1.9 Längengrade.pptx", document: 7 },
    { folder: "", name: "Plan.docx", document: null },
  ],
  gone: [],
  last_change: null,
  truncated: false,
  unreadable: false,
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
  | "choose_folder"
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
    choose_folder: () => folder,
    list_files: () => folder,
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

/** Shows the window with the remembered folder. */
async function start() {
  render(<App />);
  await vi.waitFor(() => expect(heading()).toBe(folder.name));
}

async function click(name: string | RegExp) {
  fireEvent.click(await screen.findByRole("button", { name }));
  await vi.waitFor(() =>
    expect(screen.getByRole<HTMLButtonElement>("button", { name: /auswählen/ }).disabled)
      .toBe(false)
  );
}

const listed = () =>
  [...document.querySelectorAll(".files section")].map((section) => [
    section.querySelector("h2")?.textContent,
    ...[...section.querySelectorAll(".file :first-child")].map((file) => file.textContent),
  ]);

const allFiles = [
  [undefined, "Plan.docx"],
  ["Globus", "1.9 Längengrade.pptx", "1.10 Zeitzonen.pptx"],
];

test("shows the remembered folder and sorts its files like a teacher", async () => {
  await start();
  expect(listed()).toEqual(allFiles);
  expect(screen.queryByText(TRUNCATED)).toBeNull();
  expect(screen.queryByText(UNREADABLE_PARTS)).toBeNull();
  expect(screen.queryByText("Nicht mehr im Ordner")).toBeNull();
  expect(called("choose_folder")).toEqual([]);
});

test("opens the licences, also without a folder", async () => {
  answers.list_files = () => null;
  render(<App />);
  await click("Lizenzen");
  expect(called("open_licences").length).toBe(1);
  expect(alert()).toBeUndefined();
  answers.open_licences = fail({ kind: "noProgram" });
  await click("Lizenzen");
  expect(alert()).toBe(explain({ kind: "noProgram" }));
});

test("asks for a folder at the first start", async () => {
  answers.list_files = () => null;
  render(<App />);
  expect(screen.queryByText(/Wähle den Ordner/)).not.toBeNull();
  await click("Ordner auswählen");
  expect(listed()).toEqual(allFiles);
});

test("says why files are missing or that there are none", async () => {
  answers.list_files = () => ({ ...folder, truncated: true });
  await start();
  expect(screen.queryByText(TRUNCATED)).not.toBeNull();
  answers.choose_folder = () => ({ ...folder, unreadable: true });
  await click(/auswählen/);
  expect(screen.queryByText(TRUNCATED)).toBeNull();
  expect(screen.queryByText(UNREADABLE_PARTS)).not.toBeNull();
  answers.choose_folder = () => ({ ...folder, files: [] });
  await click(/auswählen/);
  expect(screen.queryByText("In diesem Ordner sind keine Dateien.")).not.toBeNull();
});

test("keeps the list when the teacher cancels", async () => {
  await start();
  answers.choose_folder = () => null;
  await click(/auswählen/);
  expect(listed()).toEqual(allFiles);
  expect(alert()).toBeUndefined();
});

test("renews the list when the teacher comes back", async () => {
  await start();
  answers.list_files = () => ({ ...folder, files: [folder.files[2]] });
  fireEvent.focus(window);
  await vi.waitFor(() => expect(listed()).toEqual([allFiles[0]]));
  // A list that cannot be renewed stays, with a message until it works again.
  answers.list_files = fail({ kind: "folderUnreadable" });
  fireEvent.focus(window);
  await vi.waitFor(() => expect(alert()).toMatch(/lässt sich nicht öffnen/));
  expect(listed()).toEqual([allFiles[0]]);
  answers.list_files = () => folder;
  fireEvent.focus(window);
  await vi.waitFor(() => expect(alert()).toBeUndefined());
  expect(listed()).toEqual(allFiles);
});

test("says at the start why nothing can be shown", async () => {
  answers.list_files = fail({ kind: "alreadyRunning" });
  render(<App />);
  await vi.waitFor(() => expect(alert()).toMatch(/schon geöffnet. Benutze das andere Fenster/));
  answers.list_files = fail({ kind: "historyUnavailable" });
  fireEvent.focus(window);
  await vi.waitFor(() => expect(alert()).toMatch(/Fassungen lassen sich nicht laden/));
});

test("shows a history and restores a version", async () => {
  await start();
  await click("Verlauf von 1.9 Längengrade.pptx");
  const versions = await vi.waitFor(() => {
    const found = [...document.querySelectorAll<HTMLElement>(".versions > li")];
    expect(found.length).toBe(3);
    return found;
  });
  expect(called("show_history")).toEqual([["show_history", { document: 7 }]]);
  expect(versions[0].textContent).toMatch(/Außerhalb der App bearbeitet.*23.12.2026.*aktuelle/);
  expect(within(versions[0]).queryByRole("button")).toBeNull();
  expect(versions[1].textContent).toMatch(/Vom Agenten bearbeitet.*Abschnitt 1.4 ergänzt/);
  answers.show_history = () => [entry(4, { event: "restored", current: true }), ...entries];
  fireEvent.click(within(versions[2]).getByRole("button", { name: /wiederherstellen/ }));
  await screen.findByText(/^Wiederhergestellt/);
  expect(called("restore_version")).toEqual([["restore_version", { entry: 1 }]]);

  await click("Verlauf von 1.9 Längengrade.pptx");
  expect(document.querySelector(".versions")).toBeNull();
});

test("lists files that are gone, with all versions that can be restored", async () => {
  const gone = { folder: "Globus", name: "Blatt.docx", document: 9 };
  answers.list_files = () => ({ ...folder, gone: [gone] });
  answers.show_history = () => [entry(2, { event: "undone", removed: true }), entry(1, {})];
  await start();
  expect(listed().at(-1)).toEqual(["Nicht mehr im Ordner", "Globus/Blatt.docx"]);
  await click("Verlauf von Blatt.docx");
  const removed = await screen.findByText("Die Datei wurde dabei entfernt.");
  expect(within(removed.closest("li")!).queryByRole("button")).toBeNull();
  expect(screen.getAllByRole("button", { name: /wiederherstellen/ }).length).toBe(1);
});

test("undoes the last change and says why it was not possible", async () => {
  answers.list_files = () => ({
    ...folder,
    last_change: { answer: 5, description: "Arbeitsblatt erstellt", at: AT },
  });
  answers.undo_change = fail({ kind: "open", files: ["a.docx", "b.docx"] });
  await start();
  expect(screen.getByRole("region", { name: "Letzte Änderung" }).textContent)
    .toMatch(/^Letzte Änderung: 23.12.2026.*Arbeitsblatt erstellt/);
  await click("Rückgängig machen");
  expect(alert()).toMatch(/^„a.docx“ und „b.docx“ sind noch in einem anderen Programm geöffnet/);
  // The message stays while the teacher closes the file.
  fireEvent.focus(window);
  await vi.waitFor(() => expect(called("list_files").length).toBe(3));
  expect(alert()).toBeDefined();
  answers.undo_change = () => null;
  answers.list_files = () => folder;
  await click("Rückgängig machen");
  expect(called("undo_change").at(-1)).toEqual(["undo_change", { answer: 5 }]);
  expect(alert()).toBeUndefined();
  expect(screen.queryByRole("button", { name: "Rückgängig machen" })).toBeNull();
});

test("opens a file with a click", async () => {
  await start();
  await click("1.10 Zeitzonen.pptx");
  expect(called("open_file")).toEqual([["open_file", { path: "Globus/1.10 Zeitzonen.pptx" }]]);
  answers.open_file = fail({ kind: "noProgram" });
  await click("Plan.docx");
  expect(called("open_file").at(-1)).toEqual(["open_file", { path: "Plan.docx" }]);
  expect(alert()).toMatch(/kein passendes Programm/);
});

test("shows what went wrong and keeps the list", async () => {
  await start();
  for (const cause of [{ kind: "failed" }, new Error("lost"), "command not allowed"]) {
    answers.choose_folder = () => Promise.reject(cause);
    await click(/auswählen/);
    expect(alert()).toMatch(/hat nicht geklappt/);
    expect(listed()).toEqual(allFiles);
  }
  answers.choose_folder = () => folder;
  await click(/auswählen/);
  expect(alert()).toBeUndefined();
});

test("explains every refusal", () => {
  const files = ["a.docx"];
  expect(explain({ kind: "open", files })).toMatch(/^„a.docx“ ist noch .* schließe sie einmal/);
  expect(explain({ kind: "changed", files })).toMatch(/^„a.docx“ ist gerade geändert worden/);
  expect(explain({ kind: "nameTaken", files })).toMatch(/^„a.docx“ ist schon im Ordner/);
  expect(explain({ kind: "missing", files })).toMatch(/^„a.docx“ ist nicht mehr an der alten/);
  expect(explain({ kind: "unfinished" })).toMatch(/noch nicht abgeschlossen/);
});

test("the chat belongs to the folder, which stays while the agent works", async () => {
  const asked = { kind: "teacher", text: "Plane eine Stunde." };
  let finish = (_: unknown) => {};
  answers.show_chat = () => ({ service: "chatGpt", items: [asked], pause: null });
  answers.send_message = () => new Promise((resolve) => finish = resolve);
  await start();
  await screen.findByText(asked.text);
  expect(called("show_chat").length).toBe(1);
  fireEvent.change(screen.getByLabelText("Nachricht"), { target: { value: "Weiter." } });
  fireEvent.click(screen.getByRole("button", { name: "Senden" }));
  const choose = screen.getByRole<HTMLButtonElement>("button", { name: /auswählen/ });
  await vi.waitFor(() => expect(choose.disabled).toBe(true));
  finish({ service: "chatGpt", items: [asked], pause: null });
  await vi.waitFor(() => expect(choose.disabled).toBe(false));
  answers.show_chat = () => null;
  await click(/auswählen/);
  await screen.findByText("Was möchtest du vorbereiten?");
  expect(screen.queryByText(asked.text)).toBeNull();
});
