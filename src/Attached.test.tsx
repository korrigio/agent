import type { Channel } from "@tauri-apps/api/core";
import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import {
  act,
  cleanup,
  createEvent,
  fireEvent,
  render,
  screen,
  within,
} from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { App } from "./App.tsx";
import type {
  Added_Serialize as Added,
  Drag,
  Item_Serialize as Item,
  Problem,
  Refusal,
  SentFile_Serialize as SentFile,
  WaitingFile_Serialize as WaitingFile,
} from "./bindings.ts";
import { explainRefused } from "./problems.ts";

const SMALL = "data:image/jpeg;base64,AA";
const PHOTO: WaitingFile = { id: 1, name: "Tafel.jpg", preview: SMALL };
const SHEET: WaitingFile = { id: 2, name: "Blatt.docx", preview: null };
const CLASS = {
  id: 7,
  name: "8b",
  kind: "class" as const,
  colour: "blue",
  folders: [{ name: "8b", location: "/home/ada/8b", shared: [] }],
};

let calls: [string, Record<string, unknown>][];
/** What the app answers when files are added, one after the other. */
let answers: (Partial<Added> | Problem | Promise<Partial<Added>>)[];
let refusals: Record<string, Problem>;
/** The services whose notice the teacher has read. */
let noticed: string[];
/** Of both chats. */
let chatClass: number | null;
let model: string;
let items: Item[];
/** Tells the message field that is shown what happens with files over the window. */
let drag: (step: Drag) => void;

beforeEach(() => {
  calls = [];
  answers = [];
  refusals = {};
  noticed = ["chatGpt"];
  chatClass = 7;
  model = "astra";
  items = [{ kind: "teacher", origin: null, text: "Hallo.", places: [], files: [] }];
  Element.prototype.scrollIntoView = () => Promise.resolve();
  mockIPC(async (command, input) => {
    const given = input as Record<string, unknown>;
    calls.push([command, given]);
    if (refusals[command]) throw refusals[command];
    switch (command) {
      case "missing_folders":
        return [];
      case "list_classes":
        return [CLASS];
      case "list_files":
        return { ...CLASS, files: [], truncated: false, unreadable: false, missing: [], gone: [] };
      case "ai_accounts":
        return {
          chatGpt: { state: "connected", email: null, free: false },
          gemini: { state: "notConnected" },
          grok: { state: "notConnected" },
          own: { state: "notConnected" },
          ownModel: null,
        };
      case "read_settings":
        return {
          introduced: true,
          newChats: null,
          noticed,
          wording: "short",
          files: { open: false, width: 440 },
          silent: false,
          reading: { automatic: false, speed: 100 },
          tabs: [],
          openTab: null,
        };
      case "watch_chats": {
        const chat = { class: chatClass, at: 1, state: "finished", isNew: false };
        const chats = [4, 5].map((id) => ({ ...chat, id, name: `Chat ${id}` }));
        return (given.list as Channel<unknown>).onmessage(chats);
      }
      case "open_chat": {
        const choice = { model, effort: "balanced" };
        const value = { choice, items, live: null, pause: null, next: null };
        return (given.progress as Channel<unknown>).onmessage({ kind: "now", value });
      }
      case "watch_drops":
        drag = (step) => act(() => (given.drag as Channel<Drag>).onmessage(step));
        return null;
      case "add_files": {
        const answer = await answers.shift();
        if (answer && "kind" in answer) throw answer;
        return { files: [], refused: [], ...answer };
      }
      case "begin_chat":
        return 4;
      case "window_shape":
        return { maximized: false, fullscreen: false };
      default:
        return null;
    }
  });
  vi.spyOn(console, "error").mockImplementation(() => {});
});

afterEach(() => {
  cleanup();
  clearMocks();
  vi.restoreAllMocks();
});

const called = (command: string) =>
  calls.filter(([name]) => name === command).map(([, given]) => given);
const input = () => screen.getByLabelText<HTMLTextAreaElement>("Nachricht");
const button = (name: string) => screen.getByRole<HTMLButtonElement>("button", { name });
const click = async (name: string | RegExp) =>
  fireEvent.click(await screen.findByRole("button", { name }));
const ADD = "Fotos und Dateien hinzufügen";
/** The names of the files above the message field. */
const waiting = () =>
  [...document.querySelectorAll(".composer .attached > li > span")].map((one) => one.textContent);
const wait = (names: string[]) => vi.waitFor(() => expect(waiting()).toEqual(names));

async function start() {
  render(<App />);
  await screen.findByLabelText("Nachricht");
}

/** Opens a chat from the latest ones in the bar. */
async function openChat(name: string) {
  const latest = within(await screen.findByRole("region", { name: "Letzte Chats" }));
  fireEvent.click(await latest.findByRole("button", { name: new RegExp(`^${name}`) }));
  await screen.findByText("Hallo.");
}

function paste(types: string[]) {
  const event = createEvent.paste(input(), { clipboardData: { types } });
  fireEvent(input(), event);
  return event.defaultPrevented;
}

test("files go with the first message, also without a class", async () => {
  await start();
  fireEvent.click(screen.getByRole("combobox"));
  fireEvent.click(screen.getByRole("option", { name: "Ohne Klasse" }));
  answers = [{ files: [PHOTO, SHEET] }];
  await click(ADD);
  await wait(["Tafel.jpg", "Blatt.docx"]);
  const chips = within(screen.getByRole("list", { name: "Hinzugefügte Dateien" }));
  const [photo, sheet] = chips.getAllByRole("listitem");
  expect(photo.querySelector("img")!.src).toBe(SMALL);
  expect(sheet.querySelector(".file-icon.text")).not.toBeNull();
  fireEvent.change(input(), { target: { value: "Sieh dir das an." } });
  await click("Senden");
  await vi.waitFor(() =>
    expect(called("begin_chat")).toEqual([
      expect.objectContaining({ class: null, text: "Sieh dir das an.", files: [1, 2] }),
    ])
  );
  // The app has them now, so nothing has to be given back.
  expect(called("remove_files")).toEqual([]);
});

test("a dialog, a paste and a drop add one after the other, and each knows the others", async () => {
  await start();
  let ready = (_: Partial<Added>) => {};
  answers = [
    new Promise((done) => ready = done),
    { files: [SHEET] },
    { files: [{ id: 3, name: "c.pdf", preview: null }] },
  ];
  fireEvent.change(input(), { target: { value: "Hier." } });
  await click(ADD);
  expect(paste(["Files"])).toBe(true);
  drag("over");
  screen.getByText("Loslassen, um die Dateien hinzuzufügen");
  drag("left");
  expect(screen.queryByText(/^Loslassen/)).toBeNull();
  drag("over");
  drag("dropped");
  expect(screen.queryByText(/^Loslassen/)).toBeNull();
  // Nothing goes off without a file that is just being read.
  screen.getByText("Die Dateien werden gelesen …");
  expect(button("Senden").disabled).toBe(true);
  fireEvent.keyDown(input(), { key: "Enter" });
  await vi.waitFor(() => expect(called("add_files")).toEqual([{ source: "dialog", beside: [] }]));
  ready({ files: [PHOTO] });
  await wait(["Tafel.jpg", "Blatt.docx", "c.pdf"]);
  expect(called("add_files").slice(1)).toEqual([
    { source: "clipboard", beside: [1] },
    { source: "drop", beside: [1, 2] },
  ]);
  expect(called("begin_chat")).toEqual([]);
  await vi.waitFor(() => expect(button("Senden").disabled).toBe(false));
  expect(screen.queryByRole("status")).toBeNull();
});

test("takes no files where no message can be written", async () => {
  noticed = [];
  await start();
  fireEvent.change(input(), { target: { value: "Hier." } });
  await click("Senden");
  // The teacher first reads where the content goes.
  await vi.waitFor(() =>
    expect(document.querySelector<HTMLElement>(".composer")!.hidden).toBe(true)
  );
  drag("over");
  expect(screen.queryByText(/^Loslassen/)).toBeNull();
  drag("dropped");
  await act(() => Promise.resolve());
  expect(called("add_files")).toEqual([]);

  // The service of this chat is not connected any more.
  cleanup();
  model = "helium";
  await start();
  await openChat("Chat 4");
  await vi.waitFor(() => expect(input().disabled).toBe(true));
  expect(document.querySelector<HTMLElement>(".composer")!.hidden).toBe(false);
  drag("over");
  expect(screen.queryByText(/^Loslassen/)).toBeNull();
  drag("dropped");
  await act(() => Promise.resolve());
  expect(called("add_files")).toEqual([]);
});

test("a text stays a text when it is pasted", async () => {
  await start();
  // From Word, which adds a picture of the text, and from an editor.
  expect(paste(["text/plain", "text/html", "Files"])).toBe(false);
  expect(paste(["text/plain"])).toBe(false);
  expect(called("add_files")).toEqual([]);
  // A picture, one from a web page, a screenshot that the window does not see, and a copied file.
  for (const types of [["Files"], ["text/html", "Files"], [], ["text/plain", "Files"]]) {
    expect(paste(types), `${types}`).toBe(true);
  }
  await vi.waitFor(() => expect(called("add_files").length).toBe(4));
  expect(called("add_files")[0]).toEqual({ source: "clipboard", beside: [] });
});

test("a file can be taken away before sending", async () => {
  await start();
  answers = [{ files: [PHOTO, SHEET] }];
  await click(ADD);
  await click("„Tafel.jpg“ entfernen");
  await wait(["Blatt.docx"]);
  expect(called("remove_files")).toEqual([{ files: [1] }]);
  fireEvent.change(input(), { target: { value: "Hier." } });
  await click("Senden");
  await vi.waitFor(() => expect(called("begin_chat")[0]).toMatchObject({ files: [2] }));
});

test("files stay when a message cannot be sent, and in their chat", async () => {
  await start();
  await openChat("Chat 4");
  answers = [{ files: [PHOTO] }];
  await click(ADD);
  await wait(["Tafel.jpg"]);
  refusals = { send_message: { kind: "chatFull" } };
  fireEvent.change(input(), { target: { value: "Hier." } });
  await click("Senden");
  await screen.findByText(/^Dieser Chat hat keinen Platz mehr dafür/);
  await wait(["Tafel.jpg"]);

  await openChat("Chat 5");
  await vi.waitFor(() => expect(called("open_chat").length).toBe(2));
  await wait([]);
  await openChat("Chat 4");
  await wait(["Tafel.jpg"]);
  refusals = {};
  await click("Senden");
  await wait([]);
  expect(called("send_message").at(-1)).toMatchObject({ chat: 4, text: "Hier.", files: [1] });
});

test("files that come after the teacher went to another chat wait in theirs", async () => {
  await start();
  await openChat("Chat 4");
  let ready = (_: Partial<Added>) => {};
  answers = [new Promise((done) => ready = done)];
  await click(ADD);
  await openChat("Chat 5");
  await vi.waitFor(() => expect(called("open_chat").length).toBe(2));
  await act(() => Promise.resolve(ready({ files: [PHOTO] })));
  expect(waiting()).toEqual([]);
  await openChat("Chat 4");
  await wait(["Tafel.jpg"]);
});

test("the files of a deleted chat are given back", async () => {
  await start();
  await openChat("Chat 4");
  answers = [{ files: [PHOTO, SHEET] }];
  await click(ADD);
  await wait(["Tafel.jpg", "Blatt.docx"]);
  const head = within(document.querySelector<HTMLElement>(".chat-head")!);
  fireEvent.click(head.getByRole("button", { name: "Löschen: Chat 4" }));
  fireEvent.click(await head.findByRole("button", { name: "Chat löschen" }));
  await vi.waitFor(() => expect(called("remove_files")).toEqual([{ files: [1, 2] }]));
});

test("says why files were not added", async () => {
  await start();
  answers = [
    {
      files: [SHEET],
      refused: [
        { name: "IMG_1.HEIC", reason: "heic" },
        { name: "Film.mp4", reason: "recording" },
        { name: "IMG_2.HEIC", reason: "heic" },
      ],
    },
    { kind: "noClipboard" },
    {},
  ];
  await click(ADD);
  await wait(["Blatt.docx"]);
  const [heic, film] = [...screen.getByRole("alert").children].map((one) => one.textContent);
  expect(heic).toMatch(/^Nicht hinzugefügt: „IMG_1.HEIC“ und „IMG_2.HEIC“. .*JPG/);
  expect(film).toMatch(/^Nicht hinzugefügt: „Film.mp4“. Videos/);
  paste([]);
  await screen.findByText(/^Die Zwischenablage lässt sich gerade nicht lesen/);
  expect(screen.queryByText(/HEIC/)).toBeNull();
  // The next time counts, also when nothing was chosen.
  await click(ADD);
  await vi.waitFor(() => expect(screen.queryByRole("alert")).toBeNull());
  expect(waiting()).toEqual(["Blatt.docx"]);
});

test("says when dragging does not work", async () => {
  refusals = { watch_drops: { kind: "failed" } };
  await start();
  expect((await screen.findByRole("alert")).textContent).toMatch(/^Das hat nicht geklappt/);
});

test("has a sentence for every reason", () => {
  const reasons: Refusal[] = [
    "tooMany",
    "tooLarge",
    "tooLargeTogether",
    "folder",
    "empty",
    "heic",
    "recording",
    "locked",
    "damaged",
    "unreadable",
  ];
  const sentences = explainRefused(reasons.map((reason) => ({ name: "a", reason })));
  expect(new Set(sentences).size).toBe(reasons.length);
  for (const sentence of sentences) expect(sentence).toMatch(/^Nicht hinzugefügt: „a“\. \S.*\.$/);
});

test("a message shows its files, and what was read from them has no link", async () => {
  const files: SentFile[] = [
    { path: "Angehängt/Tafel.jpg", preview: SMALL },
    { path: "Angehängt/Blatt.docx", preview: null },
  ];
  items = [
    { kind: "teacher", origin: null, text: "Hallo.", places: [], files },
    { kind: "opened", files: ["8b/Plan.docx"], added: ["Angehängt/Blatt.docx"] },
    { kind: "opened", files: [], added: ["Angehängt/Blatt.docx"] },
  ];
  await start();
  await openChat("Chat 4");
  const message = within(document.querySelector<HTMLElement>(".teacher")!);
  expect(message.getAllByRole("listitem").map((one) => one.textContent))
    .toEqual(["Tafel.jpg", "Blatt.docx"]);
  expect(message.queryByRole("button")).toBeNull();
  const steps = [...document.querySelectorAll(".steps li")].map((one) => one.textContent);
  expect(steps).toEqual(["Gelesen: Plan.docx„Blatt.docx“", "Gelesen: „Blatt.docx“"]);
  button("Plan.docx");
  expect(screen.queryByRole("button", { name: "Blatt.docx" })).toBeNull();
});

test("names what was read in a chat whose class is gone", async () => {
  chatClass = null;
  items = [
    { kind: "teacher", origin: null, text: "Hallo.", places: [], files: [] },
    { kind: "opened", files: ["8b/Plan.docx"], added: ["Angehängt/Blatt.docx"] },
  ];
  await start();
  await openChat("Chat 4");
  await screen.findByText("Gelesen: „Plan.docx“, „Blatt.docx“");
});
