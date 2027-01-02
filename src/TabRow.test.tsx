import { type Channel } from "@tauri-apps/api/core";
import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { App } from "./App.tsx";
import type {
  ChatEntry_Serialize as ChatEntry,
  Class_Serialize as Class,
  Problem,
  Progress_Serialize as Progress,
  Settings_Serialize as Settings,
} from "./bindings.ts";
import { talk } from "./testChat.ts";

const geography: Class = {
  id: 7,
  name: "8b Geografie",
  kind: "class" as const,
  colour: "blue",
  folders: [],
};
const maths: Class = {
  id: 2,
  name: "10c Mathe",
  kind: "class" as const,
  colour: "orange",
  folders: [],
};
const SETTINGS: Settings = {
  introduced: true,
  newChats: null,
  noticed: ["chatGpt", "gemini"],
  wording: "short",
  files: { open: false, width: 440 },
  silent: false,
  reading: { automatic: false, speed: 100 },
  state: null,
  calendarSpan: null,
  hiddenInYear: [],
  tabs: [],
  openTab: null,
  barHidden: false,
  tabsExplained: true,
};

let calls: [string, Record<string, unknown>][];
/** What the app has stored. */
let settings: Settings;
let classes: Class[];
let chats: ChatEntry[];
let tellChats: () => void;
/** Tells the chat that was opened last what happens in it. */
let tell: (step: Progress) => void;
let clickMessage: (chat: number | null) => void;
/** Answers that differ from the usual ones. */
let answers: Record<string, (given: Record<string, unknown>) => unknown>;

const chat = (id: number, rest: Partial<ChatEntry> = {}): ChatEntry => ({
  id,
  class: 7,
  name: `Chat ${id}`,
  at: 1,
  state: "finished",
  isNew: false,
  ...rest,
});
const refuse = (problem: Problem) => () => Promise.reject(problem);

beforeEach(() => {
  calls = [];
  clickMessage = () => {};
  settings = SETTINGS;
  classes = [geography, maths];
  chats = [chat(1), chat(2, { class: 2 }), chat(3)];
  answers = {};
  mockIPC((command, input) => {
    const given = input as Record<string, unknown>;
    calls.push([command, given]);
    if (answers[command]) return answers[command](given);
    switch (command) {
      case "list_classes":
        return classes;
      case "missing_folders":
      case "read_occasions":
        return [];
      case "read_notes":
        return [
          { place: { kind: "teacher" }, notes: [] },
          { place: { kind: "class", class: 7 }, notes: [] },
          { place: { kind: "class", class: 2 }, notes: [] },
        ];
      case "ai_accounts":
        return {
          chatGpt: { state: "connected", email: null, free: false },
          gemini: { state: "notConnected" },
          grok: { state: "notConnected" },
          own: { state: "notConnected" },
          ownModel: null,
        };
      case "read_settings":
        return settings;
      case "write_settings":
        settings = given.settings as Settings;
        return null;
      case "watch_chats": {
        const { onmessage } = given.list as Channel<ChatEntry[]>;
        tellChats = () => onmessage(chats);
        return tellChats();
      }
      case "watch_messages": {
        const { onmessage } = given.chat as Channel<number | null>;
        clickMessage = onmessage;
        return null;
      }
      case "open_chat":
        tell = (step) => (given.progress as Channel<Progress>).onmessage(step);
        return tell({
          kind: "now",
          value: talk([{
            kind: "teacher",
            origin: null,
            text: `Gesagt in Chat ${given.chat}`,
            places: [],
            files: [],
          }]),
        });
      case "list_files":
        return {
          id: given.class,
          name: "",
          folders: [],
          files: [],
          truncated: false,
          unreadable: false,
          missing: [],
          gone: [],
          last_change: null,
        };
      case "read_calendar":
        return { events: [], holidays: null };
      case "read_upcoming":
        return { today: "2027-01-11", lessons: [], exams: [], dates: [], over: [] };
      case "speech_download":
        return { isReady: false, size: 1 };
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

const called = (command: string) => calls.filter(([name]) => name === command);
const list = () => screen.getByRole("tablist", { name: "Offene Tabs" });
const tabs = () => within(list()).getAllByRole("tab").map(({ ariaLabel }) => ariaLabel);
const tab = (name: string | RegExp) => screen.getByRole("tab", { name });
const isOpen = () => within(list()).getByRole("tab", { selected: true }).ariaLabel;
const button = (name: string | RegExp) => screen.getByRole<HTMLButtonElement>("button", { name });
const press = (key: string, keys = {}) => fireEvent.keyDown(document.body, { key, ...keys });
const WITH = { ctrlKey: true };
const field = () => screen.getByRole<HTMLTextAreaElement>("textbox", { name: "Nachricht" });
const write = (value: string) => fireEvent.change(field(), { target: { value } });
const settle = () => act(async () => void await new Promise((done) => setTimeout(done)));

const show = async () => {
  render(<App />);
  await screen.findByRole("textbox", { name: "Nachricht" });
  await settle();
};
/** Opens a chat from the latest ones in the bar. */
const openChat = async (id: number) => {
  const latest = within(screen.getByRole("region", { name: "Letzte Chats" }));
  fireEvent.click(latest.getByRole("button", { name: new RegExp(`^Chat ${id}`) }));
  await screen.findByText(`Gesagt in Chat ${id}`);
};
/** Closes it with the button beside it. */
const close = (name: string) =>
  fireEvent.click(screen.getAllByRole("button", { name: `Tab schließen: ${name}` })[0]);
const choose = (name: RegExp) => {
  fireEvent.click(button("Menü"));
  fireEvent.click(screen.getByRole("menuitem", { name }));
};

test("each chat has a tab, and one that is open already is only shown", async () => {
  await show();
  await openChat(1);
  await openChat(2);
  await openChat(1);
  expect(tabs()).toEqual(["Startseite", "Chat 1, 8b Geografie", "Chat 2, 10c Mathe"]);
  expect(isOpen()).toBe("Chat 1, 8b Geografie");
  fireEvent.click(tab(/^Chat 2/));
  await screen.findByText("Gesagt in Chat 2");
  // Only the page of the open tab is there, and only one chat is followed.
  expect(screen.queryByText("Gesagt in Chat 1")).toBeNull();
  expect(called("open_chat").map(([, { chat }]) => chat)).toEqual([1, 2, 1, 2]);
  // The bar has the class of the open chat, and marks the chats with a tab.
  expect(screen.getByRole("heading", { level: 1 }).textContent).toBe("10c Mathe");
  const latest = within(screen.getByRole("region", { name: "Letzte Chats" }));
  expect(latest.getAllByRole("button", { name: /^Chat \d, .*, in einem Tab offen$/ }).length).toBe(
    2,
  );
  expect(latest.getByRole("button", { name: /^Chat 3/ }).ariaLabel).not.toMatch(/Tab/);
});

test("a tab shows what its chat is doing", async () => {
  chats = [
    chat(1, { state: "working" }),
    chat(2, { state: "asks", isNew: true }),
    chat(3, { isNew: true }),
    chat(4),
    chat(5, { state: "paused", class: null }),
  ];
  const pages = chats.map(({ id }) => ({ kind: "chat" as const, chat: id }));
  settings = { ...SETTINGS, tabs: pages };
  await show();
  expect(tabs()).toEqual([
    "Startseite",
    "Chat 1, 8b Geografie, Arbeitet",
    "Chat 2, 8b Geografie, Neu: Wartet auf dich",
    "Chat 3, 8b Geografie, Neu: Fertig",
    "Chat 4, 8b Geografie",
    "Chat 5, Angehalten",
  ]);
  chats = chats.map((one) => one.id === 1 ? { ...one, name: "Vulkane", state: "asks" } : one);
  act(() => tellChats());
  expect(tabs()[1]).toBe("Vulkane, 8b Geografie, Wartet auf dich");
  vi.useFakeTimers();
  fireEvent.mouseEnter(tab(/^Vulkane/));
  act(() => vi.runAllTimers());
  vi.useRealTimers();
  expect(document.querySelector(".tip")?.textContent)
    .toBe("Vulkane · 8b Geografie · Wartet auf dich");
});

test("a tab and its line in the list of all have the colour of the class", async () => {
  chats = [chat(1), chat(2, { class: 2 }), chat(3, { class: null })];
  settings = {
    ...SETTINGS,
    tabs: [
      { kind: "chat", chat: 1 },
      { kind: "chat", chat: 2 },
      { kind: "chat", chat: 3 },
      { kind: "calendar" },
      { kind: "newChat", class: null },
      { kind: "newChat", class: 7 },
      { kind: "year", class: 2 },
    ],
  };
  vi.spyOn(HTMLElement.prototype, "scrollWidth", "get").mockReturnValue(3000);
  vi.spyOn(HTMLElement.prototype, "clientWidth", "get").mockReturnValue(600);
  await show();
  /** What stands in each one from left to right, a dot by its colour. */
  const parts = (all: HTMLElement[]) =>
    all.map((one) =>
      [...one.children].map((part) =>
        part.matches(".class-dot") ? part.classList[1] : part.textContent || part.tagName
      )
    );
  expect(parts(within(list()).getAllByRole("tab"))).toEqual([
    ["svg", "Startseite"],
    ["svg", "blue", "Chat 1"],
    ["svg", "orange", "Chat 2"],
    ["svg", "Chat 3"],
    ["svg", "Kalender"],
    ["svg", "Neuer Chat"],
    ["svg", "blue", "Neuer Chat"],
    ["svg", "orange", "Mein Schuljahr"],
  ]);
  // The colour is never alone.
  expect(tabs().at(-1)).toBe("Mein Schuljahr, 10c Mathe");
  fireEvent.click(button("Alle Tabs"));
  expect(parts(screen.getAllByRole("menuitem"))).toEqual([
    ["svg", "Startseite"],
    ["svg", "blue", "Chat 1 · 8b Geografie"],
    ["svg", "orange", "Chat 2 · 10c Mathe"],
    ["svg", "Chat 3"],
    ["svg", "Kalender"],
    ["svg", "Neuer Chat"],
    ["svg", "blue", "Neuer Chat · 8b Geografie"],
    ["svg", "orange", "Mein Schuljahr · 10c Mathe"],
  ]);
});

test("the list of all appears when a tab gets the dot of its class and the row is full with it", async () => {
  chats = [chat(1, { class: null })];
  settings = { ...SETTINGS, tabs: [{ kind: "chat", chat: 1 }] };
  vi.spyOn(HTMLElement.prototype, "clientWidth", "get").mockReturnValue(600);
  vi.spyOn(HTMLElement.prototype, "scrollWidth", "get").mockImplementation(
    function (this: HTMLElement) {
      return 600 + 16 * this.querySelectorAll(".class-dot").length;
    },
  );
  await show();
  expect(tabs()).toEqual(["Startseite", "Chat 1"]);
  expect(screen.queryByRole("button", { name: "Alle Tabs" })).toBeNull();
  chats = [chat(1)];
  act(() => tellChats());
  expect(tabs()).toEqual(["Startseite", "Chat 1, 8b Geografie"]);
  button("Alle Tabs");
});

test("closing a tab stops nothing and keeps what was written", async () => {
  chats = [chat(1, { state: "working" }), chat(2)];
  settings = { ...SETTINGS, tabsExplained: false };
  await show();
  await openChat(1);
  write("Noch nicht fertig");
  close("Chat 1");
  expect(tabs()).toEqual(["Startseite"]);
  // Once, one line says what that means.
  screen.getByText(/^Der Tab ist zu, aber es ist nichts verloren/);
  fireEvent.click(button("Hinweis schließen"));
  for (const command of ["stop_chat", "delete_chat"]) expect(called(command)).toEqual([]);
  screen.getByRole("button", { name: /^Chat 1/ });
  await openChat(1);
  expect(field().value).toBe("Noch nicht fertig");
  close("Chat 1");
  expect(screen.queryByText(/^Der Tab ist zu/)).toBeNull();
  await settle();
  expect(settings.tabsExplained).toBe(true);
  // It comes back with the menu and with the keys.
  choose(/^Geschlossenen Tab wieder öffnen/);
  expect(isOpen()).toBe("Chat 1, 8b Geografie, Arbeitet");
  press("w", WITH);
  press("T", { ...WITH, shiftKey: true });
  await screen.findByText("Gesagt in Chat 1");
  expect(field().value).toBe("Noch nicht fertig");
  fireEvent.click(button("Menü"));
  expect(screen.getByRole("menuitem", { name: /^Geschlossenen Tab/ }).ariaDisabled).toBe("true");
});

test("a message that could not be sent says so in its tab, also when that comes later", async () => {
  await show();
  await openChat(1);
  let refuseLate = () => {};
  answers.send_message = () =>
    new Promise((_, reject) => refuseLate = () => reject({ kind: "failed" }));
  write("Hallo");
  fireEvent.click(button("Senden"));
  await vi.waitFor(() => expect(called("send_message").length).toBe(1));
  await openChat(2);
  refuseLate();
  await settle();
  expect(screen.queryByRole("alert")).toBeNull();
  fireEvent.click(tab(/^Chat 1/));
  await screen.findByRole("alert");
  expect(field().value).toBe("Hallo");
  answers.send_message = () => null;
  await vi.waitFor(() => expect(button("Senden").disabled).toBe(false));
  fireEvent.click(button("Senden"));
  await vi.waitFor(() => expect(field().value).toBe(""));
  expect(screen.queryByRole("alert")).toBeNull();
});

test("a message that is still on its way is not sent twice", async () => {
  await show();
  await openChat(1);
  let sent = () => {};
  answers.send_message = () => new Promise((done) => sent = () => done(null));
  write("Hallo");
  fireEvent.click(button("Senden"));
  await vi.waitFor(() => expect(called("send_message").length).toBe(1));
  await openChat(2);
  await openChat(1);
  expect(field().value).toBe("Hallo");
  expect(button("Senden").disabled).toBe(true);
  sent();
  await vi.waitFor(() => expect(field().value).toBe(""));
});

test("files that are still being read come to their tab", async () => {
  await show();
  await openChat(1);
  let read = () => {};
  const files = [{ id: 4, name: "Tafel.jpg", preview: null }];
  const refused = [{ name: "Film.mp4", reason: "recording" }];
  answers.add_files = () => new Promise((done) => read = () => done({ files, refused }));
  const besides = () => called("add_files").map(([, { beside }]) => beside);
  fireEvent.click(button("Fotos und Dateien hinzufügen"));
  await vi.waitFor(() => expect(called("add_files").length).toBe(1));
  await openChat(2);
  await openChat(1);
  screen.getByText("Die Dateien werden gelesen …");
  // The next ones wait for them, because all of them together have a limit.
  fireEvent.click(button("Fotos und Dateien hinzufügen"));
  await settle();
  expect(besides()).toEqual([[]]);
  read();
  await screen.findByText("Tafel.jpg");
  await vi.waitFor(() => expect(besides()).toEqual([[], [4]]));
  files.length = 0;
  read();
  await vi.waitFor(() => expect(screen.queryByText("Die Dateien werden gelesen …")).toBeNull());
  expect(screen.getByRole("alert").textContent).toContain("Film.mp4");
  await openChat(2);
  expect(screen.queryByRole("alert")).toBeNull();
  expect(screen.queryByText("Tafel.jpg")).toBeNull();
});

test("files for a chat that is deleted meanwhile go back, and the next ones are not read", async () => {
  await show();
  await openChat(1);
  let read = () => {};
  const files = [{ id: 4, name: "Tafel.jpg", preview: null }];
  answers.add_files = () => new Promise((done) => read = () => done({ files, refused: [] }));
  for (let time = 0; time < 2; time += 1) {
    fireEvent.click(button("Fotos und Dateien hinzufügen"));
  }
  await vi.waitFor(() => expect(called("add_files").length).toBe(1));
  answers.delete_chat = () => {
    chats = chats.slice(1);
    return tellChats();
  };
  fireEvent.click(screen.getAllByRole("button", { name: "Löschen: Chat 1" })[0]);
  fireEvent.click(button("Chat löschen"));
  await vi.waitFor(() => expect(tabs()).toEqual(["Startseite"]));
  read();
  await vi.waitFor(() =>
    expect(called("remove_files").map(([, given]) => given)).toEqual([{ files: [4] }])
  );
  await settle();
  expect(called("add_files").length).toBe(1);
});

test("whoever goes on without an answer to the notice has not agreed", async () => {
  settings = { ...SETTINGS, noticed: [] };
  await show();
  await openChat(1);
  write("Hallo");
  fireEvent.click(button("Senden"));
  await screen.findByRole("region", { name: "Hinweis" });
  await openChat(2);
  await openChat(1);
  expect(called("send_message")).toEqual([]);
  expect(field().value).toBe("Hallo");
  await vi.waitFor(() => expect(button("Senden").disabled).toBe(false));
});

test("a chat that is not in the list yet keeps its tab, and one that never was loses it", async () => {
  let tellFirst = () => {};
  answers.watch_chats = ({ list }) => {
    const { onmessage } = list as Channel<ChatEntry[]>;
    tellChats = () => onmessage(chats);
    tellFirst = tellChats;
    return null;
  };
  render(<App />);
  await settle();
  act(() => clickMessage(99));
  expect(tabs().length).toBe(2);
  act(() => tellFirst());
  await vi.waitFor(() => expect(tabs()).toEqual(["Startseite"]));
  answers.begin_chat = () => 9;
  await screen.findByRole("textbox", { name: "Nachricht" });
  write("Vulkane");
  fireEvent.click(button("Senden"));
  await screen.findByText("Gesagt in Chat 9");
  chats = [...chats];
  act(() => tellChats());
  expect(tabs().length).toBe(2);
});

test("a deleted chat takes its tab along", async () => {
  await show();
  await openChat(1);
  await openChat(2);
  close("Chat 2");
  await openChat(3);
  answers.delete_chat = ({ chat }) => {
    chats = chats.filter(({ id }) => id !== chat);
    return tellChats();
  };
  for (const id of [2, 1]) {
    const latest = within(screen.getByRole("region", { name: "Letzte Chats" }));
    fireEvent.click(latest.getByRole("button", { name: `Löschen: Chat ${id}` }));
    fireEvent.click(button("Chat löschen"));
    await settle();
  }
  expect(tabs()).toEqual(["Startseite", "Chat 3, 8b Geografie"]);
  // Nor does it come back.
  press("T", { ...WITH, shiftKey: true });
  expect(tabs().length).toBe(2);
});

test("the same tabs are there after a restart, except of what is gone", async () => {
  await show();
  await openChat(1);
  await openChat(2);
  fireEvent.click(button("Kalender"));
  fireEvent.click(tab(/^Chat 2/));
  await settle();
  expect(settings.tabs).toEqual([
    { kind: "chat", chat: 1 },
    { kind: "chat", chat: 2 },
    { kind: "calendar" },
  ]);
  cleanup();
  calls = [];

  chats = [chat(2, { class: 2 }), chat(3)];
  render(<App />);
  await screen.findByText("Gesagt in Chat 2");
  expect(tabs()).toEqual(["Startseite", "Chat 2, 10c Mathe", "Kalender"]);
  await settle();
  expect(settings.tabs).toEqual([{ kind: "chat", chat: 2 }, { kind: "calendar" }]);
  // The calendar is only read when it is looked at.
  expect(called("read_calendar")).toEqual([]);
  fireEvent.click(tab("Kalender"));
  await vi.waitFor(() => expect(called("read_calendar").length).toBeGreaterThan(0));
});

test("tabs that cannot be brought back stay stored", async () => {
  settings = { ...SETTINGS, tabs: [{ kind: "chat", chat: 1 }] };
  answers.watch_chats = refuse({ kind: "historyUnavailable" });
  await show();
  expect(tabs()).toEqual(["Startseite"]);
  fireEvent.click(button("Kalender"));
  await settle();
  expect(called("write_settings")).toEqual([]);
});

test("the tabs are stored with the next change when that did not work", async () => {
  await show();
  answers.write_settings = refuse({ kind: "failed" });
  const logged = vi.mocked(console.error).mock.calls.length;
  await openChat(1);
  await openChat(2);
  await settle();
  expect(called("write_settings").length).toBe(2);
  // The teacher has asked for nothing here, and the log says it once.
  expect(screen.queryByRole("alert")).toBeNull();
  expect(vi.mocked(console.error).mock.calls.length).toBe(logged + 1);
  delete answers.write_settings;
  await openChat(3);
  await settle();
  expect(settings.tabs.length).toBe(3);
});

test("a message of the computer opens the chat before the other tabs are back", async () => {
  let answer = () => {};
  settings = { ...SETTINGS, tabs: [{ kind: "chat", chat: 1 }], openTab: { kind: "chat", chat: 1 } };
  answers.read_settings = () => new Promise((done) => answer = () => done(settings));
  render(<App />);
  await settle();
  act(() => clickMessage(3));
  expect(tabs()).toEqual(["Startseite", "Chat 3, 8b Geografie"]);
  answer();
  await screen.findByText("Gesagt in Chat 3");
  expect(tabs()).toEqual(["Startseite", "Chat 1, 8b Geografie", "Chat 3, 8b Geografie"]);
  expect(isOpen()).toBe("Chat 3, 8b Geografie");
});

test("plus opens a new chat for which the class can be chosen", async () => {
  await show();
  write("Auf der Startseite");
  fireEvent.click(button("Neuer Chat in neuem Tab"));
  expect(isOpen()).toBe("Neuer Chat");
  expect(field().value).toBe("");
  // An empty one is there only once.
  press("t", WITH);
  expect(tabs().length).toBe(2);
  fireEvent.click(screen.getByRole("combobox"));
  fireEvent.click(screen.getByRole("option", { name: "10c Mathe" }));
  expect(isOpen()).toBe("Neuer Chat, 10c Mathe");
  write("Terme");
  // The next one begins with the class of the open page and has a text of its own.
  press("t", WITH);
  expect(tabs()).toEqual(["Startseite", "Neuer Chat, 10c Mathe", "Neuer Chat, 10c Mathe"]);
  expect(field().value).toBe("");
  write("Brüche");
  answers.begin_chat = () => 9;
  fireEvent.click(button("Senden"));
  await screen.findByText("Gesagt in Chat 9");
  chats = [chat(9, { class: 2, name: "Brüche", state: "working" }), ...chats];
  act(() => tellChats());
  expect(tabs())
    .toEqual(["Startseite", "Neuer Chat, 10c Mathe", "Brüche, 10c Mathe, Arbeitet"]);
  expect(called("begin_chat")[0][1]).toMatchObject({ class: 2, text: "Brüche" });
  press("Tab", { ...WITH, shiftKey: true });
  expect(field().value).toBe("Terme");
});

test("going through the classes leaves no empty tabs", async () => {
  await show();
  fireEvent.click(button("8b Geografie"));
  fireEvent.click(button("10c Mathe"));
  expect(tabs()).toEqual(["Startseite", "Neuer Chat, 10c Mathe"]);
  write("Terme");
  fireEvent.click(button("8b Geografie"));
  await openChat(1);
  expect(tabs()).toEqual(["Startseite", "Neuer Chat, 10c Mathe", "Chat 1, 8b Geografie"]);
});

test("a new chat with something in it keeps its tab", async () => {
  const goOn = async () => {
    fireEvent.click(button("8b Geografie"));
    await settle();
    const count = tabs().length;
    fireEvent.click(screen.getAllByRole("button", { name: "Tab schließen: Neuer Chat" }).at(-1)!);
    return count;
  };
  await show();
  fireEvent.click(button("10c Mathe"));
  expect(await goOn()).toBe(2);
  // Files.
  fireEvent.click(button("10c Mathe"));
  answers.add_files = () => ({
    files: [{ id: 4, name: "Tafel.jpg", preview: null }],
    refused: [],
  });
  fireEvent.click(button("Fotos und Dateien hinzufügen"));
  await screen.findByText("Tafel.jpg");
  expect(await goOn()).toBe(3);
  fireEvent.click(tab(/^Neuer Chat/));
  fireEvent.click(button("„Tafel.jpg“ entfernen"));
  expect(await goOn()).toBe(2);
  // A file that is still being read, or that was refused.
  let read = () => {};
  answers.add_files = () =>
    new Promise((done) => {
      read = () => done({ files: [], refused: [{ name: "Film.mp4", reason: "recording" }] });
    });
  fireEvent.click(button("10c Mathe"));
  fireEvent.click(button("Fotos und Dateien hinzufügen"));
  expect(await goOn()).toBe(3);
  read();
  await settle();
  fireEvent.click(tab(/^Neuer Chat/));
  await screen.findByRole("alert");
  expect(await goOn()).toBe(3);
  close("Neuer Chat");
  // Why files could not be read.
  answers.add_files = refuse({ kind: "failed" });
  fireEvent.click(button("8b Geografie"));
  fireEvent.click(button("Fotos und Dateien hinzufügen"));
  await screen.findByRole("alert");
  fireEvent.click(button("10c Mathe"));
  expect(tabs().length).toBe(3);
  close("Neuer Chat");
  close("Neuer Chat");
  // Why speaking did not work.
  fireEvent.click(button("10c Mathe"));
  answers.speech_download = () => ({ isReady: true, size: 1 });
  answers.begin_dictation = refuse({ kind: "failed" });
  fireEvent.click(button(/^(Sprechen|Diktieren|Nachricht sprechen)/));
  await screen.findByRole("alert");
  expect(await goOn()).toBe(3);
});

test("a chat begun on the start page opens in a tab of its own", async () => {
  await show();
  answers.begin_chat = () => 1;
  write("Vulkane");
  fireEvent.click(button("Senden"));
  await screen.findByText("Gesagt in Chat 1");
  expect(tabs()).toEqual(["Startseite", "Chat 1, 8b Geografie"]);
  fireEvent.click(tab("Startseite"));
  await screen.findByRole("heading", { name: "Was möchtest du vorbereiten?", level: 1 });
  expect(field().value).toBe("");
});

test("a page keeps what is half written while another tab is open", async () => {
  await show();
  fireEvent.click(button("8b Geografie"));
  fireEvent.click(button("Gedächtnis"));
  const title = () => screen.queryByRole("heading", { name: "Was sich der Agent merkt" });
  await vi.waitFor(() => expect(title()).not.toBeNull());
  fireEvent.click((await screen.findAllByRole("button", { name: /^Zeile ergänzen/ }))[0]);
  const line = () => screen.getByRole<HTMLInputElement>("textbox", { name: "Neue Zeile" });
  fireEvent.change(line(), { target: { value: "Lina hilft gern" } });
  await openChat(1);
  // Hidden, and nothing of it is read again.
  const read = called("read_notes").length;
  act(() => tellChats());
  await settle();
  expect(called("read_notes").length).toBe(read);
  expect(title()).toBeNull();
  fireEvent.click(tab(/^Gedächtnis/));
  expect(line().value).toBe("Lina hilft gern");
});

test("the keys of a browser work, but not below a dialog", async () => {
  await show();
  await openChat(1);
  await openChat(2);
  press("Tab", WITH);
  expect(isOpen()).toBe("Startseite");
  // There is nothing to close here, and nothing to stop.
  press("w", WITH);
  expect(tabs().length).toBe(3);
  press("Tab", { ...WITH, shiftKey: true });
  expect(isOpen()).toBe("Chat 2, 10c Mathe");
  fireEvent.click(button("Feedback"));
  press("w", WITH);
  press("Tab", WITH);
  expect(isOpen()).toBe("Chat 2, 10c Mathe");
  fireEvent.click(within(screen.getByRole("dialog")).getByRole("button", { name: "Schließen" }));
  // Whoever holds the key too long closes only one.
  press("w", WITH);
  press("w", { ...WITH, repeat: true });
  expect(tabs()).toEqual(["Startseite", "Chat 1, 8b Geografie"]);
  // Other keys stay what they are.
  press("w");
  press("w", { ...WITH, altKey: true });
  expect(fireEvent.keyDown(document.body, { key: "c", ...WITH })).toBe(true);
  expect(tabs().length).toBe(2);
});

test("on macOS the keys are pressed with Cmd, and the system has the buttons", async () => {
  vi.spyOn(navigator, "userAgent", "get").mockReturnValue("Macintosh; Intel Mac OS X 10_15_7");
  await show();
  await openChat(1);
  press("w", WITH);
  expect(tabs().length).toBe(2);
  press("w", { metaKey: true });
  expect(tabs().length).toBe(1);
  press("t", { metaKey: true });
  press("Tab", WITH);
  expect(isOpen()).toBe("Startseite");
  expect(screen.queryByRole("button", { name: "Maximieren" })).toBeNull();
  expect(screen.getByRole("banner").className).toContain("mac");
  answers.window_shape = () => ({ maximized: false, fullscreen: true });
  fireEvent(globalThis.window, new Event("resize"));
  await vi.waitFor(() => expect(screen.getByRole("banner").className).not.toContain("mac"));
});

test("the row can be used with the keyboard alone", async () => {
  await show();
  await openChat(1);
  await openChat(2);
  await openChat(3);
  // One of them can be reached with Tab, the others with the arrows.
  const stops = () => within(list()).getAllByRole("tab").filter(({ tabIndex }) => tabIndex === 0);
  expect(stops().map(({ ariaLabel }) => ariaLabel)).toEqual(["Chat 3, 8b Geografie"]);
  expect(screen.getByRole("tabpanel", { name: "Chat 3, 8b Geografie" })).not.toBeNull();
  const go = (key: string) => fireEvent.keyDown(document.activeElement!, { key });
  const focused = () => document.activeElement?.ariaLabel;
  tab(/^Chat 3/).focus();
  go("ArrowLeft");
  expect(focused()).toBe("Chat 2, 10c Mathe");
  expect(isOpen()).toBe("Chat 3, 8b Geografie");
  fireEvent.keyDown(document.activeElement!, { key: "Delete", ...WITH });
  expect(tabs().length).toBe(4);
  go("Delete");
  expect(tabs()).toEqual(["Startseite", "Chat 1, 8b Geografie", "Chat 3, 8b Geografie"]);
  expect(focused()).toBe("Chat 3, 8b Geografie");
  go("Home");
  go("Delete");
  expect([focused(), tabs().length]).toEqual(["Startseite", 3]);
  go("End");
  // The page goes away in which the keyboard was.
  field().focus();
  press("w", WITH);
  await vi.waitFor(() => expect(focused()).toBe("Chat 1, 8b Geografie"));
});

test("the menu at the logo leads everywhere and closes the app", async () => {
  await show();
  const menu = button("Menü");
  fireEvent.click(menu);
  expect(screen.getAllByRole("menuitem").map(({ textContent }) => textContent)).toEqual([
    "Neuer ChatStrg+T",
    "Geschlossenen Tab wieder öffnenStrg+Umschalt+T",
    "Kalender",
    "Einstellungen",
    "So funktioniert's",
    "Über die App",
    "Beenden",
  ]);
  const go = (key: string) => fireEvent.keyDown(document.activeElement!, { key });
  expect(document.activeElement?.textContent).toMatch(/^Neuer Chat/);
  go("ArrowUp");
  expect(document.activeElement?.textContent).toBe("Beenden");
  go("ArrowDown");
  go("End");
  go("Escape");
  expect(screen.queryByRole("menu")).toBeNull();
  expect(document.activeElement).toBe(menu);
  choose(/^So funktioniert's/);
  await screen.findByRole("heading", { name: "So funktioniert's" });
  choose(/^Über die App/);
  await screen.findByRole("heading", { name: "Über die App" });
  choose(/^Kalender/);
  expect(isOpen()).toBe("Kalender");
  expect(tabs()).toEqual(["Startseite", "So funktioniert's", "Einstellungen", "Kalender"]);
  choose(/^Beenden/);
  await settle();
  expect(called("change_window").map(([, given]) => given)).toEqual([{ change: "close" }]);
});

test("the buttons of the window say when they did not work", async () => {
  await show();
  fireEvent.click(button("Minimieren"));
  fireEvent.click(button("Maximieren"));
  answers.window_shape = () => ({ maximized: true, fullscreen: false });
  fireEvent(globalThis.window, new Event("resize"));
  fireEvent.click(await screen.findByRole("button", { name: "Verkleinern" }));
  expect(called("change_window").map(([, { change }]) => change))
    .toEqual(["minimize", "maximize", "maximize"]);
  expect(screen.queryByRole("alert")).toBeNull();
  // Without an answer the last shape counts, and it is only logged once.
  answers.window_shape = refuse({ kind: "failed" });
  const logged = vi.mocked(console.error).mock.calls.length;
  for (let time = 0; time < 3; time += 1) {
    fireEvent(globalThis.window, new Event("resize"));
    await settle();
  }
  expect(vi.mocked(console.error).mock.calls.length).toBe(logged + 1);
  answers.change_window = refuse({ kind: "failed" });
  fireEvent.click(button("Verkleinern"));
  await screen.findByRole("alert");
});

test("twenty tabs stay light and have a list of all", async () => {
  chats = Array.from({ length: 20 }, (_, index) => chat(index + 1));
  const pages = chats.map(({ id }) => ({ kind: "chat" as const, chat: id }));
  settings = { ...SETTINGS, tabs: pages, openTab: pages[4] };
  vi.spyOn(HTMLElement.prototype, "scrollWidth", "get").mockReturnValue(3000);
  vi.spyOn(HTMLElement.prototype, "clientWidth", "get").mockReturnValue(600);
  render(<App />);
  await screen.findByText("Gesagt in Chat 5");
  expect(tabs().length).toBe(21);
  expect(called("open_chat").length).toBe(1);
  expect(screen.getAllByText(/^Gesagt in/).length).toBe(1);
  fireEvent.click(button("Alle Tabs"));
  // It stands at the right edge, where there would be no room to the right of the button.
  expect(screen.getByRole("menu").style.right).not.toBe("");
  expect(screen.getByRole("menu").style.left).toBe("");
  expect(document.activeElement?.textContent).toBe("Chat 5 · 8b Geografie");
  fireEvent.click(screen.getByRole("menuitem", { name: /^Chat 17/ }));
  await screen.findByText("Gesagt in Chat 17");
  expect(isOpen()).toBe("Chat 17, 8b Geografie");
});

test("the mouse moves a tab and closes it with the middle button", async () => {
  await show();
  await openChat(1);
  await openChat(2);
  await openChat(3);
  // Each one is 100 wide.
  vi.spyOn(Element.prototype, "getBoundingClientRect").mockImplementation(function (this: Element) {
    const index = [...this.parentElement?.children ?? []].indexOf(this);
    return new DOMRect(index * 100, 0, 100, 40);
  });
  const mouse = (name: string, target: EventTarget, clientX: number) =>
    fireEvent(
      target as Element,
      new MouseEvent(name, { bubbles: true, button: 0, clientX }),
    );
  const names = () => tabs().map((name) => name?.split(",")[0]);
  mouse("pointerdown", tab(/^Chat 1/), 150);
  // A hand that trembles moves nothing.
  mouse("pointermove", globalThis.window, 153);
  expect(names()).toEqual(["Startseite", "Chat 1", "Chat 2", "Chat 3"]);
  mouse("pointermove", globalThis.window, 390);
  expect(names()).toEqual(["Startseite", "Chat 2", "Chat 3", "Chat 1"]);
  mouse("pointermove", globalThis.window, 5);
  expect(names()).toEqual(["Startseite", "Chat 1", "Chat 2", "Chat 3"]);
  mouse("pointermove", globalThis.window, 260);
  mouse("pointerup", globalThis.window, 260);
  fireEvent.click(tab(/^Chat 1/));
  expect(isOpen()).toBe("Chat 3, 8b Geografie");
  // The click after that counts again, also one of the keyboard.
  await settle();
  fireEvent.click(tab(/^Chat 1/));
  expect(isOpen()).toBe("Chat 1, 8b Geografie");
  mouse("pointermove", globalThis.window, 390);
  expect(names()).toEqual(["Startseite", "Chat 2", "Chat 1", "Chat 3"]);
  await settle();
  expect(settings.tabs.map((page) => page.kind === "chat" && page.chat)).toEqual([2, 1, 3]);
  fireEvent(tab(/^Chat 2/), new MouseEvent("auxclick", { bubbles: true, button: 1 }));
  expect(names()).toEqual(["Startseite", "Chat 1", "Chat 3"]);
});

const HIDE = "Seitenleiste ausblenden";
const SHOW = "Seitenleiste einblenden";
const searchOfChats = () =>
  screen.queryByRole<HTMLInputElement>("searchbox", { name: "Chats durchsuchen" });

test("the bar can be hidden on every page, keeps what was written and stays hidden after a restart", async () => {
  await show();
  await openChat(1);
  fireEvent.change(searchOfChats()!, { target: { value: "Vulkan" } });
  searchOfChats()!.focus();
  press("b", WITH);
  await settle();
  expect(searchOfChats()).toBeNull();
  expect(screen.getByText("Gesagt in Chat 1")).toBeTruthy();
  // The keyboard does not get lost with the bar.
  expect(document.activeElement).toBe(button(SHOW));
  expect(settings.barHidden).toBe(true);
  fireEvent.click(tab("Startseite"));
  expect(searchOfChats()).toBeNull();
  fireEvent.click(button(SHOW));
  await settle();
  expect(searchOfChats()?.value).toBe("Vulkan");
  expect(settings.barHidden).toBe(false);
  // Whoever writes stays where they are.
  field().focus();
  press("b", WITH);
  await settle();
  expect(document.activeElement).toBe(field());
  cleanup();
  await show();
  expect(searchOfChats()).toBeNull();
  expect(button(SHOW)).toBeTruthy();
});

test("the bar stays hidden when that cannot be stored", async () => {
  answers.write_settings = refuse({ kind: "failed" });
  await show();
  fireEvent.click(button(HIDE));
  await settle();
  expect(searchOfChats()).toBeNull();
});

test("the button of the hidden bar says what the teacher would see only there", async () => {
  chats = [
    chat(1, { state: "asks", isNew: true }),
    chat(2, { isNew: true }),
    chat(3, { state: "working" }),
    chat(4, { state: "asks" }),
  ];
  settings = { ...SETTINGS, tabs: [{ kind: "chat", chat: 4 }] };
  await show();
  const dot = () => document.querySelector(".news-dot");
  expect(dot()).toBeNull();
  fireEvent.click(button(HIDE));
  // The tab of the fourth one shows by itself that it waits.
  expect(button(`${SHOW}, Ein Chat wartet auf dich, Neues in einem Chat`)).toBeTruthy();
  expect(dot()).not.toBeNull();
  chats = [1, 2, 3, 4, 5].map((id) =>
    chat(id, { isNew: true, state: id < 3 ? "asks" : "finished" })
  );
  act(() => tellChats());
  expect(button(`${SHOW}, 2 Chats warten auf dich, Neues in 2 Chats`)).toBeTruthy();
  chats = [chat(1), chat(2), chat(3, { state: "working" }), chat(4, { state: "asks" })];
  act(() => tellChats());
  expect(button(SHOW)).toBeTruthy();
  expect(dot()).toBeNull();
});

test("a new version can be noticed without the bar", async () => {
  settings = { ...SETTINGS, barHidden: true };
  answers.find_update = () => ({ version: "9.0.0", notes: null });
  await show();
  expect(button(`${SHOW}, Neue Version verfügbar`)).toBeTruthy();
});

test("what went wrong stands above the page while the bar is hidden", async () => {
  settings = { ...SETTINGS, barHidden: true };
  answers.change_window = refuse({ kind: "failed" });
  await show();
  expect(screen.queryByRole("alert")).toBeNull();
  fireEvent.click(button("Minimieren"));
  const alert = await screen.findByRole("alert");
  expect(screen.getByRole("tabpanel").contains(alert)).toBe(true);
  // In one place only, wherever the bar is.
  fireEvent.click(button(SHOW));
  await settle();
  expect(screen.getByRole("alert").closest(".bar")).not.toBeNull();
});
