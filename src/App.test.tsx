import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { App } from "./App.tsx";
import { mondayOf, today } from "./days.ts";
import type { Channel } from "@tauri-apps/api/core";
import { WHICH_FOLDER } from "./FolderAdvice.tsx";
import type {
  Account_Serialize as Account,
  Accounts_Serialize as Accounts,
  Amount,
  BackupProblem_Serialize as BackupProblem,
  ChatEntry_Serialize as ChatEntry,
  Class_Serialize as Class,
  Entry_Serialize as Entry,
  HandedOver_Serialize as HandedOver,
  Item_Serialize as Item,
  LessonProblem,
  Listing_Serialize as Listing,
  Part,
  Preparation_Serialize as Preparation,
  Problem,
  Progress_Serialize as Progress,
  Settings_Serialize as Settings,
} from "./bindings.ts";
import { explain, explainAi, explainBackup, explainLesson } from "./problems.ts";
import { WHERE_CONTENT_GOES } from "./Welcome.tsx";

const TRUNCATED = /Du siehst nur einen Teil/;
const UNREADABLE_PARTS = /lassen sich nicht öffnen. Sie fehlen hier/;

const geography: Class = {
  id: 7,
  name: "8b Geografie",
  kind: "class" as const,
  colour: "blue",
  folders: [{ name: "Unterricht 8b", location: "/home/ada/Schule/Unterricht 8b", shared: [] }],
};
const maths: Class = {
  id: 2,
  name: "10c Mathe",
  kind: "class" as const,
  colour: "orange",
  folders: [
    { name: "Mathe", location: "/home/ada/Mathe", shared: [] },
    { name: "Prüfungen", location: "/media/stick/Prüfungen", shared: [] },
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

const NONE: Account = { state: "notConnected" };
const CONNECTED: Account = { state: "connected", email: null, free: false };

const AT = Date.UTC(2026, 11, 23, 12) / 1000;
const entry = (id: number, rest: Partial<Entry>): Entry => ({
  id,
  event: "edited",
  at: AT,
  description: null,
  removed: false,
  current: false,
  restorable: !rest.removed,
  ...rest,
});
const entries = [
  entry(3, { event: "outside", current: true }),
  entry(2, { description: "Abschnitt 1.4 ergänzt" }),
  entry(1, { event: "original" }),
];

/** Those of a teacher who knows the app. */
const SETTINGS: Settings = {
  introduced: true,
  newChats: null,
  noticed: ["chatGpt", "gemini"],
  wording: "short",
  files: { open: true, width: 440 },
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
const FIRST_START: Settings = { ...SETTINGS, introduced: false, noticed: [] };

type Command =
  | "list_classes"
  | "create_class"
  | "create_class_with_folder"
  | "rename_class"
  | "colour_class"
  | "remove_class"
  | "link_folder"
  | "unlink_folder"
  | "share_folder"
  | "make_shared_folder"
  | "missing_folders"
  | "find_folder"
  | "backup_size"
  | "save_backup"
  | "open_backup"
  | "close_backup"
  | "restore_backup"
  | "restore_end"
  | "list_files"
  | "show_history"
  | "restore_version"
  | "undo_change"
  | "open_file"
  | "show_document"
  | "file_stamp"
  | "leave_document"
  | "sign_in_chatgpt"
  | "open_licences"
  | "about_app"
  | "open_page"
  | "speech_download"
  | "read_settings"
  | "write_settings"
  | "watch_drops"
  | "watch_messages"
  | "begin_chat"
  | "send_message"
  | "see_chat"
  | "rename_chat"
  | "delete_chat"
  | "hand_over"
  | "save_lesson"
  | "open_lesson"
  | "remove_files"
  | "assign_chat"
  | "read_notes"
  | "read_templates"
  | "read_curricula"
  | "add_curriculum"
  | "read_year"
  | "read_whole_year"
  | "read_calendar"
  | "read_todos"
  | "renew_holidays"
  | "read_week"
  | "timetable_source"
  | "renew_timetable"
  | "assign_kinds"
  | "read_upcoming"
  | "read_occasions"
  | "read_situation"
  | "read_remarks"
  | "search_chats"
  | "change_window"
  | "window_shape"
  | "find_update";

let calls: [string, unknown][];
/** The settings as they are stored now, without the tabs. Storing only those is not among the calls. */
let others: string;
let answers: Record<Command, (input?: unknown) => unknown>;
let accounts: Accounts;
let chats: ChatEntry[];
/** Tells the window the chats as they are now. */
let tellChats: () => void;
/** Clicks a message of the computer about this chat, or about several. */
let clickMessage: (chat: number | null) => void;
let watching: Problem | null;
/** What else was said and done in every chat. */
let more: Item[];
/** A chat in which only its name was said. */
const chat = (id: number, rest: Partial<ChatEntry> = {}): ChatEntry => ({
  id,
  class: 7,
  name: `Chat ${id}`,
  at: AT,
  state: "finished",
  isNew: false,
  ...rest,
});
/** What the app has prepared for another class. */
const handed = (
  rest: Partial<Extract<HandedOver, { kind: "ready" }>["value"]> = {},
): HandedOver => ({
  kind: "ready",
  value: {
    origin: { chat: "Globus", class: "8b Geografie", summary: "Ziel: Orte finden." },
    files: [{ id: 21, name: "Blatt.docx", preview: null }],
    problem: null,
    ...rest,
  },
});
/** What a colleague has passed on. */
const ofColleague = (id = 31) => ({
  origin: { chat: "Der Globus", class: null, summary: "Ziel: Orte finden." },
  files: [{ id, name: "Karte.pdf", preview: null }],
  problem: null,
});
const without = ({ tabs: _tabs, openTab: _open, ...rest }: Settings) => rest;
const fail = (problem: Problem) => () => Promise.reject(problem);

beforeEach(() => {
  calls = [];
  chats = [];
  watching = null;
  more = [];
  accounts = { chatGpt: CONNECTED, gemini: NONE, grok: NONE, own: NONE, ownModel: null };
  // jsdom has no layout to scroll in. Newer browsers return a promise here.
  Element.prototype.scrollIntoView = () => Promise.resolve();
  answers = {
    list_classes: () => [geography, maths],
    create_class: () => geography,
    create_class_with_folder: () => geography,
    rename_class: () => null,
    colour_class: () => null,
    remove_class: () => null,
    link_folder: () => null,
    unlink_folder: () => null,
    share_folder: () => null,
    make_shared_folder: () => null,
    missing_folders: () => [],
    find_folder: () => null,
    backup_size: () => ({ whole: 240, withoutVersions: 12 }),
    save_backup: () => null,
    open_backup: () => null,
    close_backup: () => null,
    restore_backup: () => null,
    restore_end: () => null,
    list_files: () => listing,
    show_history: () => entries,
    restore_version: () => null,
    undo_change: () => null,
    open_file: () => null,
    show_document: () => ({ stamp: "1", content: { kind: "nothing", value: "unknownKind" } }),
    file_stamp: () => "1",
    leave_document: () => null,
    sign_in_chatgpt: () => null,
    open_licences: () => null,
    about_app: () => ({ version: "0.1.0", parts: 1678 }),
    open_page: () => null,
    speech_download: () => ({ isReady: false, size: 672_000_000 }),
    read_settings: () => SETTINGS,
    write_settings: () => null,
    watch_drops: () => null,
    watch_messages: () => null,
    begin_chat: () => 1,
    send_message: () => null,
    see_chat: () => null,
    rename_chat: () => null,
    delete_chat: () => null,
    hand_over: () => handed(),
    save_lesson: () => "/home/ada/Der Globus.zip",
    open_lesson: () => ofColleague(),
    remove_files: () => null,
    assign_chat: () => null,
    read_notes: () => [{ place: { kind: "teacher" }, notes: [] }],
    read_templates: () => [],
    read_curricula: () => ({
      school: "",
      year: null,
      subject: null,
      lower: null,
      upper: null,
      all: [],
      isDue: false,
      lowerSearch: "byHand",
      upperSearch: "byHand",
    }),
    add_curriculum: () => null,
    read_whole_year: fail({ kind: "calendarUnavailable" }),
    read_year: fail({ kind: "calendarUnavailable" }),
    read_calendar: () => ({ events: [], holidays: null }),
    read_todos: () => ({ today: "2027-01-11", all: [] }),
    renew_holidays: () => null,
    read_week: () => ({ lessons: [], letter: null, weekly: [] }),
    timetable_source: () => null,
    renew_timetable: () => null,
    assign_kinds: () => null,
    read_upcoming: () => ({ today: "2027-01-11", lessons: [], exams: [], dates: [], over: [] }),
    read_occasions: () => [],
    read_situation: fail({ kind: "lessonGone" }),
    read_remarks: () => [],
    search_chats: () => [],
    change_window: () => null,
    window_shape: () => ({ maximized: false, fullscreen: false }),
    find_update: () => null,
  };
  others = "";
  mockIPC((command, input) => {
    if (command === "write_settings") {
      const rest = without((input as { settings: Settings }).settings);
      const result = answers.write_settings(input);
      others ||= JSON.stringify(without(answers.read_settings() as Settings));
      if (JSON.stringify(rest) === others) return result;
      others = JSON.stringify(rest);
      calls.push([command, { settings: { ...rest, tabs: [], openTab: null } }]);
      return result;
    }
    calls.push([command, input]);
    if (command === "ai_accounts") return structuredClone(accounts);
    if (command === "watch_messages") {
      const { chat } = input as { chat: Channel<number | null> };
      clickMessage = (clicked) => chat.onmessage(clicked);
    }
    if (command === "watch_chats") {
      if (watching) return Promise.reject(watching);
      const { list } = input as { list: Channel<ChatEntry[]> };
      tellChats = () => list.onmessage(chats);
      return tellChats();
    }
    if (command === "open_chat") {
      const { chat, progress } = input as { chat: number; progress: Channel<Progress> };
      const known = chats.find(({ id }) => id === chat)!;
      const live = known.state === "working" ? { text: "", waiting: null } : null;
      const said = [{
        kind: "teacher" as const,
        origin: null,
        text: `Gesagt in ${known.name}`,
        places: [],
        files: [],
      }];
      const items = [...said, ...more];
      const value = {
        choice: { model: "astra" as const, effort: "balanced" as const },
        items,
        live,
        pause: null,
        next: null,
      };
      return progress.onmessage({ kind: "now", value });
    }
    return answers[command as Command](input);
  });
  vi.spyOn(console, "error").mockImplementation(() => {});
});

afterEach(() => {
  cleanup();
  clearMocks();
  vi.restoreAllMocks();
});

const tab = (name: string | RegExp) => screen.getByRole("tab", { name });
const toStart = () => fireEvent.click(tab("Startseite"));
const heading = () => screen.getByRole("heading", { level: 1 }).textContent;
const alert = () => screen.queryByRole("alert")?.textContent;
const called = (command: Command) => calls.filter(([name]) => name === command);

/** Shows the start page and opens a class. */
async function start(name = "8b Geografie") {
  render(<App />);
  fireEvent.click(await screen.findByRole("button", { name }));
  await vi.waitFor(() => expect(called("list_files").length).toBe(1));
}

/** Waits until every answer that is there has been taken in. */
const settle = () => act(async () => void await new Promise((done) => setTimeout(done)));

/** Waits until the window can be used again. */
const isReady = () =>
  vi.waitFor(() => {
    expect(screen.getByRole<HTMLButtonElement>("button", { name: "Neue Klasse" }).disabled)
      .toBe(false);
    expect(document.querySelector("[aria-busy=true]")).toBeNull();
  });

/** Reads which folder is right and goes on to the choice of the system. */
async function acceptAdvice() {
  const dialog = within(await screen.findByRole("dialog", { name: "Ordner für die neue Klasse" }));
  dialog.getByText(WHICH_FOLDER);
  fireEvent.click(dialog.getByRole("button", { name: "Ordner auswählen" }));
  await vi.waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
}

/** The advice stands on the page itself, just before the button that opens the choice of the system. */
function expectAdvice(name: string) {
  const texts = [...button(name).closest("li, section")!.querySelectorAll("p, button")]
    .map((one) => one.textContent);
  const at = texts.indexOf(WHICH_FOLDER);
  expect(at).toBeGreaterThanOrEqual(0);
  expect(texts[at + 1]).toMatch(/^Liegt bei dir alles in einem Ordner\?/);
  expect(texts[at + 2]).toBe(name);
}

/** Clicks and waits until the window can be used again. */
async function click(name: string | RegExp) {
  fireEvent.click(await screen.findByRole("button", { name }));
  await isReady();
}

/** Opens a chat from the latest ones in the bar. An open class shows its chats a second time. */
const openChat = async (name: string) => {
  const latest = within(await screen.findByRole("region", { name: "Letzte Chats" }));
  fireEvent.click(await latest.findByRole("button", { name: new RegExp(`^${name}`) }));
  await isReady();
};

/** Folders with the number of their files, and files, as they stand one below the other in the panel. */
const listed = () =>
  [...document.querySelectorAll(".folder > button, .file > :first-child")].map((row) =>
    row.textContent
  );

const closedFiles = ["Globus2", "Plan.docx"];
const allFiles = ["Globus2", "1.9 Längengrade.pptx", "1.10 Zeitzonen.pptx", "Plan.docx"];

/** The rows of the bar. The open one shows its name as a heading. */
const names = () =>
  [...document.querySelectorAll(".classes > li")].map((one) =>
    (one.querySelector("h1") ?? one).textContent
  );
const START = { name: "Was möchtest du vorbereiten?", level: 1 };

test("shows all classes first and opens one with a click", async () => {
  await start();
  expect(heading()).toBe("8b Geografie");
  await vi.waitFor(() => expect(listed()).toEqual(closedFiles));
  await click(/^Globus/);
  expect(listed()).toEqual(allFiles);
  await click(/^Globus/);
  expect(listed()).toEqual(closedFiles);
  expect(called("list_files")).toEqual([["list_files", { class: 7 }]]);
  await screen.findByText("Was möchtest du vorbereiten?");
  for (const text of [TRUNCATED, UNREADABLE_PARTS, "Nicht mehr im Ordner"]) {
    expect(screen.queryByText(text)).toBeNull();
  }
  // With one folder its name says nothing new.
  expect(screen.queryByText("Unterricht 8b")).toBeNull();
  toStart();
  await screen.findByRole("heading", START);
  expect(names()).toEqual(["8b Geografie", "10c Mathe"]);
  answers.list_files = () => ({ ...listing, ...maths });
  await click("10c Mathe");
  await vi.waitFor(() => expect(called("list_files").at(-1)![1]).toEqual({ class: 2 }));
});

test("the icon of a file shows its kind", async () => {
  const all = {
    "Plan.docx": "text",
    "FOLIEN.PPTX": "slides",
    "Noten.xlsx": "table",
    "Buch.pdf": "pdf",
    "Karte.JPG": "picture",
    "a.ggb": "other",
    // Without an ending, a name says nothing about the kind.
    "pdf": "other",
  };
  const files = Object.keys(all).map((name) => ({ folder: "Unterricht 8b", name, document: null }));
  answers.list_files = () => ({ ...listing, files });
  await start();
  for (const [name, kind] of Object.entries(all)) {
    const file = await screen.findByRole("button", { name });
    expect([...file.querySelector(".file-icon")!.classList]).toContain(kind);
  }
});

test("sorts twelve classes as teachers number them", async () => {
  const twelve = ["12", "5a", "10c", "9b", "8b", "8a", "11", "7d", "6a", "5c", "7a", "10a"];
  answers.list_classes = () => twelve.map((name, id) => ({ ...geography, id, name }));
  render(<App />);
  await screen.findByRole("heading", START);
  const sorted = ["5a", "5c", "6a", "7a", "7d", "8a", "8b", "9b", "10a", "10c", "11", "12"];
  expect(names()).toEqual(sorted);
  fireEvent.click(classMenu());
  expect(classOptions()).toEqual(["Ohne Klasse", ...sorted]);
});

/** The button that shows the chosen class and opens the list. */
const classMenu = () => screen.getByRole<HTMLButtonElement>("combobox");
const classOptions = () => screen.getAllByRole("option").map((one) => one.textContent);
function chooseClass(name: string) {
  fireEvent.click(classMenu());
  fireEvent.click(screen.getByRole("option", { name }));
}

const button = (name: string | RegExp) => screen.getByRole<HTMLButtonElement>("button", { name });
const WELCOME = { name: "Willkommen bei Korrigio Agent" };

test("the first start explains the app and leads to the first class", async () => {
  accounts = { chatGpt: NONE, gemini: NONE, grok: NONE, own: NONE, ownModel: null };
  answers.read_settings = () => FIRST_START;
  answers.list_classes = () => [];
  answers.list_files = () => ({ ...listing, name: "Unterricht 8b" });
  render(<App />);
  await screen.findByRole("heading", WELCOME);
  const page = () => screen.getByRole("main").textContent;
  for (
    const fact of [
      /Dort und in den Unterordnern liest .* Andere Ordner kann er nicht öffnen\. Klassenlisten, Noten und Schülerarbeiten gehören deshalb nicht/,
      /400 Tage/,
      /bei OpenAI .* bei Google .* die Termine daraus, was du dafür zu erledigen hast, die Stunden der Klasse mit dem, was du über sie schreibst/,
      /In einem Chat ohne Klasse gehören dazu die Namen, Termine, Stunden und Schuljahrespläne aller deiner Klassen und Bereiche/,
    ]
  ) {
    expect(page()).toMatch(fact);
  }
  // First the AI: the folder has no button yet.
  button("Weiter mit ChatGPT");
  expect(screen.queryByRole("button", { name: "Ordner auswählen" })).toBeNull();
  expect(screen.queryByLabelText("Nachricht")).toBeNull();
  answers.sign_in_chatgpt = () => {
    accounts.chatGpt = CONNECTED;
    return null;
  };
  await click("Weiter mit ChatGPT");
  await screen.findByRole("heading", { name: "ChatGPT ist verbunden" });
  await click("Verstanden");
  await screen.findByText("Verbunden mit ChatGPT");
  const noticed: Settings["noticed"] = ["chatGpt"];
  const read = { ...FIRST_START, noticed };
  expect(called("write_settings")).toEqual([["write_settings", { settings: read }]]);
  expectAdvice("Ordner auswählen");
  // The teacher cancels first.
  answers.create_class = () => null;
  await click("Ordner auswählen");
  expect(alert()).toBeUndefined();
  answers.create_class = () => {
    const made = { ...geography, name: "Unterricht 8b" };
    answers.list_classes = () => [made];
    return made;
  };
  fireEvent.click(button("Ordner auswählen"));
  // The question of the step before has the same words.
  const input = await screen.findByDisplayValue<HTMLInputElement>("Unterricht 8b");
  expect(screen.getByLabelText("Wie heißt die Klasse?")).toBe(input);
  expect(document.activeElement).toBe(input);
  expect(screen.queryByRole("button", { name: /Klasse entfernen/ })).toBeNull();
  answers.list_files = () => listing;
  answers.list_classes = () => [geography];
  fireEvent.change(input, { target: { value: "8b Geografie" } });
  await click("Name speichern");
  expect(called("rename_class")).toEqual([["rename_class", { class: 7, name: "8b Geografie" }]]);
  expect(screen.queryByLabelText(/Wie heißt die Klasse|Name der Klasse/)).toBeNull();
  // The last step is a talk, and the explanation stays until the teacher has chosen.
  screen.getByText("Eingerichtet: 8b Geografie");
  button("Gespräch beginnen");
  expect(called("write_settings").length).toBe(1);
  expect(called("list_files")).toEqual([]);
  await click("Jetzt nicht");
  await vi.waitFor(() => expect(listed()).toEqual(closedFiles));
  expect(heading()).toBe("8b Geografie");
  expect(screen.queryByRole("heading", WELCOME)).toBeNull();
  expect(called("begin_chat")).toEqual([]);
  expect(called("write_settings")).toEqual([
    ["write_settings", { settings: read }],
    ["write_settings", { settings: { ...read, introduced: true } }],
  ]);
  toStart();
  await screen.findByRole("heading", START);
});

test("at the first start the app makes the folder for the first class", async () => {
  answers.read_settings = () => FIRST_START;
  answers.list_classes = () => [];
  answers.create_class_with_folder = () => {
    answers.list_classes = () => [geography];
    return geography;
  };
  render(<App />);
  await screen.findByText("Verbunden mit ChatGPT");
  await screen.findByText(/in deinen Dokumenten unter „Korrigio Agent“/);
  const field = screen.getByLabelText("Wie heißt die Klasse?");
  fireEvent.change(field, { target: { value: "8b Geografie" } });
  await click("Neuen Ordner anlegen");
  await screen.findByText("Eingerichtet: 8b Geografie");
  expect(called("create_class_with_folder")).toEqual([
    ["create_class_with_folder", { kind: "class", name: "8b Geografie" }],
  ]);
  expect(screen.queryByLabelText("Wie heißt die Klasse?")).toBeNull();
});

test("the first start goes on without a folder, and later starts do not explain again", async () => {
  answers.read_settings = () => FIRST_START;
  answers.list_classes = () => [];
  render(<App />);
  await screen.findByText("Verbunden mit ChatGPT");
  expect(screen.queryByRole("button", { name: "Jetzt nicht" })).toBeNull();
  await click("Erst einmal ohne Ordner");
  await click("Jetzt nicht");
  await screen.findByRole("heading", START);
  expect(called("write_settings")).toEqual([
    ["write_settings", { settings: { ...FIRST_START, introduced: true } }],
  ]);
  // There is no class to choose from.
  expect(screen.queryByRole("combobox")).toBeNull();
  cleanup();

  // The sign-in has expired since then.
  accounts.chatGpt = { state: "expired", email: null };
  answers.read_settings = () => SETTINGS;
  render(<App />);
  await screen.findByRole("heading", { name: "Verbinde eine KI" });
  expect(screen.queryByRole("heading", WELCOME)).toBeNull();
});

test("the first start ends while the window for a new folder is still open", async () => {
  answers.read_settings = () => FIRST_START;
  answers.create_class = () => new Promise(() => {});
  render(<App />);
  await screen.findByRole("heading", WELCOME);
  fireEvent.click(button("Neue Klasse"));
  await acceptAdvice();
  await vi.waitFor(() => expect(called("create_class").length).toBe(1));
  fireEvent.click(button("Jetzt nicht"));
  await screen.findByRole("heading", START);
  expect(called("write_settings")).toEqual([
    ["write_settings", { settings: { ...FIRST_START, introduced: true } }],
  ]);
});

test("the first start ends with a talk if the teacher likes", async () => {
  answers.read_settings = () => FIRST_START;
  answers.begin_chat = () => {
    chats = [chat(1, { class: null, name: "Kennenlernen", state: "working" })];
    tellChats();
    return 1;
  };
  render(<App />);
  // The notice comes first, and nothing is sent when the teacher cancels there.
  await click("Gespräch beginnen");
  await screen.findByRole("heading", { name: "Bevor es mit ChatGPT losgeht" });
  await click("Abbrechen");
  expect(called("begin_chat")).toEqual([]);
  await click("Gespräch beginnen");
  let begin = () => {};
  const begun = answers.begin_chat;
  answers.begin_chat = () => new Promise((done) => begin = () => done(begun()));
  fireEvent.click(button("Verstanden"));
  // It is too late to decline as soon as the talk is on its way.
  await vi.waitFor(() => expect(called("begin_chat").length).toBe(1));
  expect(button("Jetzt nicht").disabled).toBe(true);
  begin();
  await screen.findByText("Gesagt in Kennenlernen");
  // The talk is about the teacher, also when there is a class already.
  const text = "Lern mich kennen: Stell mir ein paar Fragen zu mir und meinem Unterricht.";
  const choice = { model: "astra", effort: "balanced" };
  expect(called("begin_chat")).toEqual([
    ["begin_chat", {
      class: null,
      choice,
      text,
      places: [],
      files: [],
      background: { prepares: [], origin: null },
    }],
  ]);
  await vi.waitFor(() =>
    expect(called("write_settings").at(-1)).toEqual(
      ["write_settings", { settings: { ...FIRST_START, noticed: ["chatGpt"], introduced: true } }],
    )
  );
  toStart();
  await screen.findByRole("heading", START);
});

test("a class has a page for its curriculum, to which a new school year leads", async () => {
  const known = answers.read_curricula(undefined) as object;
  answers.read_curricula = () => ({ ...known, isDue: true });
  await start();
  await click("Ansehen");
  await screen.findByRole("heading", { name: "Lehrplan wählen" });
  expect(screen.getByRole("button", { name: "Lehrplan" }).getAttribute("aria-current")).toBe(
    "page",
  );
  expect(screen.getByRole("button", { name: "Neuer Chat" }).getAttribute("aria-current"))
    .toBeNull();
  expect(called("read_curricula").at(-1)).toEqual(["read_curricula", { class: 7 }]);
  await click("Bundesland in den Einstellungen wählen");
  await screen.findByRole("combobox", { name: /^Bundesland/ });
});

test("a talk about a class begins on the page of its memory", async () => {
  await start();
  await click("Gedächtnis");
  chats = [chat(1, { name: "Kennenlernen" })];
  answers.begin_chat = fail({ kind: "failed" });
  await click("Gespräch beginnen");
  await vi.waitFor(() => expect(alert()).toBe(explain({ kind: "failed" })));
  answers.begin_chat = () => 1;
  await click("Gespräch beginnen");
  await screen.findByText("Gesagt in Kennenlernen");
  expect(called("begin_chat").at(-1)![1]).toMatchObject({
    class: 7,
    text: "Lern diese Klasse kennen: Stell mir ein paar Fragen zu ihr.",
  });
  cleanup();

  // Without an AI nobody could ask.
  accounts.chatGpt = NONE;
  render(<App />);
  await click("8b Geografie");
  await click("Gedächtnis");
  await screen.findByRole("heading", { name: "Was sich der Agent merkt" });
  expect(screen.queryByRole("button", { name: "Gespräch beginnen" })).toBeNull();
});

test("the first start with a class only asks for an AI", async () => {
  accounts = { chatGpt: NONE, gemini: NONE, grok: NONE, own: NONE, ownModel: null };
  answers.read_settings = () => FIRST_START;
  render(<App />);
  await screen.findByRole("heading", WELCOME);
  screen.getByText(/^Eingerichtet: .*8b Geografie/);
  button("Weiter mit ChatGPT");
  expect(screen.queryByRole("button", { name: "Ordner auswählen" })).toBeNull();
});

test("somebody who used the app before is not introduced to it", async () => {
  chats = [chat(1, { class: null })];
  accounts = { chatGpt: NONE, gemini: NONE, grok: NONE, own: NONE, ownModel: null };
  answers.read_settings = () => FIRST_START;
  answers.list_classes = () => [];
  render(<App />);
  await screen.findByRole("heading", { name: "Verbinde eine KI" });
  await vi.waitFor(() => expect(called("write_settings").length).toBe(1));
});

/** The only thing that a screen reader gets for the picture. */
const PICTURE = {
  name:
    "KI-Chat: Du stellst eine Frage, die KI antwortet mit einem Text. KI-Agent: Du gibst einen " +
    "Auftrag, die KI liest Material, erstellt eine Datei und prüft das Ergebnis, wenn nötig " +
    "mehrmals. Dann bekommst du die fertige Datei.",
};

test("explains itself again, beginning with what an agent is", async () => {
  answers.list_classes = () => [];
  render(<App />);
  await click("So funktioniert's");
  await screen.findByRole("heading", { name: "So funktioniert's", level: 1 });
  const chapter = screen.getByRole("region", { name: "Was ist ein KI-Agent?" });
  within(chapter).getByText(/^Ein KI-Agent nutzt dieselbe KI, aber er kann auch handeln/);
  within(chapter).getByText(/^Auch ein Agent macht Fehler/);
  const picture = within(chapter).getByRole("img", PICTURE);
  expect(picture.children.length).toBe(1);
  expect(picture.children[0].ariaHidden).toBe("true");
  const rows = [...picture.querySelectorAll(".way")];
  expect(rows.map((row) => [...row.querySelectorAll(".step")].map((one) => one.textContent)))
    .toEqual([
      ["Frage", "KI", "Text"],
      ["Auftrag", "KI", "Material lesen", "Datei erstellen", "Ergebnis prüfen", "Fertige Datei"],
    ]);
  expect([...picture.querySelectorAll("strong")].map((one) => one.textContent))
    .toEqual(["KI-Chat", "KI-Agent"]);
  expect(chapter.textContent).not.toMatch(/LLM|Sprachmodell|Internet/);
  const fact = screen.getByText(/Andere Ordner kann er nicht öffnen/);
  expect(chapter.compareDocumentPosition(fact)).toBe(Node.DOCUMENT_POSITION_FOLLOWING);
  const intro = screen.getByText(/^Hier bereitest du deinen Unterricht mit einem KI-Agenten vor/);
  expect(chapter.compareDocumentPosition(intro)).toBe(Node.DOCUMENT_POSITION_PRECEDING);
});

test("the first start explains what an agent is as soon as the teacher asks", async () => {
  answers.read_settings = () => FIRST_START;
  render(<App />);
  await screen.findByRole("heading", WELCOME);
  const question = screen.getByText("Was ist ein KI-Agent?");
  const chapter = question.closest("details")!;
  // The system opens it with the keyboard as well.
  expect(question).toBe(chapter.querySelector(":scope > summary"));
  const intro = screen.getByText(/^Hier bereitest du deinen Unterricht mit einem KI-Agenten vor/);
  expect(intro.nextElementSibling).toBe(chapter);
  expect(chapter.open).toBe(false);
  fireEvent.click(question);
  expect(chapter.open).toBe(true);
  within(chapter).getByText(/^Ein KI-Agent nutzt dieselbe KI, aber er kann auch handeln/);
  within(chapter).getByRole("img", PICTURE);
  fireEvent.click(question);
  expect(chapter.open).toBe(false);
});

const settingsMenu = () =>
  within(screen.getByRole("navigation", { name: "Bereiche der Einstellungen" }));
/** The points of the settings that a screen reader names as open. */
const openPoints = () =>
  settingsMenu().getAllByRole("button").filter((one) => one.ariaCurrent === "page")
    .map((one) => one.textContent);
/** Opens the settings and one point of them. */
async function openSettings(point: string) {
  await click("Einstellungen");
  await click(point);
}

test("a menu divides the settings, and only the open point is shown", async () => {
  render(<App />);
  await click("Einstellungen");
  await screen.findByRole("heading", { name: "Einstellungen", level: 1 });
  expect(button("Einstellungen").getAttribute("aria-current")).toBe("page");
  const contents = {
    "KI-Zugänge": /Ein Zugang reicht/,
    "Modell und Gründlichkeit": /^Damit beginnt ein neuer Chat/,
    "Gedächtnis": /^Jeder Chat kennt/,
    "Schreibweise": /^So nennt der Agent Gruppen/,
    "Vorlagen": /^Füge ein Arbeitsblatt oder eine Präsentation/,
    "Sprechen und Vorlesen": /Zum Sprechen lädt die App einmal 672 MB/,
    "Meldungen": /^Wenn du gerade etwas anderes machst/,
    "Kalender": /^Wähle dein Bundesland/,
    "Sicherung": /^Eine Sicherung ist eine einzige Datei mit allen Klassen, Bereichen, Chats/,
    "Über die App": /^Mit dieser App bereitest du/,
  };
  const points = settingsMenu().getAllByRole("button");
  expect(points.map((one) => one.textContent)).toEqual(Object.keys(contents));
  expect(openPoints()).toEqual(["KI-Zugänge"]);
  // Buttons of the system, which work with the keyboard by themselves.
  expect(points.every((one) => one instanceof HTMLButtonElement && one.tabIndex === 0)).toBe(true);
  for (const [name, text] of Object.entries(contents)) {
    // The bar has a page with the name "Kalender" as well.
    fireEvent.click(settingsMenu().getByRole("button", { name }));
    expect(openPoints()).toEqual([name]);
    const page = within(screen.getByRole("main"));
    const [shown, ...others] = page.getAllByRole("heading", { level: 2 });
    expect([shown.textContent, others]).toEqual([name, []]);
    // The heading has the icon of the menu.
    const icon = (element: Element) => element.querySelector(".lucide")!.innerHTML;
    expect(icon(shown)).toBe(icon(settingsMenu().getByRole("button", { name })));
    const isShown = (one: Element) => one.closest("[hidden]") === null;
    expect(Object.values(contents).filter((one) => isShown(screen.getByText(one)))).toEqual([text]);
  }
  // The point stays open until the app is closed.
  toStart();
  await click("Einstellungen");
  expect(openPoints()).toEqual(["Über die App"]);
});

test("the calendar stands in the bar and needs no AI", async () => {
  accounts = { chatGpt: NONE, gemini: NONE, grok: NONE, own: NONE, ownModel: null };
  render(<App />);
  await click("Kalender");
  await screen.findByRole("heading", { name: "Kalender", level: 1 });
  const links = within(screen.getByRole("navigation", { name: "Kalender" }));
  expect(links.getAllByRole("button").map((one) => [one.textContent, one.ariaCurrent]))
    .toEqual([["Kalender", "page"]]);
  expect(called("renew_holidays").length).toBe(0);
  // The agent enters something in another chat.
  const before = called("read_calendar").length;
  chats = [chat(1)];
  act(() => tellChats());
  await vi.waitFor(() => expect(called("read_calendar").length).toBeGreaterThan(before));
});

const todo = (id: number, text: string, classId: number | null) => ({
  id,
  place: id,
  details: { class: classId, text, due: null, done: null },
  lesson: null,
});

test("what the agent enters stands on the start page and in the calendar at once", async () => {
  await start();
  toStart();
  for (const text of ["Raum buchen", "Kopieren"]) {
    if (text === "Kopieren") await click("Kalender");
    const list = within(await screen.findByRole("region", { name: "Zu erledigen" }));
    answers.read_todos = () => ({ today: "2027-01-11", all: [todo(1, text, 7)] });
    // The agent works in another chat, and only the list of the chats is told.
    chats = [...chats];
    act(() => tellChats());
    fireEvent.click(await list.findByRole("button", { name: "1 weiteren Eintrag anzeigen" }));
    await list.findByRole("button", { name: `Ändern: ${text}` });
    answers.read_todos = () => ({ today: "2027-01-11", all: [] });
  }
});

test("a chat begins about something that the teacher has to do", async () => {
  answers.read_todos = () => ({
    today: "2027-01-11",
    all: [todo(1, "Kopieren", 7), todo(2, "Fahrtkosten", null)],
  });
  await start();
  toStart();
  const texts = () =>
    called("begin_chat").map(([, input]) => {
      const { class: classId, text } = input as { class: number | null; text: string };
      return [classId, text];
    });
  answers.begin_chat = fail({ kind: "failed" });
  await click("2 weitere Einträge anzeigen");
  await click("Chat beginnen: Kopieren");
  screen.getByText(/^Zu erledigen:/);
  await click("Dabei helfen lassen");
  await vi.waitFor(() => expect(texts()).toEqual([[7, "Hilf mir dabei: „Kopieren“"]]));
  await screen.findByRole("alert");
  toStart();
  await click("2 weitere Einträge anzeigen");
  await click("Chat beginnen: Fahrtkosten");
  fireEvent.change(screen.getByRole("textbox", { name: "Nachricht" }), {
    target: { value: "Wo ist das Formular?" },
  });
  await click("Senden");
  await vi.waitFor(() =>
    expect(texts()[1]).toEqual([
      null,
      "Ich habe zu erledigen: „Fahrtkosten“.\nWo ist das Formular?",
    ])
  );
});

test("the holidays of the chosen state are renewed at the start and with every choice", async () => {
  answers.read_settings = () => ({ ...SETTINGS, state: "BY" });
  render(<App />);
  await vi.waitFor(() => expect(called("renew_holidays").length).toBe(1));
  await click("Einstellungen");
  fireEvent.click(settingsMenu().getByRole("button", { name: "Kalender" }));
  fireEvent.click(screen.getByRole("combobox", { name: "Bundesland: Bayern" }));
  fireEvent.click(screen.getByRole("option", { name: "Hessen" }));
  await vi.waitFor(() => expect(called("renew_holidays").length).toBe(2));
  const renewed = () => called("renew_holidays").map(([, input]) => input);
  expect(renewed()).toEqual([{ state: "BY" }, { state: "HE" }]);
  expect(called("write_settings")).toEqual([
    ["write_settings", { settings: { ...SETTINGS, state: "HE" } }],
  ]);
  // The calendar can be opened weeks after the start.
  toStart();
  fireEvent.click(screen.getByRole("button", { name: "Kalender" }));
  await vi.waitFor(() => expect(renewed().length).toBe(3));
  expect(called("read_calendar").at(-1)).toEqual(["read_calendar", { state: "HE" }]);
});

test("without an AI, the settings say that the model comes after it", async () => {
  accounts = { chatGpt: NONE, gemini: NONE, grok: NONE, own: NONE, ownModel: null };
  render(<App />);
  await openSettings("Modell und Gründlichkeit");
  screen.getByText(/^Verbinde zuerst eine KI/);
  expect(screen.queryAllByRole("radio")).toEqual([]);
  await click("Zu den KI-Zugängen");
  expect(openPoints()).toEqual(["KI-Zugänge"]);
});

test("the settings say when they cannot be read", async () => {
  const unreadable = /^Deine Einstellungen lassen sich nicht lesen/;
  answers.read_settings = () => new Promise(() => {});
  render(<App />);
  await openSettings("Schreibweise");
  // Until then nothing is wrong.
  expect(screen.queryByText(unreadable)).toBeNull();
  cleanup();

  answers.read_settings = fail({ kind: "failed" });
  render(<App />);
  for (const point of ["Modell und Gründlichkeit", "Schreibweise", "Meldungen"]) {
    await openSettings(point);
    const page = within(screen.getByRole("main"));
    expect(
      page.getAllByText(unreadable)
        .filter((one) => one.closest("[hidden]") === null).length,
    ).toBe(1);
  }
});

test("what has begun in a point of the settings goes on beside another one", async () => {
  accounts = { chatGpt: NONE, gemini: NONE, grok: NONE, own: NONE, ownModel: null };
  let finish = () => {};
  answers.sign_in_chatgpt = () => new Promise((_, refuse) => finish = () => refuse("unreachable"));
  render(<App />);
  await click("Einstellungen");
  fireEvent.click(await screen.findByRole("button", { name: "Weiter mit ChatGPT" }));
  await screen.findByText(/^Melde dich im Browser an/);
  await click("Schreibweise");
  answers.write_settings = fail({ kind: "failed" });
  fireEvent.click(radio(/^die Schüler:innen$/));
  await screen.findByRole("alert");
  await click("Gedächtnis");
  fireEvent.click(await screen.findByRole("button", { name: "Zeile ergänzen: Über dich" }));
  fireEvent.change(screen.getByLabelText("Neue Zeile"), { target: { value: "Realschule" } });
  await click("KI-Zugänge");
  screen.getByText(/^Melde dich im Browser an/);
  expect(alert()).toBeUndefined();
  await click("Schreibweise");
  expect(alert()).toBe(explain({ kind: "failed" }));
  await click("Gedächtnis");
  expect(screen.getByLabelText<HTMLInputElement>("Neue Zeile").value).toBe("Realschule");
  finish();
  await click("KI-Zugänge");
  await vi.waitFor(() => expect(alert()).toBe(explainAi("unreachable")));

  // The same when it succeeds, although a notice takes the place of the settings then.
  answers.sign_in_chatgpt = () => new Promise((done) => finish = () => done(CONNECTED));
  await click("Weiter mit ChatGPT");
  await click("Gedächtnis");
  accounts = { chatGpt: CONNECTED, gemini: NONE, grok: NONE, own: NONE, ownModel: null };
  finish();
  await screen.findByRole("heading", { name: "ChatGPT ist verbunden" });
  expect(screen.queryByRole("heading", { name: "Einstellungen" })).toBeNull();
  answers.write_settings = () => null;
  await click("Verstanden");
  expect(screen.getByLabelText<HTMLInputElement>("Neue Zeile").value).toBe("Realschule");
  // Another setting that cannot be stored has a message of its own.
  answers.write_settings = fail({ kind: "failed" });
  await click("Meldungen");
  fireEvent.click(screen.getByRole("checkbox"));
  await screen.findByRole("alert");
  // The problem of the wording also stays when this one is over.
  answers.write_settings = () => null;
  fireEvent.click(screen.getByRole("checkbox"));
  await vi.waitFor(() => expect(alert()).toBeUndefined());
  await click("Schreibweise");
  expect(alert()).toBe(explain({ kind: "failed" }));
});

test("the start page begins a chat in the chosen class or in none", async () => {
  render(<App />);
  await screen.findByRole("heading", START);
  expect(document.querySelector("select")).toBeNull();
  // With several classes the app does not guess.
  expect(classMenu().ariaLabel).toBe("Klasse: Ohne Klasse");
  screen.getByText(
    /^Ohne Klasse kümmert sich der Agent um alle Klassen und Bereiche.*Dafür geht an die KI, was davon in der App steht, auch deine Stunden\. An Dateien kommt er nur/,
  );
  chooseClass("10c Mathe");
  expect(screen.queryByText(/^Ohne Klasse kümmert/)).toBeNull();
  fireEvent.change(screen.getByLabelText("Nachricht"), { target: { value: "Los." } });
  // Both stay while the teacher looks at something else.
  await click("Einstellungen");
  toStart();
  expect(classMenu().ariaLabel).toBe("Klasse: 10c Mathe");
  const begin = (id: number, inClass: number | null) => () => {
    chats = [chat(id, { class: inClass, state: "working" }), ...chats];
    tellChats();
    return id;
  };
  answers.begin_chat = begin(1, 2);
  answers.list_files = () => ({ ...listing, ...maths });
  await click("Senden");
  await screen.findByText("Gesagt in Chat 1");
  expect(heading()).toBe("10c Mathe");
  expect(called("begin_chat")[0][1]).toMatchObject({ class: 2, text: "Los." });

  toStart();
  await screen.findByRole("heading", START);
  expect(classMenu().ariaLabel).toBe("Klasse: Ohne Klasse");
  expect(screen.getByLabelText<HTMLTextAreaElement>("Nachricht").value).toBe("");
  fireEvent.change(screen.getByLabelText("Nachricht"), { target: { value: "Idee" } });
  answers.begin_chat = begin(2, null);
  await click("Senden");
  await screen.findByText("Gesagt in Chat 2");
  expect(heading()).toBe("Ohne Klasse");
  screen.getByText(/^Hier kümmert sich der Agent um Termine, Schuljahrespläne/);
  expect(called("begin_chat")[1][1]).toMatchObject({ class: null });
});

test("the only class is already chosen, but the teacher can begin without it", async () => {
  answers.list_classes = () => [geography];
  render(<App />);
  await screen.findByRole("heading", START);
  expect(classMenu().ariaLabel).toBe("Klasse: 8b Geografie");
  chooseClass("Ohne Klasse");
  expect(classMenu().ariaLabel).toBe("Klasse: Ohne Klasse");
});

test("a class that is gone is no longer chosen on the start page", async () => {
  render(<App />);
  await screen.findByRole("heading", START);
  chooseClass("10c Mathe");
  answers.list_classes = () => [geography];
  fireEvent.focus(window);
  await vi.waitFor(() => expect(names()).toEqual(["8b Geografie"]));
  fireEvent.change(screen.getByLabelText("Nachricht"), { target: { value: "Los." } });
  await click("Senden");
  expect(called("begin_chat")[0][1]).toMatchObject({ class: 7 });
});

test("says when the settings cannot be stored or read, and works without them", async () => {
  answers.read_settings = () => FIRST_START;
  answers.write_settings = fail({ kind: "failed" });
  answers.list_classes = () => [];
  render(<App />);
  await click("Erst einmal ohne Ordner");
  await click("Jetzt nicht");
  await vi.waitFor(() => expect(alert()).toBe(explain({ kind: "failed" })));
  // Only the next start explains the app again.
  screen.getByRole("heading", START);
  cleanup();

  calls = [];
  answers.read_settings = fail({ kind: "failed" });
  answers.list_classes = () => [geography];
  render(<App />);
  await screen.findByRole("heading", START);
  expect(alert()).toBe(explain({ kind: "failed" }));
  // What is stored stays as it is.
  expect(called("write_settings")).toEqual([]);
});

const radio = (name: RegExp) => screen.getByRole<HTMLInputElement>("radio", { name });
const MENU = /^Modell und Gründlichkeit: /;

test("the settings hold the model and thoroughness for new chats", async () => {
  accounts.gemini = { state: "connected", email: null, free: false };
  render(<App />);
  await openSettings("Modell und Gründlichkeit");
  expect(radio(/Astra/).checked && radio(/Ausgewogen/).checked).toBe(true);
  // Two changes at once: the second one is stored after the first one and does not undo it.
  let store = () => {};
  answers.write_settings = () => new Promise((done) => store = () => done(null));
  fireEvent.click(radio(/Neon/));
  await vi.waitFor(() => expect(called("write_settings").length).toBe(1));
  const newChats = { model: "neon", effort: "balanced" };
  expect(called("write_settings")[0][1]).toEqual({ settings: { ...SETTINGS, newChats } });
  expect(radio(/Astra/).checked).toBe(true);
  store();
  answers.write_settings = () => null;
  await vi.waitFor(() => expect(radio(/Neon/).checked).toBe(true));
  toStart();
  expect((await screen.findByRole("button", { name: MENU })).textContent)
    .toBe("Gemini 4 Neon · Ausgewogen");

  // What cannot be stored does not count.
  await click("Einstellungen");
  answers.write_settings = fail({ kind: "failed" });
  fireEvent.click(radio(/Sol/));
  const section = within(screen.getByRole("region", { name: "Modell und Gründlichkeit" }));
  expect((await section.findByRole("alert")).textContent).toBe(explain({ kind: "failed" }));
  expect(screen.getAllByRole("alert").length).toBe(1);
  expect(radio(/Neon/).checked).toBe(true);
  answers.write_settings = () => null;
  fireEvent.click(radio(/Sol/));
  await vi.waitFor(() => expect(radio(/Sol/).checked).toBe(true));
  expect(alert()).toBeUndefined();
});

test("the settings hold how the agent names groups of people", async () => {
  // Also before an AI is connected.
  accounts = { chatGpt: NONE, gemini: NONE, grok: NONE, own: NONE, ownModel: null };
  render(<App />);
  await openSettings("Schreibweise");
  expect(radio(/^die Schüler$/).checked).toBe(true);
  fireEvent.click(radio(/^die Schülerinnen und Schüler$/));
  await vi.waitFor(() => expect(radio(/^die Schülerinnen und Schüler$/).checked).toBe(true));
  expect(called("write_settings"))
    .toEqual([["write_settings", { settings: { ...SETTINGS, wording: "both" } }]]);
  answers.write_settings = fail({ kind: "failed" });
  fireEvent.click(radio(/^die Schüler:innen$/));
  const section = within(screen.getByRole("region", { name: "Schreibweise" }));
  expect((await section.findByRole("alert")).textContent).toBe(explain({ kind: "failed" }));
  expect(radio(/^die Schülerinnen und Schüler$/).checked).toBe(true);
});

test("the settings turn the messages of the computer off", async () => {
  render(<App />);
  await openSettings("Meldungen");
  const box = () => screen.getByRole<HTMLInputElement>("checkbox", { name: "Meldungen zeigen" });
  expect(box().checked).toBe(true);
  fireEvent.click(box());
  await vi.waitFor(() => expect(box().checked).toBe(false));
  expect(called("write_settings"))
    .toEqual([["write_settings", { settings: { ...SETTINGS, silent: true } }]]);
  answers.write_settings = fail({ kind: "failed" });
  fireEvent.click(box());
  const section = within(screen.getByRole("region", { name: "Meldungen" }));
  expect((await section.findByRole("alert")).textContent).toBe(explain({ kind: "failed" }));
  expect(box().checked).toBe(false);
});

test("a click on a message of the computer opens the chat, or the list of several", async () => {
  chats = [chat(4), chat(5, { class: null, state: "asks", isNew: true })];
  render(<App />);
  await click("Einstellungen");
  act(() => clickMessage(4));
  await screen.findByText("Gesagt in Chat 4");
  // The bar shows the class of the chat, which the message does not name.
  screen.getByRole("heading", { name: "8b Geografie" });
  act(() => clickMessage(5));
  await screen.findByText("Gesagt in Chat 5");
  act(() => clickMessage(null));
  await screen.findByRole("region", { name: "Letzte Chats" });
  expect(screen.queryByText("Gesagt in Chat 5")).toBeNull();
});

test("two changes of the settings are stored one after the other", async () => {
  accounts = { chatGpt: NONE, gemini: NONE, grok: NONE, own: NONE, ownModel: null };
  answers.read_settings = () => FIRST_START;
  answers.sign_in_chatgpt = () => {
    accounts.chatGpt = CONNECTED;
    return null;
  };
  let store = () => {};
  answers.write_settings = () => new Promise((done) => store = () => done(null));
  render(<App />);
  await click("Weiter mit ChatGPT");
  await click("Verstanden");
  await vi.waitFor(() => expect(called("write_settings").length).toBe(1));
  fireEvent.click(await screen.findByRole("button", { name: "Jetzt nicht" }));
  await screen.findByRole("heading", START);
  expect(called("write_settings").length).toBe(1);
  store();
  await vi.waitFor(() => expect(called("write_settings").length).toBe(2));
  expect(called("write_settings")[1][1])
    .toEqual({ settings: { ...FIRST_START, introduced: true, noticed: ["chatGpt"] } });
});

test("a notice that was read counts until the app ends, also when it cannot be stored", async () => {
  answers.read_settings = () => ({ ...SETTINGS, noticed: [] });
  answers.write_settings = fail({ kind: "failed" });
  answers.begin_chat = fail({ kind: "agentWorks" });
  render(<App />);
  fireEvent.change(await screen.findByLabelText("Nachricht"), { target: { value: "Los." } });
  fireEvent.click(button("Senden"));
  await click("Verstanden");
  await vi.waitFor(() => expect(called("begin_chat").length).toBe(1));
  await screen.findByText(explain({ kind: "failed" }));
  await vi.waitFor(() => expect(button("Senden").disabled).toBe(false));
  fireEvent.click(button("Senden"));
  await vi.waitFor(() => expect(called("begin_chat").length).toBe(2));
});

test("a chosen model waits for its chat, and a missing service is connected in the settings", async () => {
  accounts.gemini = { state: "connected", email: null, free: false };
  chats = [chat(1), chat(2)];
  await start();
  await openChat("Chat 1");
  const model = async () => (await screen.findByRole("button", { name: MENU })).textContent;
  await vi.waitFor(async () => expect(await model()).toBe("GPT-6.3 Astra · Ausgewogen"));
  await click(MENU);
  fireEvent.click(radio(/Helium/));
  await openChat("Chat 2");
  await screen.findByText("Gesagt in Chat 2");
  expect(await model()).toBe("GPT-6.3 Astra · Ausgewogen");
  await openChat("Chat 1");
  await screen.findByText("Gesagt in Chat 1");
  expect(await model()).toBe("Gemini Helium · Ausgewogen");
  cleanup();

  calls = [];
  accounts = { ...accounts, chatGpt: NONE };
  await start();
  await openSettings("Über die App");
  await click("8b Geografie");
  await openChat("Chat 1");
  // Whatever was open last, the teacher comes to what they need.
  await click("ChatGPT verbinden");
  await screen.findByRole("heading", { name: "Einstellungen", level: 1 });
  expect(openPoints()).toEqual(["KI-Zugänge"]);
});

test("nothing is chosen when the teacher goes back from the advice about the folder", async () => {
  answers.timetable_source = () => timetable;
  render(<App />);
  const isClosed = () => vi.waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  await click("Neue Klasse");
  await screen.findByText(WHICH_FOLDER);
  expect(WHICH_FOLDER).toMatch(
    /ohne Klassenlisten, Noten oder Schülerarbeiten\. .* auch die Unterordner\.$/,
  );
  screen.getByText(/^Liegt bei dir alles in einem Ordner\? Dann wähle darin den Unterordner/);
  await click("Abbrechen");
  await isClosed();
  await click("Neue Klasse");
  fireEvent(await screen.findByRole("dialog"), new Event("cancel", { cancelable: true }));
  await isClosed();

  // The same from the timetable, whose menu stays as it was.
  await click("Kalender");
  await click("Klassen zuordnen");
  await screen.findByText("Verbunden mit untis.test");
  const kind = () => screen.getByRole("combobox", { name: /^Bio 9a:/ }).textContent;
  const before = kind();
  fireEvent.click(screen.getByRole("combobox", { name: /^Bio 9a:/ }));
  fireEvent.click(screen.getByRole("option", { name: "Neue Klasse anlegen …" }));
  await click("Abbrechen");
  await isClosed();
  expect(kind()).toBe(before);
  expect(called("create_class")).toEqual([]);
});

test("a new class can keep the name of its folder and be changed later", async () => {
  answers.list_classes = () => [];
  answers.create_class = () => {
    answers.list_classes = () => [geography];
    return geography;
  };
  render(<App />);
  fireEvent.click(await screen.findByRole("button", { name: "Neue Klasse" }));
  await acceptAdvice();
  await screen.findByLabelText("Wie heißt die Klasse?");
  await click("Klasse bearbeiten");
  await screen.findByRole("button", { name: "Gedächtnis" });
  await click("Klasse bearbeiten");
  await screen.findByLabelText("Name der Klasse");
  expectAdvice("Ordner hinzufügen");
  screen.getByRole("button", { name: "Klasse entfernen …" });
});

/** 8b with a parallel class, which has two folders. */
const parallel: Class = {
  id: 3,
  name: "8a Geografie",
  kind: "class" as const,
  colour: "green",
  folders: [
    { name: "8a", location: "/home/ada/Schule/8a", shared: [] },
    { name: "Karten", location: "/home/ada/Schule/Karten", shared: [] },
  ],
};
/** A task beside the classes. */
const upperYears: Class = {
  id: 9,
  name: "Abiturkoordination",
  kind: "area" as const,
  colour: "teal",
  folders: [{ name: "Oberstufe", location: "/home/ada/Oberstufe", shared: [] }],
};
const BOTH = "8a Geografie und 8b Geografie gemeinsam";
const sharedWith = ({ id, name, kind }: Class, part: string | null = null) => ({
  class: id,
  name,
  kind,
  part,
});
const withFolder = (one: Class, other: Class): Class => ({
  ...one,
  folders: [...one.folders, {
    name: BOTH,
    location: `/home/ada/Schule/${BOTH}`,
    shared: [sharedWith(other)],
  }],
});

/** The names in a section of the bar. */
const namesIn = (section: string) =>
  within(screen.getByRole("region", { name: section })).queryAllByRole("listitem")
    .map((one) => (one.querySelector("h1") ?? one).textContent);

test("a new area gets its folder and its name, and stands below the classes", async () => {
  render(<App />);
  await screen.findByText(/^Für andere Aufgaben an der Schule/);
  expect(namesIn("Bereiche")).toEqual([]);
  answers.create_class = () => {
    answers.list_classes = () => [upperYears, geography, maths];
    return upperYears;
  };
  fireEvent.click(await screen.findByRole("button", { name: "Neuer Bereich" }));
  const dialog = within(
    await screen.findByRole("dialog", { name: "Ordner für den neuen Bereich" }),
  );
  // The same words as for a class.
  dialog.getByText(WHICH_FOLDER);
  fireEvent.click(dialog.getByRole("button", { name: "Ordner auswählen" }));
  await vi.waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  const field = await screen.findByLabelText<HTMLInputElement>("Wie heißt der Bereich?");
  expect(called("create_class")).toEqual([["create_class", { kind: "area" }]]);
  fireEvent.change(field, { target: { value: "Oberstufe" } });
  await click("Name speichern");
  expect(called("rename_class")).toEqual([["rename_class", { class: 9, name: "Oberstufe" }]]);
  expect(heading()).toBe("Abiturkoordination");
  expect(namesIn("Klassen")).toEqual(["8b Geografie", "10c Mathe"]);
  expect(screen.queryByText(/^Für andere Aufgaben an der Schule/)).toBeNull();
});

test("the app makes the folder for a new area, which has its name already", async () => {
  answers.create_class_with_folder = () => {
    answers.list_classes = () => [upperYears, geography, maths];
    return upperYears;
  };
  await start();
  await click("Neuer Bereich");
  const dialog = within(await screen.findByRole("dialog"));
  const make = dialog.getByRole<HTMLButtonElement>("button", { name: "Neuen Ordner anlegen" });
  const field = dialog.getByLabelText("Wie heißt der Bereich?");
  fireEvent.change(field, { target: { value: "  " } });
  expect(make.disabled).toBe(true);
  fireEvent.change(field, { target: { value: "Abiturkoordination" } });
  fireEvent.click(make);
  await vi.waitFor(() => expect(heading()).toBe("Abiturkoordination"));
  expect(called("create_class_with_folder")).toEqual([
    ["create_class_with_folder", { kind: "area", name: "Abiturkoordination" }],
  ]);
  expect(called("create_class")).toEqual([]);
  expect(screen.queryByRole("dialog")).toBeNull();
  // Nobody is asked for the name a second time.
  expect(screen.queryByLabelText("Wie heißt der Bereich?")).toBeNull();
});

test("says when the app cannot make a folder", async () => {
  const problem: Problem = { kind: "noNewFolder" };
  answers.create_class_with_folder = fail(problem);
  await start();
  await click("Neue Klasse");
  const dialog = within(await screen.findByRole("dialog"));
  const field = dialog.getByLabelText("Wie heißt die Klasse?");
  fireEvent.change(field, { target: { value: "8c" } });
  fireEvent.click(dialog.getByRole("button", { name: "Neuen Ordner anlegen" }));
  await vi.waitFor(() => expect(alert()).toBe(explain(problem)));
});

test("an area has nothing that only lessons need", async () => {
  answers.list_classes = () => [geography, maths, upperYears];
  chats = [chat(5, { class: 9, name: "Kurswahl" }), chat(6, { class: 7, name: "Globus" })];
  render(<App />);
  await click("Abiturkoordination");
  await screen.findByRole("heading", { name: "Was steht an?" });
  expect(screen.getByLabelText<HTMLTextAreaElement>("Nachricht").placeholder).toMatch(/Kurse/);
  for (const name of ["Lehrplan", "Mein Schuljahr"]) {
    expect(screen.queryByRole("button", { name })).toBeNull();
  }
  expect(called("read_curricula")).toEqual([]);
  await click("Bereich bearbeiten");
  await screen.findByRole("heading", { name: "Ordner dieses Bereichs" });
  expect(screen.queryByText("Parallelklasse")).toBeNull();
  await click("Bereich entfernen …");
  screen.getByText(/^Der Bereich verschwindet aus der App, seine Termine/);
  await click("Bereich bearbeiten");

  await openChat("Kurswahl");
  await screen.findByRole("heading", { name: "Kurswahl", level: 2 });
  for (const name of LESSON_BUTTONS) expect(screen.queryByRole("button", { name })).toBeNull();
  await openChat("Globus");
  await screen.findByRole("heading", { name: "Globus", level: 2 });
  for (const name of LESSON_BUTTONS) screen.getByRole("button", { name });
  // Something of a lesson only goes to a class, and so 10c is the only choice.
  fireEvent.click(button("Für eine andere Klasse verwenden"));
  const dialog = within(await screen.findByRole("dialog"));
  expect(dialog.getByRole("combobox").ariaLabel).toBe("Klasse: 10c Mathe");
});

test("the lessons of a timetable program can only belong to a class", async () => {
  answers.list_classes = () => [geography, maths, upperYears];
  answers.timetable_source = () => timetable;
  render(<App />);
  await click("Einstellungen");
  fireEvent.click(settingsMenu().getByRole("button", { name: "Kalender" }));
  fireEvent.click(await screen.findByRole("combobox", { name: /^Bio 9a:/ }));
  expect(screen.getAllByRole("option").map((one) => one.textContent))
    .toEqual(["8b Geografie", "10c Mathe", "Neue Klasse anlegen …", "Nicht zeigen"]);
});

const LESSON_BUTTONS = [
  "Stunden zuordnen",
  "Für eine andere Klasse verwenden",
  "An Kollegen weitergeben",
];

test("the start page and a chat without a class offer the areas after the classes", async () => {
  answers.list_classes = () => [upperYears, geography, maths];
  chats = [chat(5, { class: null, name: "Idee" })];
  render(<App />);
  await screen.findByRole("heading", START);
  expect(classMenu().ariaLabel).toBe("Klasse oder Bereich: Ohne Klasse");
  fireEvent.click(classMenu());
  expect(screen.getAllByRole("option").map((one) => one.textContent))
    .toEqual(["Ohne Klasse", "8b Geografie", "10c Mathe", "Abiturkoordination"]);
  fireEvent.click(screen.getByRole("option", { name: "Abiturkoordination" }));
  await screen.findByRole("heading", { name: "Was steht an?", level: 1 });
  fireEvent.change(screen.getByLabelText("Nachricht"), { target: { value: "Los." } });
  await click("Senden");
  expect(called("begin_chat")[0][1]).toMatchObject({ class: 9, text: "Los." });

  await openChat("Idee");
  fireEvent.click(
    await screen.findByRole("combobox", {
      name: /^Zu welcher Klasse oder welchem Bereich gehört dieser Chat\?/,
    }),
  );
  fireEvent.click(screen.getByRole("option", { name: "Abiturkoordination" }));
  await click("Zuordnen");
  expect(called("assign_chat")).toEqual([["assign_chat", { chat: 5, class: 9 }]]);
});

test("a folder that a class shares with an area is still one of its own", async () => {
  const own = "Diese Klasse hat keinen Ordner für sich allein.";
  const shared = (other: Class): Class => ({
    ...geography,
    folders: [{ ...geography.folders[0], shared: [sharedWith(other)] }],
  });
  answers.list_classes = () => [shared(upperYears), maths, upperYears];
  render(<App />);
  await click("8b Geografie");
  await click("Klasse bearbeiten");
  await screen.findByText("Geteilt mit Abiturkoordination", { selector: ".edit *" });
  expect(screen.queryByText(new RegExp(own))).toBeNull();
  cleanup();
  answers.list_classes = () => [shared(maths), maths, upperYears];
  render(<App />);
  await click("8b Geografie");
  await click("Klasse bearbeiten");
  await screen.findByText(new RegExp(own));
});

/** Opens the dialog for the parallel class of the open one. */
async function openSharing() {
  await click("Klasse bearbeiten");
  await click("Mit Parallelklasse teilen");
  return within(await screen.findByRole("dialog", { name: "Mit Parallelklasse teilen" }));
}
const options = () =>
  screen.getAllByRole<HTMLInputElement>("radio", { name: /gemeinsamen Ordner|Ordner von/ })
    .map((
      one,
    ) => [one.closest("label")!.querySelector("span")!.firstChild!.textContent, one.checked]);
const shareWith = async (name: string) => {
  fireEvent.click(screen.getByRole("combobox", { name: /^Teilen mit:/ }));
  fireEvent.click(await screen.findByRole("option", { name }));
};

test("two parallel classes get a new folder, and the agent can suggest what belongs there", async () => {
  answers.list_classes = () => [geography, parallel, maths];
  answers.make_shared_folder = () => {
    answers.list_classes = () => [
      withFolder(geography, parallel),
      withFolder(parallel, geography),
      maths,
    ];
    return BOTH;
  };
  answers.begin_chat = () => 9;
  await start();
  const dialog = await openSharing();
  const share = () => dialog.getByRole<HTMLButtonElement>("button", { name: "Ordner teilen" });
  expect(share().disabled).toBe(true);
  expect(dialog.queryAllByRole("radio")).toEqual([]);
  await shareWith("8a Geografie");
  expect(options()).toEqual([
    ["Einen neuen gemeinsamen Ordner", true],
    ["Unterricht 8b", false],
    ["8a", false],
    ["Karten", false],
  ]);
  fireEvent.click(share());
  await dialog.findByText(/^8a Geografie und 8b Geografie haben jetzt den gemeinsamen Ordner/);
  expect(called("make_shared_folder")).toEqual([
    ["make_shared_folder", { class: 7, with: 3 }],
  ]);
  chats = [chat(9, { state: "working" })];
  fireEvent.click(dialog.getByRole("button", { name: "Material vorschlagen lassen" }));
  await vi.waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  const [, begun] = called("begin_chat")[0] as [string, { class: number; text: string }];
  expect(begun.class).toBe(7);
  expect(begun.text).toContain(`den Ordner „${BOTH}“ mit 8a Geografie.`);
  act(() => tellChats());
  await screen.findByRole("tab", { selected: true, name: /Chat 9/ });
});

test("a folder that is there already can be shared from both sides", async () => {
  answers.list_classes = () => [geography, parallel];
  await start();
  for (
    const [name, input] of [
      ["Unterricht 8b", { class: 7, name: "Unterricht 8b", with: 3 }],
      ["Karten", { class: 3, name: "Karten", with: 7 }],
    ] as const
  ) {
    // With only one other class it is chosen already.
    const dialog = await openSharing();
    fireEvent.click(dialog.getByRole("radio", { name: new RegExp(`^${name}`) }));
    fireEvent.click(dialog.getByRole("button", { name: "Ordner teilen" }));
    await vi.waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    expect(called("share_folder").at(-1)).toEqual(["share_folder", input]);
    await isReady();
    await click("Klasse bearbeiten");
  }
  expect(called("make_shared_folder")).toEqual([]);

  // The panel with the files says it at once, also when the window was never left.
  expect(document.querySelector(".files-list .shared")).toBeNull();
  const [folder] = geography.folders;
  const both = { ...geography, folders: [{ ...folder, shared: [sharedWith(parallel)] }] };
  answers.share_folder = () => {
    answers.list_classes = () => [both, parallel];
    answers.list_files = () => ({ ...listing, ...both });
    return null;
  };
  const dialog = await openSharing();
  fireEvent.click(dialog.getByRole("radio", { name: /^Unterricht 8b/ }));
  fireEvent.click(dialog.getByRole("button", { name: "Ordner teilen" }));
  await vi.waitFor(() =>
    expect(document.querySelector(".files-list .shared")?.textContent)
      .toBe("Geteilt mit 8a Geografie")
  );
});

test("without a connected service nothing is offered for a new folder", async () => {
  accounts = { chatGpt: NONE, gemini: NONE, grok: NONE, own: NONE, ownModel: null };
  answers.list_classes = () => [geography, parallel];
  answers.make_shared_folder = () => BOTH;
  await start();
  const dialog = await openSharing();
  fireEvent.click(dialog.getByRole("button", { name: "Ordner teilen" }));
  fireEvent.click(await dialog.findByRole("button", { name: "Fertig" }));
  expect(screen.queryByRole("dialog")).toBeNull();
});

test("a third class is offered the folder that the others share", async () => {
  const third: Class = { ...geography, id: 4, name: "8c Geografie" };
  answers.list_classes = () => [
    withFolder(geography, parallel),
    withFolder(parallel, geography),
    third,
  ];
  await start("8c Geografie");
  await openSharing();
  await shareWith("8a Geografie");
  expect(options().find(([, isChosen]) => isChosen)).toEqual([BOTH, true]);
  fireEvent.click(screen.getByRole("button", { name: "Abbrechen" }));
  // The two that share it already are not asked for it again.
  await click("8b Geografie");
  await openSharing();
  await shareWith("8a Geografie");
  expect(options().map(([name]) => name)).not.toContain(BOTH);
  expect(options()[0]).toEqual(["Einen neuen gemeinsamen Ordner", true]);
});

test("says where no folder can be made and lets the teacher choose another one", async () => {
  answers.list_classes = () => [geography, parallel];
  const problem: Problem = { kind: "noFolderBeside", files: ["Unterricht 8b"] };
  answers.make_shared_folder = fail(problem);
  await start();
  const dialog = await openSharing();
  fireEvent.click(dialog.getByRole("button", { name: "Ordner teilen" }));
  expect((await dialog.findByRole("alert")).textContent).toBe(explain(problem));
  expect(explain(problem)).toContain("„Unterricht 8b“");
  fireEvent.click(dialog.getByRole("radio", { name: /^Karten/ }));
  const gone: Problem = { kind: "folderUnreadable", files: ["Karten"] };
  answers.share_folder = fail(gone);
  fireEvent.click(dialog.getByRole("button", { name: "Ordner teilen" }));
  await dialog.findByText(explain(gone));
  answers.share_folder = () => null;
  fireEvent.click(dialog.getByRole("button", { name: "Ordner teilen" }));
  await vi.waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
});

test("a class says what it shares and when it has nothing for itself", async () => {
  const third: Class = { ...parallel, id: 4, name: "10a Geografie" };
  const only = (shared: Class["folders"][0]["shared"]) => () => [
    { ...geography, folders: [{ ...geography.folders[0], shared }] },
    parallel,
  ];
  const nothingOwn = /^Diese Klasse hat keinen Ordner für sich allein/;
  answers.list_classes = only([sharedWith(third), sharedWith(parallel, "Globus")]);
  await start();
  await click("Klasse bearbeiten");
  screen.getByText("Geteilt mit 10a Geografie. Unterordner „Globus“ geteilt mit 8a Geografie");
  screen.getByText(nothingOwn);
  answers.list_classes = only([sharedWith(parallel, "Globus")]);
  fireEvent.focus(globalThis.window);
  await screen.findByText("Unterordner „Globus“ geteilt mit 8a Geografie");
  expect(screen.queryByText(nothingOwn)).toBeNull();
});

test("the panel with the files says which folder is shared", async () => {
  await start();
  await vi.waitFor(() => expect(listed()).toEqual(closedFiles));
  expect(document.querySelector(".files-list .shared")).toBeNull();
  // The list is read again as soon as the class shares something, and one folder has no row for it.
  const [folder] = geography.folders;
  const alone = { ...geography, folders: [{ ...folder, shared: [sharedWith(parallel)] }] };
  answers.list_classes = () => [alone, parallel];
  answers.list_files = () => ({ ...listing, ...alone });
  fireEvent.focus(globalThis.window);
  await screen.findByText("Geteilt mit 8a Geografie");
  expect(listed()).toEqual(closedFiles);
  const two = withFolder(geography, parallel);
  answers.list_classes = () => [two, parallel];
  answers.list_files = () => ({ ...listing, ...two });
  fireEvent.focus(globalThis.window);
  await vi.waitFor(() =>
    expect(listed()).toEqual(["Unterricht 8b3", `${BOTH}Geteilt mit 8a Geografie0`])
  );
});

test("a single class says how it can share its folder", async () => {
  answers.list_classes = () => [geography];
  await start();
  await click("Klasse bearbeiten");
  screen.getByText(/Lege dafür zuerst die andere Klasse an/);
  expect(screen.queryByRole("button", { name: "Mit Parallelklasse teilen" })).toBeNull();
});

/** When the teacher comes back twice, the first question gets its answer only after the second one. */
async function overtake(command: Command, older: () => unknown, newer: () => unknown) {
  let answer = () => {};
  answers[command] = () => new Promise((done) => answer = () => done(older()));
  for (const next of [null, newer]) {
    if (next) answers[command] = next;
    const asked = called(command).length;
    fireEvent.focus(globalThis.window);
    await vi.waitFor(() => expect(called(command).length).toBeGreaterThan(asked));
  }
  await act(() => Promise.resolve(answer()));
}

test("an answer that comes too late changes nothing", async () => {
  await start();
  const refused = fail({ kind: "failed" });
  const [first] = listing.files;
  const newer = () => ({ ...listing, files: [{ ...first, folder: "Unterricht 8b" }] });
  for (const older of [() => listing, refused]) {
    await overtake("list_files", older, newer);
    expect(listed()).toEqual(["1.10 Zeitzonen.pptx"]);
    expect(screen.queryByRole("alert")).toBeNull();
  }
  const renamed = () => [{ ...geography, name: "9b Geografie" }];
  for (const older of [() => [geography, maths], refused]) {
    await overtake("list_classes", older, renamed);
    expect(names()).toEqual(["9b Geografie"]);
    expect(screen.queryByRole("alert")).toBeNull();
  }
});

test("a history and missing folders that are read again are the newest ones", async () => {
  await start();
  await click(/^Globus/);
  await click("Verlauf von 1.9 Längengrade.pptx");
  await screen.findByText(/Abschnitt 1.4 ergänzt/);
  const newer = () => [entry(4, { description: "Karte getauscht", current: true })];
  for (const older of [() => entries, fail({ kind: "failed" })]) {
    await overtake("show_history", older, newer);
    screen.getByText(/Karte getauscht/);
    expect(screen.queryByText(/Abschnitt 1.4 ergänzt/)).toBeNull();
    expect(screen.queryByRole("alert")).toBeNull();
  }
  // It is closed before the answer is there.
  let answer = () => {};
  answers.show_history = () => new Promise((done) => answer = () => done(entries));
  const asked = called("show_history").length;
  fireEvent.focus(globalThis.window);
  await vi.waitFor(() => expect(called("show_history").length).toBeGreaterThan(asked));
  await click("Verlauf von 1.9 Längengrade.pptx");
  await act(() => Promise.resolve(answer()));
  expect(document.querySelector(".versions")).toBeNull();

  toStart();
  const gone = { class: 7, className: "8b Geografie", name: "8b", location: "/weg" };
  for (const older of [() => [], fail({ kind: "failed" })]) {
    await overtake("missing_folders", older, () => [gone]);
    screen.getByRole("heading", { name: "Ein Ordner fehlt" });
  }
});

test("changes the folders of a class", async () => {
  await start();
  await click("Klasse bearbeiten");
  await screen.findByText("/home/ada/Schule/Unterricht 8b");
  // The only folder stays.
  expect(screen.queryByRole("button", { name: /aus der Klasse nehmen/ })).toBeNull();
  answers.link_folder = fail({ kind: "folderOverlaps", files: ["Unterricht 8b"] });
  await click("Ordner hinzufügen");
  expect(alert()).toMatch(/überschneidet sich mit „Unterricht 8b“\./);
  answers.link_folder = () => null;
  answers.list_classes = () => [{ ...geography, folders: maths.folders }];
  answers.list_files = () => ({ ...listing, folders: maths.folders, files: [] });
  await click("Ordner hinzufügen");
  expect(alert()).toBeUndefined();
  // Also beside the chat.
  await vi.waitFor(() => expect(listed()).toEqual(["Mathe0", "Prüfungen0"]));
  expect(called("link_folder").at(-1)![1]).toEqual({ class: 7 });
  await click("Ordner Prüfungen aus der Klasse nehmen");
  expect(called("unlink_folder")).toEqual([["unlink_folder", { class: 7, name: "Prüfungen" }]]);
});

/** The colours of the classes in this part of the page. */
const dots = (selector: string) =>
  [...document.querySelectorAll(`${selector} .class-dot`)].map((dot) => dot.classList[1]);

test("the open class has its chats first, and then its pages", async () => {
  chats = [chat(1)];
  await start();
  const buttons = () =>
    [...document.querySelectorAll(".open-class button")].map((one) =>
      one.ariaLabel ?? one.textContent
    );
  const pages = ["Gedächtnis", "Lehrplan", "Mein Schuljahr"];
  await vi.waitFor(() =>
    expect(buttons()).toEqual([
      "Neuer Chat",
      "Klasse bearbeiten",
      "Chat 1, Fertig, 23.12.2026",
      "Umbenennen: Chat 1",
      "Löschen: Chat 1",
      ...pages,
    ])
  );
  await click("Klasse bearbeiten");
  expect(screen.queryByRole("button", { name: "Neuer Chat" })).toBeNull();
});

test("the start page and the calendar show the colour of each class", async () => {
  const day = today();
  const occasion = (id: number, of: number | null, title: string | null) => ({
    parts: [{ kind: "date" as const, id }],
    class: of,
    title,
    first: day,
    last: day,
    begins: "08:00",
    ends: "08:45",
    room: "",
    state: "held" as const,
    isFinished: false,
  });
  const nothing = { chats: [], chosen: [], files: [] };
  answers.read_upcoming = () => ({
    today: day,
    lessons: [{ occasion: occasion(1, 2, null), ...nothing }],
    exams: [
      { occasion: occasion(2, 7, "Test"), ...nothing },
      { occasion: occasion(3, null, "Prüfung"), ...nothing },
    ],
    dates: [],
    over: [{ occasion: occasion(4, 7, null), remark: null }],
  });
  const event = (id: number, of: number | null) => ({
    id,
    details: {
      class: of,
      kind: "exam",
      title: `Termin ${id}`,
      first: day,
      last: day,
      begins: null,
      ends: null,
      note: "",
    },
  });
  answers.read_calendar = () => ({
    events: [event(1, 7), event(2, null), event(3, 2)],
    holidays: null,
  });
  answers.read_week = () => ({
    lessons: [7, null, 2].map((of, index) => ({
      origin: { kind: "single", id: index },
      class: of,
      title: "Fach",
      number: null,
      day,
      begins: "08:00",
      ends: "08:45",
      room: "",
      state: "held",
    })),
    letter: null,
    weekly: [],
    marks: [],
  });
  render(<App />);
  await vi.waitFor(() => expect(dots(".upcoming li")).toEqual(["orange", "blue"]));
  expect(dots(".went")).toEqual(["blue"]);
  await click("Kalender");
  await vi.waitFor(() => expect(dots(".month-and-next td")).toEqual(["blue", "orange"]));
  expect(dots(".next")).toEqual(["blue", "orange"]);
  await click("Woche");
  await vi.waitFor(() => expect(dots(".week .lesson")).toEqual(["blue", "orange"]));
  expect(dots(".week .event")).toEqual(["blue", "orange"]);
});

test("each class has a colour, which the teacher can change", async () => {
  chats = [chat(2, { class: 2 }), chat(1), chat(3, { class: null })];
  await start();
  await vi.waitFor(() => expect(dots(".chats")).toEqual(["orange", "blue"]));
  expect(dots(".classes")).toEqual(["blue", "orange"]);
  await click("Klasse bearbeiten");
  expect(screen.getByRole<HTMLInputElement>("radio", { name: "Blau" }).checked).toBe(true);
  answers.colour_class = fail({ kind: "failed" });
  fireEvent.click(screen.getByRole("radio", { name: "Rot" }));
  await vi.waitFor(() => expect(alert()).toBe(explain({ kind: "failed" })));
  expect(screen.getByRole<HTMLInputElement>("radio", { name: "Blau" }).checked).toBe(true);
  calls = [];
  answers.colour_class = () => {
    answers.list_classes = () => [{ ...geography, colour: "green" }, maths];
    return null;
  };
  fireEvent.click(screen.getByRole("radio", { name: "Grün" }));
  await vi.waitFor(() => expect(dots(".chats")).toEqual(["orange", "green"]));
  expect(called("colour_class")).toEqual([["colour_class", { class: 7, colour: "green" }]]);
  // The teacher can go on trying, and reads the name of what they have chosen.
  screen.getByText("Farbe der Klasse: Grün");
  expect(screen.getByRole<HTMLInputElement>("radio", { name: "Grün" }).checked).toBe(true);
  expect(dots(".open-class .title")).toEqual(["green"]);
});

test("removes a class only after a question", async () => {
  await start();
  await click("Klasse bearbeiten");
  await click("Klasse entfernen …");
  expect(alert()).toMatch(
    /ihre Termine und Stunden und was für sie zu erledigen ist, verschwinden aus dem Kalender/,
  );
  expect(alert()).toMatch(
    /was du über ihre Stunden geschrieben hast und welche Chats und Dateien zu/,
  );
  expect(alert()).toMatch(/Deine Dateien bleiben, wo sie sind/);
  await click("Behalten");
  expect(called("remove_class")).toEqual([]);
  await click("Klasse entfernen …");
  answers.list_classes = () => [maths];
  const looked = called("timetable_source").length;
  await click("Klasse entfernen");
  expect(called("remove_class")).toEqual([["remove_class", { class: 7 }]]);
  // Its lessons have gone too.
  await vi.waitFor(() => expect(called("timetable_source").length).toBeGreaterThan(looked));
  await screen.findByRole("heading", START);
  await vi.waitFor(() => expect(names()).toEqual(["10c Mathe"]));
});

const lesson: Preparation = {
  occasion: {
    parts: [{ kind: "weekly", id: 3, day: "2027-01-11" }, { kind: "program", id: 9 }],
    class: 7,
    title: null,
    first: "2027-01-11",
    last: "2027-01-11",
    begins: "08:00",
    ends: "09:30",
    room: "R 203",
    state: "held",
    isFinished: false,
  },
  chats: [],
  chosen: [],
  files: [],
};
const withLesson = (lesson: Preparation) => () => ({
  today: "2027-01-11",
  lessons: [lesson],
  exams: [],
  dates: [],
  over: [],
});

test("prepares a lesson in a new chat, which begins with the first message", async () => {
  answers.read_upcoming = withLesson(lesson);
  render(<App />);
  const choose = async () =>
    fireEvent.click(await screen.findByRole("button", { name: "Noch nichts vorbereitet" }));
  const chosen = () => screen.queryByText("Mo., 11. Jan. 2027, 8:00 bis 9:30 Uhr");
  await choose();
  expect(chosen()).toBeTruthy();
  // It can be taken away, and with "Neuer Chat" it is not chosen either.
  await click("Nicht für diese Stunde");
  expect(chosen()).toBeNull();
  toStart();
  await choose();
  expect(chosen()).toBeTruthy();
  await click("Neuer Chat");
  expect(chosen()).toBeNull();
  toStart();
  await choose();
  expect(called("begin_chat")).toEqual([]);

  answers.begin_chat = () => {
    chats = [chat(1, { class: 7 })];
    tellChats();
    return 1;
  };
  fireEvent.change(screen.getByRole("textbox"), { target: { value: "Los." } });
  await click("Senden");
  await vi.waitFor(() => expect(called("begin_chat").length).toBe(1));
  const { parts } = lesson.occasion;
  expect(called("begin_chat")[0][1]).toMatchObject({
    class: 7,
    text: "Los.",
    background: { prepares: parts },
  });
});

test("the agent begins with a suggestion without a word of the teacher", async () => {
  answers.read_upcoming = withLesson(lesson);
  render(<App />);
  await screen.findByRole("button", { name: "Noch nichts vorbereitet" });
  const suggest = () => screen.queryByRole("button", { name: /^Vorschlag für diese/ });
  expect(suggest()).toBeNull();
  await click("Noch nichts vorbereitet");
  expect(suggest()!.textContent).toBe("Vorschlag für diese Stunde");
  const write = (value: string) =>
    fireEvent.change(screen.getByRole("textbox"), { target: { value } });
  write("Ich habe");
  expect(suggest()).toBeNull();
  write(" ");
  answers.begin_chat = fail({ kind: "failed" });
  await click("Vorschlag für diese Stunde");
  await screen.findByRole("alert");
  await click("Vorschlag für diese Stunde");
  await vi.waitFor(() => expect(called("begin_chat").length).toBe(2));
  expect(called("begin_chat")[1][1]).toMatchObject({
    class: 7,
    text: "Mach mir einen Vorschlag für diese Stunde.",
    background: { prepares: lesson.occasion.parts },
  });
});

test("a chosen file without a chat opens beside a new chat for its lesson", async () => {
  const chosen = [{ path: "8b/Globus/Karte.pdf", whereabouts: "there" as const }];
  answers.read_upcoming = withLesson({ ...lesson, chosen });
  render(<App />);
  await screen.findByRole("button", { name: "Chat beginnen" });
  await click("Karte.pdf");
  screen.getByText("Mo., 11. Jan. 2027, 8:00 bis 9:30 Uhr");
  await vi.waitFor(() =>
    expect(called("show_document")[0][1]).toMatchObject({ path: "8b/Globus/Karte.pdf" })
  );
});

test("a substitution begins with its task, also with words of the teacher", async () => {
  // The week of today is open.
  const day = mondayOf(today());
  const origin: Part = { kind: "weekly", id: 3, day };
  const occasion = { ...lesson.occasion, parts: [origin], first: day, last: day };
  const { class: of, begins, ends, room, state } = occasion;
  const shown = { origin, class: of, title: null, number: null, day, begins, ends, room, state };
  answers.read_calendar = () => ({ events: [], holidays: null, marks: [], hasTimetable: true });
  answers.read_week = () => ({ lessons: [shown], letter: null, weekly: [], marks: [] });
  answers.read_situation = () => ({
    preparation: { ...lesson, occasion },
    isOver: false,
    remark: null,
    before: null,
    notes: [],
    exam: null,
  });
  await start();
  const task = "Bereite diese Stunde für eine Vertretung vor.";
  const open = async (name: string) => {
    await click("Kalender");
    fireEvent.click(await screen.findByRole("button", { name: /^8b Geografie, .*9:30 Uhr/ }));
    fireEvent.click(await screen.findByRole("button", { name }));
  };
  const write = (value: string) =>
    fireEvent.change(screen.getByRole("textbox", { name: "Nachricht" }), { target: { value } });
  const texts = () => called("begin_chat").map(([, input]) => (input as { text: string }).text);
  answers.begin_chat = fail({ kind: "failed" });
  await open("Vertretung vorbereiten");
  screen.getByText(/^Vertretung für die Stunde/);
  await click("Vertretung vorbereiten");
  await vi.waitFor(() => expect(texts()).toEqual([task]));
  await screen.findByRole("alert");
  write("Sie üben Karten.");
  await click("Senden");
  await vi.waitFor(() => expect(texts()[1]).toBe(`${task}\nSie üben Karten.`));
  expect(called("begin_chat")[1][1]).toMatchObject({ background: { prepares: occasion.parts } });
  await screen.findByRole("alert");
  // It belongs only to what was opened with it: not without the lesson, and not when the teacher prepares it for themselves.
  await click("Nicht für diese Stunde");
  await click("Senden");
  await vi.waitFor(() => expect(texts()[2]).toBe("Sie üben Karten."));
  await open("Stunde vorbereiten");
  expect(screen.queryByText(/^Vertretung für/)).toBeNull();
  await click("Senden");
  await vi.waitFor(() => expect(texts()[3]).toBe("Sie üben Karten."));
});

const klima = {
  details: { title: "Klima", lessons: 6, section: "", note: "" },
  state: "current",
  had: 1,
  first: "2027-01-11",
  last: "2027-01-29",
  missing: 0,
  isEstimate: false,
};
const schoolYear = (input: unknown) => ({
  plan: {
    year: (input as { year: string | null }).year ?? "2026-08-01",
    number: 1,
    sequences: [klima],
    balance: { coming: 9, needed: 5, isEstimate: false },
    rate: null,
    usual: 2,
    counted: 2,
    hasGap: false,
    knownUntil: null,
    first: "2026-09-15",
    last: "2027-07-30",
    untilSummer: true,
    knowsHolidays: true,
    holidays: [],
    exams: [],
  },
  years: ["2026-08-01", "2027-08-01"],
  others: [],
  next: null,
});

/** The names of the tabs beside the start page. */
const tabNames = () => screen.getAllByRole("tab").slice(1).map((one) => one.textContent);

test("the pages of the classes take turns in one tab", async () => {
  chats = [chat(1, { name: "Zeitzonen" })];
  answers.read_year = schoolYear;
  await start();
  await click("Gedächtnis");
  await click("Lehrplan");
  await screen.findByRole("heading", { name: "Lehrplan wählen" });
  expect(tabNames()).toEqual(["Lehrplan"]);
  await click("Mein Schuljahr");
  await screen.findByRole("heading", { name: "Mein Schuljahr" });
  expect(tabNames()).toEqual(["Mein Schuljahr"]);
  // The same for another class, and a chat has its own tab.
  await openChat("Zeitzonen");
  await click("10c Mathe");
  await click("Gedächtnis");
  expect(tabNames()).toEqual(["Gedächtnis", "Zeitzonen"]);
  expect(called("read_notes").at(-1)).toEqual(["read_notes", { class: 2 }]);
});

test.each([
  ["Gedächtnis", "Welches Fach hat die Klasse?", "Erdkunde", ""],
  ["Lehrplan", "Fach", "Erdkunde", ""],
  ["Mein Schuljahr", /pro Woche/, "4", "2,5"],
])("what is half-written on the page %s keeps its tab", async (page, field, text, before) => {
  answers.read_year = (input) => {
    const year = schoolYear(input);
    return { ...year, plan: { ...year.plan, hasGap: true, usual: 5 } };
  };
  await start();
  const other = page === "Lehrplan" ? "Gedächtnis" : "Lehrplan";
  await click(page);
  const input = () => screen.getByLabelText<HTMLInputElement>(field);
  await screen.findByLabelText(field);
  fireEvent.change(input(), { target: { value: text } });
  await click(other);
  expect(tabNames()).toEqual([page, other]);
  // Also when it is hidden while the next one opens.
  await click("10c Mathe");
  await click("Gedächtnis");
  expect(tabNames()).toEqual([page, "Gedächtnis"]);
  await click("8b Geografie");
  await click(page);
  expect(input().value).toBe(text);
  fireEvent.change(input(), { target: { value: before } });
  await click(other);
  expect(tabNames()).toEqual([other]);
});

test.each(["nothing", "added", "refused"])(
  "a curriculum that is loaded while nobody looks keeps its tab as long as it has to: %s",
  async (end) => {
    let finish = () => {};
    // The same reason a second time is news as well.
    answers.add_curriculum = () => Promise.reject({ kind: "tooMany" });
    await start();
    await click("Lehrplan");
    fireEvent.click(await screen.findByRole("button", { name: "Datei auswählen" }));
    await screen.findByRole("alert");
    answers.add_curriculum = () =>
      new Promise((done, refuse) =>
        finish = () =>
          end === "refused" ? refuse({ kind: "tooMany" }) : done(end === "added" ? 3 : null)
      );
    fireEvent.click(await screen.findByRole("button", { name: "Datei auswählen" }));
    await screen.findByText(/^Die App liest den Lehrplan/);
    const go = (name: string) => fireEvent.click(screen.getByRole("button", { name }));
    go("Gedächtnis");
    await vi.waitFor(() => expect(tabNames()).toEqual(["Lehrplan", "Gedächtnis"]));
    const known = answers.read_curricula(undefined) as object;
    const one = {
      id: 3,
      title: "Physik 8",
      state: null,
      school: "",
      subject: "",
      added: "2026-12-28",
      hasText: true,
      address: null,
      classes: [7],
    };
    answers.read_curricula = () => ({ ...known, lower: 3, all: [one] });
    await act(async () => {
      finish();
      // What is hidden is drawn later than everything else.
      await new Promise((done) => setTimeout(done, 100));
    });
    go("Mein Schuljahr");
    if (end === "nothing") return expect(tabNames()).toEqual(["Mein Schuljahr"]);
    expect(tabNames()).toEqual(["Lehrplan", "Mein Schuljahr"]);
    go("Lehrplan");
    if (end === "added") await screen.findByDisplayValue("Physik 8");
    else await screen.findByRole("alert");
    // Whoever has read why it was refused does not need the page any more.
    go("Gedächtnis");
    const left = end === "added" ? ["Lehrplan", "Gedächtnis"] : ["Gedächtnis"];
    expect(tabNames()).toEqual(left);
  },
);

test("the school year of a class leads to a chat about a sequence", async () => {
  answers.read_year = schoolYear;
  await start();
  await click("Mein Schuljahr");
  expect(button("Mein Schuljahr").getAttribute("aria-current")).toBe("page");
  expect(called("read_year")[0]).toEqual(["read_year", { class: 7, year: null }]);
  await click("2027/28");
  const open = async () => {
    await click("Mein Schuljahr");
    fireEvent.click(await screen.findByRole("button", { name: "Klima" }));
    await screen.findByText(/^Für die Unterrichtssequenz/);
  };
  const texts = () => called("begin_chat").map(([, input]) => (input as { text: string }).text);
  answers.begin_chat = fail({ kind: "failed" });
  await open();
  // It keeps its tab, and the page is as it was.
  await click("10c Mathe");
  fireEvent.click(tab(/^Mein Schuljahr/));
  expect(button("2027/28").getAttribute("aria-pressed")).toBe("true");
  fireEvent.click(tab("Neuer Chat, 8b Geografie"));
  screen.getByText(/^Für die Unterrichtssequenz/);
  await click("Unterrichtssequenz planen");
  await vi.waitFor(() =>
    expect(texts()).toEqual(["Plane mit mir die Unterrichtssequenz „Klima“."])
  );
  await screen.findByRole("alert");
  // Words of the teacher follow what the chat is about.
  fireEvent.change(screen.getByRole("textbox", { name: "Nachricht" }), {
    target: { value: "Mit viel Film." },
  });
  await click("Senden");
  await vi.waitFor(() =>
    expect(texts()[1]).toBe("Es geht um die Unterrichtssequenz „Klima“.\nMit viel Film.")
  );
  await screen.findByRole("alert");
  await click("Nicht für diese Unterrichtssequenz");
  expect(screen.queryByText(/^Für die Unterrichtssequenz/)).toBeNull();
  await click("Senden");
  await vi.waitFor(() => expect(texts()[2]).toBe("Mit viel Film."));
});

test("the calendar stays as the teacher wants to see it", async () => {
  answers.read_calendar = () => ({ events: [], holidays: null, marks: [], hasTimetable: true });
  answers.read_week = () => ({ lessons: [], letter: null, weekly: [], marks: [] });
  await start();
  await click("Kalender");
  const pressed = async (name: string) =>
    (await screen.findByRole("button", { name })).getAttribute("aria-pressed");
  await vi.waitFor(async () => expect(await pressed("Woche")).toBe("true"));
  await click("Monat");
  expect(await pressed("Monat")).toBe("true");
  await vi.waitFor(() =>
    expect(called("write_settings").at(-1)![1]).toMatchObject({
      settings: { calendarSpan: "month" },
    })
  );
  toStart();
  await click("Kalender");
  expect(await pressed("Monat")).toBe("true");
});

test("the calendar shows a whole school year and leads from it to the plan of a class", async () => {
  answers.read_whole_year = () => ({
    year: "2027-08-01",
    last: "2028-07-31",
    holidays: [],
    knowsHolidays: true,
    plans: [],
  });
  answers.read_year = schoolYear;
  await start();
  await click("Kalender");
  await click("Jahr");
  await click("Ausblenden: 10c Mathe");
  await vi.waitFor(() =>
    expect(called("write_settings").at(-1)![1]).toMatchObject({
      settings: { calendarSpan: "year", hiddenInYear: [2] },
    })
  );
  // As long as the app runs it also counts when it was not stored.
  toStart();
  await click("Kalender");
  await screen.findByRole("button", { name: "Wieder einblenden: 10c Mathe" });
  // The same school year, and not the present one.
  fireEvent.click((await screen.findAllByText("Noch kein Plan"))[0]);
  await screen.findByRole("heading", { name: "Mein Schuljahr" });
  expect(called("read_year")[0]).toEqual(["read_year", { class: 7, year: "2027-08-01" }]);
  // Its page is still there when the calendar leads to another school year.
  answers.read_whole_year = () => ({
    year: "2026-08-01",
    last: "2027-07-31",
    holidays: [],
    knowsHolidays: true,
    plans: [],
  });
  await click("Kalender");
  await screen.findByRole("heading", { name: "Schuljahr 2026/27" });
  fireEvent.click(screen.getAllByText("Noch kein Plan")[0]);
  await vi.waitFor(() =>
    expect(called("read_year").at(-1)).toEqual(["read_year", { class: 7, year: "2026-08-01" }])
  );
});

test("an exam is prepared in the same way", async () => {
  const parts: Preparation["occasion"]["parts"] = [{ kind: "date", id: 4 }];
  const occasion = { ...lesson.occasion, parts, title: "Globus", begins: null, ends: null };
  const exams = [{ ...lesson, occasion }];
  answers.read_upcoming = () => ({ today: "2027-01-11", lessons: [], exams, dates: [], over: [] });
  render(<App />);
  fireEvent.click(await screen.findByRole("button", { name: "Noch nichts vorbereitet" }));
  screen.getByText(/Für die Prüfung „Globus“/);
  await click("Nicht für diese Prüfung");
  expect(screen.queryByText(/Für die Prüfung/)).toBeNull();
  toStart();
  fireEvent.click(await screen.findByRole("button", { name: "Noch nichts vorbereitet" }));
  answers.begin_chat = fail({ kind: "failed" });
  fireEvent.change(screen.getByRole("textbox"), { target: { value: "Los." } });
  await click("Senden");
  await screen.findByRole("alert");
  expect(called("begin_chat")[0][1]).toMatchObject({ class: 7, background: { prepares: parts } });
});

test("the start page learns that the link to the timetable was read", async () => {
  let end = () => {};
  answers.renew_timetable = () => new Promise((done) => end = () => done(null));
  render(<App />);
  await screen.findByRole("heading", START);
  await vi.waitFor(() => expect(called("renew_timetable").length).toBe(1));
  await act(async () => {});
  answers.read_upcoming = withLesson(lesson);
  expect(screen.queryByRole("region", { name: "Nächste Stunden" })).toBeNull();
  await act(() => Promise.resolve(end()));
  await screen.findByRole("region", { name: "Nächste Stunden" });
});

test("opens a file of a lesson beside its chat", async () => {
  chats = [chat(5, { class: 7, name: "Globus" })];
  const path = "Unterricht 8b/Globus/1.9 Längengrade.pptx";
  answers.read_settings = () => ({ ...SETTINGS, files: { open: false, width: 440 } });
  answers.read_upcoming = withLesson({ ...lesson, chats: [5], files: [{ path, chat: 5 }] });
  render(<App />);
  fireEvent.click(await screen.findByRole("button", { name: "1.9 Längengrade.pptx" }));
  await screen.findByRole("heading", { name: "Globus", level: 2 });
  await vi.waitFor(() => expect(called("show_document")[0][1]).toMatchObject({ class: 7, path }));
});

test("a broken calendar leaves the start page as it is", async () => {
  chats = [chat(5, { class: 7, name: "Globus" })];
  answers.read_upcoming = fail({ kind: "calendarUnavailable" });
  render(<App />);
  const lessons = await screen.findByRole("region", { name: "Nächste Stunden" });
  expect(within(lessons).getByRole("alert").textContent).toMatch(/Kalender/);
  screen.getByRole("heading", START);
  screen.getByRole("textbox");
  within(screen.getByRole("region", { name: "Letzte Chats" })).getByText("Globus");
});

test("only a chat with a class can prepare lessons", async () => {
  chats = [chat(5, { class: 7, name: "Globus" }), chat(6, { class: null, name: "Idee" })];
  render(<App />);
  const open = async (name: string) => {
    const latest = await screen.findByRole("region", { name: "Letzte Chats" });
    fireEvent.click(within(latest).getByText(name));
    await screen.findByRole("heading", { name, level: 2 });
  };
  await open("Globus");
  screen.getByRole("button", { name: "Stunden zuordnen" });
  toStart();
  await open("Idee");
  expect(screen.queryByRole("button", { name: "Stunden zuordnen" })).toBeNull();
});

/** A timetable whose only kind of lessons has no class yet. */
const timetable = {
  kind: "link",
  name: "untis.test",
  read: AT,
  others: 0,
  kinds: [{
    name: "Bio 9a",
    goesTo: { kind: "open" },
    suggested: null,
    coming: 1,
    next: { day: "2027-01-18", begins: "08:00", ends: "08:45", room: "" },
  }],
};

test("the link of the timetable is read at the start, whatever page is open", async () => {
  answers.timetable_source = () => timetable;
  render(<App />);
  await vi.waitFor(() => expect(called("renew_timetable").length).toBe(1));
  expect(heading()).not.toBe("Kalender");
  // The kinds without a class lead from the calendar to where they get one.
  await click("Kalender");
  await click("Klassen zuordnen");
  expect(heading()).toBe("Einstellungen");
  expect(await screen.findByText("Verbunden mit untis.test")).toBeTruthy();

  // Making a class for them does not lead away from there.
  const made: Class = { ...geography, id: 12, name: "9a Biologie" };
  answers.create_class = () => made;
  answers.list_classes = () => [geography, maths, made];
  fireEvent.click(screen.getByRole("combobox", { name: /^Bio 9a:/ }));
  fireEvent.click(screen.getByRole("option", { name: "Neue Klasse anlegen …" }));
  await acceptAdvice();
  await screen.findByRole("combobox", { name: "Bio 9a: 9a Biologie" });
  expect(heading()).toBe("Einstellungen");
  await click("Zuordnung speichern");
  expect(called("assign_kinds").map(([, input]) => input)).toEqual([
    { choices: [{ name: "Bio 9a", goesTo: { kind: "class", class: 12 } }] },
  ]);
});

test("a new class stays when the list from before arrives after it", async () => {
  answers.timetable_source = () => timetable;
  render(<App />);
  await click("Kalender");
  await click("Klassen zuordnen");
  await screen.findByText("Verbunden mit untis.test");
  const made: Class = { ...geography, id: 12, name: "9a Biologie" };
  let make = () => {};
  answers.create_class = () => new Promise((done) => make = () => done(made));
  fireEvent.click(screen.getByRole("combobox", { name: /^Bio 9a:/ }));
  fireEvent.click(screen.getByRole("option", { name: "Neue Klasse anlegen …" }));
  await acceptAdvice();
  await vi.waitFor(() => expect(called("create_class").length).toBe(1));
  // The dialog of the system closes, and the window has the focus again.
  let list = () => {};
  answers.list_classes = () => new Promise((done) => list = () => done([geography, maths]));
  const asked = called("list_classes").length;
  fireEvent.focus(globalThis.window);
  await vi.waitFor(() => expect(called("list_classes").length).toBe(asked + 1));
  const old = list;
  // Everything in it is new, not only the class that was made.
  const renamed = { ...maths, name: "10c Mathematik" };
  answers.list_classes = () => [geography, renamed, made];
  await act(() => Promise.resolve(make()));
  await screen.findByRole("combobox", { name: "Bio 9a: 9a Biologie" });
  await act(() => Promise.resolve(old()));
  expect(names()).toEqual(["8b Geografie", "9a Biologie", "10c Mathematik"]);

  // The list that already has the class can be faster than the class itself.
  answers.list_classes = () => [geography, maths, { ...made, id: 13, name: "6b Biologie" }];
  answers.create_class = () =>
    new Promise((done) => make = () => done({ ...made, id: 13, name: "6b Biologie" }));
  fireEvent.click(screen.getByRole("combobox", { name: /^Bio 9a:/ }));
  fireEvent.click(screen.getByRole("option", { name: "Neue Klasse anlegen …" }));
  await acceptAdvice();
  fireEvent.focus(globalThis.window);
  await vi.waitFor(() => expect(names()).toContain("6b Biologie"));
  await act(() => Promise.resolve(make()));
  await screen.findByRole("combobox", { name: "Bio 9a: 6b Biologie" });
  expect(names().filter((name) => name === "6b Biologie").length).toBe(1);
});

test("a class can be removed from a chat that got it while it was open", async () => {
  chats = [chat(5, { class: null })];
  render(<App />);
  await click("Ohne Klasse");
  await openChat("Chat 5");
  await screen.findByRole("heading", { name: "Ohne Klasse" });
  chats = [chat(5)];
  tellChats();
  await screen.findByRole("heading", { name: "8b Geografie" });
  await click("Klasse bearbeiten");
  await click("Klasse entfernen …");
  answers.list_classes = () => [maths];
  answers.remove_class = () => {
    chats = [chat(5, { class: null })];
    return tellChats();
  };
  await click("Klasse entfernen");
  await vi.waitFor(() => expect(names()).toEqual(["10c Mathe", "Ohne Klasse"]));
  // The chat goes on without a class, so its tab stays.
  expect(heading()).toBe("Ohne Klasse");
  screen.getByText(/^Hier kümmert sich der Agent um Termine, Schuljahrespläne/);
  screen.getByText("Gesagt in Chat 5");
});

test("a class with a new name has it on the whole page", async () => {
  answers.read_notes = () => [{ place: { kind: "class", class: 7 }, notes: [] }];
  await start();
  await click("Gedächtnis");
  await click("Klasse bearbeiten");
  fireEvent.change(await screen.findByLabelText("Name der Klasse"), {
    target: { value: "8b neu" },
  });
  answers.list_classes = () => [{ ...geography, name: "8b neu" }, maths];
  answers.list_files = () => ({ ...listing, name: "8b neu" });
  await click("Name speichern");
  // In the bar and above what the agent remembers.
  await vi.waitFor(() => expect(screen.getAllByRole("heading", { name: "8b neu" }).length).toBe(2));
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
  await start("10c Mathe");
  await vi.waitFor(() => expect(listed()).toEqual(["Mathe2", "Prüfungen1", "Alt.docxMathe/Terme"]));
  await click(/^Prüfungen/);
  await click(/^Terme/);
  await click("Blatt.docx");
  await screen.findByRole("region", { name: "Blatt.docx" });
  expect(called("show_document")).toEqual([["show_document", {
    class: 2,
    path: "Prüfungen/Terme/Blatt.docx",
  }]]);
  await click("Alle Dateien");
  answers.list_files = () => ({ ...listing, ...maths, files: [], missing: ["Prüfungen"] });
  fireEvent.focus(window);
  await screen.findByText(/Der Ordner „Prüfungen“ ist gerade nicht erreichbar/);
  expect(listed()).toEqual(["Mathe0"]);
  await click(/^Mathe/);
  expect(screen.queryByText("In diesem Ordner sind keine Dateien.")).not.toBeNull();
});

test("opens the licences, also without a class", async () => {
  answers.list_classes = () => [];
  render(<App />);
  await openSettings("Über die App");
  await click("Alle Lizenztexte öffnen");
  expect(called("open_licences").length).toBe(1);
  expect(alert()).toBeUndefined();
  answers.open_licences = fail({ kind: "noProgram" });
  await click("Alle Lizenztexte öffnen");
  await vi.waitFor(() => expect(alert()).toBe(explain({ kind: "noProgram" })));
});

test("the page about the app names its version and leads to every page it speaks of", async () => {
  render(<App />);
  await click("So funktioniert's");
  await click("Über die App");
  await screen.findByRole("heading", { name: "Über die App", level: 2 });
  await screen.findByText("Du benutzt Version 0.1.0.");
  screen.getByText(/Die ganze Liste nennt 1\.678 Teile/);
  // The same words as on the first start and in "So funktioniert's".
  screen.getByText((text) => text.endsWith(WHERE_CONTENT_GOES));
  // The same words as wherever a folder is chosen.
  screen.getByRole("heading", { name: "Was ist mit Schülerdaten?" });
  screen.getByText((text) =>
    /^Der Agent braucht keine\. .* mit allen Unterordnern/.test(text) && text.endsWith(WHICH_FOLDER)
  );
  screen.getByText(
    /^Namen von Schülern gehören auch nicht in den Chat und nicht in Fotos und Dateien.* an die KI\. Die App sucht nicht nach Namen und warnt dich nicht\. Darauf achtest du selbst\.$/,
  );
  const pages = {
    "korrigio.de öffnen": "korrigio",
    "Datenschutz bei OpenAI": "openAiPrivacy",
    "Bedingungen von Google (Englisch)": "geminiTerms",
    "Datenschutz bei SpaceXSI (Englisch)": "grokPrivacy",
    "Quelltext der App ansehen": "sourceCode",
  };
  for (const name of Object.keys(pages)) await click(name);
  expect(called("open_page").map(([, input]) => input))
    .toEqual(Object.values(pages).map((page) => ({ page })));
  answers.open_page = () => Promise.reject("noBrowser");
  await click("Quelltext der App ansehen");
  await vi.waitFor(() => expect(alert()).toBe(explainAi("noBrowser")));
  await click("Felix etwas fragen");
  await screen.findByRole("dialog", { name: "Nachricht an Felix" });
});

test("the page about the app is of use without the licences and without its version", async () => {
  const ending = /^Dazu kommen viele kleine Bausteine.* mitliefert\.$/;
  for (const parts of [null, 0]) {
    answers.about_app = () => ({ version: "0.1.0", parts });
    render(<App />);
    await openSettings("Über die App");
    await screen.findByText("Du benutzt Version 0.1.0.");
    screen.getByText(ending);
    cleanup();
  }

  const problem: Problem = { kind: "failed" };
  answers.about_app = fail(problem);
  render(<App />);
  await openSettings("Über die App");
  await vi.waitFor(() => expect(console.error).toHaveBeenCalledWith(problem));
  screen.getByText(ending);
  expect(screen.queryByText(/Du benutzt Version/)).toBeNull();
  expect(alert()).toBeUndefined();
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
  await click(/^Globus/);
  await vi.waitFor(() => expect(listed()).toEqual(allFiles));
  answers.list_files = () => ({ ...listing, files: [listing.files[2]] });
  fireEvent.focus(window);
  await vi.waitFor(() => expect(listed()).toEqual(["Plan.docx"]));
  // A list that cannot be renewed stays, with a message until it works again.
  answers.list_files = fail({ kind: "failed" });
  fireEvent.focus(window);
  await vi.waitFor(() => expect(alert()).toMatch(/hat nicht geklappt/));
  expect(listed()).toEqual(["Plan.docx"]);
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
  await vi.waitFor(() => expect(alert()).toMatch(/Fassungen und Chats lassen sich nicht laden/));
  // It does not look as if there were no classes.
  expect(screen.queryByRole("button", { name: "Neue Klasse" })).toBeNull();
  expect(screen.queryByRole("heading", WELCOME)).toBeNull();
});

test("shows a history and restores a version", async () => {
  await start();
  await click(/^Globus/);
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
  // Why a history is missing is only said until it is there.
  answers.show_history = fail({ kind: "failed" });
  await click("Verlauf von 1.9 Längengrade.pptx");
  await vi.waitFor(() => expect(alert()).toMatch(/hat nicht geklappt/));
  answers.show_history = () => entries;
  fireEvent.focus(window);
  await vi.waitFor(() => expect(document.querySelector(".versions")).not.toBeNull());
  expect(alert()).toBeUndefined();
});

test("lists files that are gone, with all versions that can be restored", async () => {
  const gone = { folder: "Unterricht 8b/Globus", name: "Blatt.docx", document: 9 };
  answers.list_files = () => ({ ...listing, gone: [gone] });
  answers.show_history = () => [
    entry(3, { event: "undone", removed: true }),
    entry(2, {}),
    entry(1, { event: "moved", restorable: false }),
  ];
  await start();
  const lost = await screen.findByRole("region", { name: "Nicht mehr im Ordner" });
  expect(within(lost).getAllByRole("listitem").map((one) => one.textContent))
    .toEqual(["Blatt.docxGlobus"]);
  expect(screen.queryByRole("button", { name: /^Blatt.docx/ })).toBeNull();
  await click("Verlauf von Blatt.docx");
  const removed = await screen.findByText("Die Datei wurde dabei entfernt.");
  expect(within(removed.closest("li")!).queryByRole("button")).toBeNull();
  expect(screen.getAllByRole("button", { name: /wiederherstellen/ }).length).toBe(1);
  // The app never had the content of a file that it only moved.
  expect(screen.getAllByText("Diese Fassung ist nicht gespeichert.").length).toBe(1);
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

test("a click shows a file beside the chat, and another one opens its program", async () => {
  await start();
  await click("Plan.docx");
  const shown = within(await screen.findByRole("region", { name: "Plan.docx" }));
  await shown.findByText("Diese Art von Datei lässt sich hier nicht zeigen.");
  expect(called("open_file")).toEqual([]);
  await click("Öffnen");
  const path = "Unterricht 8b/Plan.docx";
  expect(called("open_file")).toEqual([["open_file", { class: 7, path }]]);
  answers.open_file = fail({ kind: "noProgram" });
  await click("Öffnen");
  expect(alert()).toMatch(/kein passendes Programm/);
  for (const cause of [{ kind: "failed" }, new Error("lost"), "command not allowed"]) {
    answers.open_file = () => Promise.reject(cause);
    await click("Öffnen");
    expect(alert()).toMatch(/hat nicht geklappt/);
  }
  answers.open_file = () => null;
  await click("Öffnen");
  expect(alert()).toBeUndefined();
  expect(called("leave_document")).toEqual([]);
  await click("Alle Dateien");
  expect(called("leave_document").length).toBe(1);
  expect(listed()).toEqual(closedFiles);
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
  expect(explain({ kind: "noNewFolder" })).toMatch(/keinen Ordner anlegen.*„Ordner auswählen“/);
});

test("every page shows the latest chats, those that wait for the teacher first", async () => {
  chats = [
    chat(12, { state: "working", name: "Zeitzonen" }),
    chat(11),
    chat(10, { state: "asks", isNew: true, name: "Globus" }),
    chat(9, { class: 2 }),
    chat(8, { class: null, state: "asks", at: null, name: "Wandertag" }),
    chat(7, { state: "paused" }),
    chat(6),
    chat(5),
    chat(4, { state: "asks" }),
    chat(3, { state: "working" }),
    chat(2, { isNew: true }),
    chat(1),
  ];
  render(<App />);
  const latest = within(await screen.findByRole("region", { name: "Letzte Chats" }));
  const buttons = () => latest.getAllByRole("button", { name: /^(?!Umbenennen|Löschen)/ });
  const rows = () => buttons().map((row) => row.ariaLabel);
  const all = [
    "Globus, 8b Geografie, Neu: Wartet auf dich, 23.12.2026",
    "Zeitzonen, 8b Geografie, Arbeitet, 23.12.2026",
    "Chat 11, 8b Geografie, Fertig, 23.12.2026",
    "Chat 9, 10c Mathe, Fertig, 23.12.2026",
    // Older ones only when they work, wait or have something new.
    "Wandertag, Ohne Klasse, Wartet auf dich",
    "Chat 4, 8b Geografie, Wartet auf dich, 23.12.2026",
    "Chat 3, 8b Geografie, Arbeitet, 23.12.2026",
    "Chat 2, 8b Geografie, Neu: Fertig, 23.12.2026",
  ];
  expect(rows()).toEqual(all);
  // To be seen are the class, and the state only when the teacher has to know it. The rest appears with the mouse.
  expect(buttons().map((row) => row.textContent)).toEqual([
    "Globus8b GeografieNeu: Wartet auf dich",
    "Zeitzonen8b GeografieArbeitet",
    "Chat 118b Geografie",
    "Chat 910c Mathe",
    "WandertagOhne KlasseWartet auf dich",
    "Chat 48b GeografieWartet auf dich",
    "Chat 38b GeografieArbeitet",
    "Chat 28b GeografieNeu: Fertig",
  ]);
  vi.useFakeTimers();
  fireEvent.mouseEnter(buttons()[2]);
  act(() => vi.advanceTimersByTime(500));
  vi.useRealTimers();
  expect(document.querySelector(".tip")?.textContent)
    .toBe("Chat 11 · 8b Geografie · Fertig · 23.12.2026");
  fireEvent.mouseLeave(buttons()[2]);
  // They stay as they are when a class or another page is open.
  await click("10c Mathe");
  expect(rows()).toEqual(all);
  await click("Einstellungen");
  expect(rows()).toEqual(all);
  fireEvent.click(latest.getByRole("button", { name: /^Globus/ }));
  await screen.findByText("Gesagt in Globus");
  expect(heading()).toBe("8b Geografie");
  // It is not new any more, and keeps its place.
  expect(rows()).toEqual([
    "Globus, 8b Geografie, Wartet auf dich, 23.12.2026, in einem Tab offen",
    ...all.slice(1),
  ]);
  // Below its class the name alone is enough.
  const own = document.querySelector(".open-class .chats [aria-current=page]");
  expect(own?.textContent).toBe("Globus");
});

test("the classes can be used when the chats cannot be loaded", async () => {
  watching = { kind: "historyUnavailable" };
  await start();
  await vi.waitFor(() => expect(listed()).toEqual(closedFiles));
  toStart();
  expect(alert()).toMatch(/^Deine Chats fehlen hier.*Starte die App noch einmal/);
  expect(names().length).toBe(2);
});

test("the bar stays where it is when one of the latest chats is opened", async () => {
  chats = [
    ...Array.from({ length: 8 }, (_, i) => chat(20 - i)),
    chat(3, { class: 2, state: "asks" }),
    chat(2),
    chat(1, { class: 2 }),
  ];
  render(<App />);
  const scrolled = vi.spyOn(Element.prototype, "scrollIntoView");
  const toClass = () =>
    scrolled.mock.contexts.filter((one) => (one as Element).matches(".open-class .title")).length;
  await openChat("Chat 20");
  await screen.findByRole("heading", { name: "8b Geografie" });
  // An older one that waits for the teacher is in the list as well.
  await openChat("Chat 3");
  await screen.findByRole("heading", { name: "10c Mathe" });
  expect(toClass()).toBe(0);
  // Another older one is not, so its class shows where it is, although it is open already.
  act(() => clickMessage(1));
  await screen.findByText("Gesagt in Chat 1");
  expect(toClass()).toBe(1);
  // The same with one of the other class.
  act(() => clickMessage(2));
  await screen.findByText("Gesagt in Chat 2");
  expect(toClass()).toBe(2);
});

test("moves between chats while the agent works", async () => {
  chats = [chat(3, { state: "working" }), chat(2), chat(1, { class: 2, state: "working" })];
  await start();
  const latest = () =>
    within(screen.getByRole("region", { name: "Letzte Chats" }))
      .getAllByRole("button").map((one) => one.ariaLabel).join();
  await vi.waitFor(() => expect(latest()).toMatch(/Chat 1, 10c Mathe, Arbeitet/));
  // The folders of the class stay as they are until the agent has finished.
  const edit = screen.getByRole("button", { name: "Klasse bearbeiten" });
  const canEdit = () => edit.ariaDisabled !== "true";
  expect(canEdit()).toBe(false);
  fireEvent.click(edit);
  expect(screen.queryByLabelText("Name der Klasse")).toBeNull();
  await openChat("Chat 3");
  await screen.findByText("Gesagt in Chat 3");
  screen.getByRole("button", { name: "Anhalten" });
  await openChat("Chat 2");
  await screen.findByText("Gesagt in Chat 2");
  expect(screen.queryByText("Gesagt in Chat 3")).toBeNull();
  expect(screen.queryAllByRole("heading", { name: /^Chat \d/ }).length).toBe(1);
  await click("Neuer Chat");
  await screen.findByText("Was möchtest du vorbereiten?");

  // The one in this class has saved something, and the one in the other class is finished.
  const before = called("list_files").length;
  chats = [chat(3), chat(2), chat(1, { class: 2, isNew: true })];
  tellChats();
  await vi.waitFor(() => expect(canEdit()).toBe(true));
  await vi.waitFor(() => expect(called("list_files").length).toBe(before + 1));
  expect(latest()).toMatch(/Chat 1, 10c Mathe, Neu: Fertig/);
  await openChat("Chat 1");
  await screen.findByRole("heading", { name: "10c Mathe" });
  // A class that has got another name has it everywhere.
  chats = [chat(3, { isNew: true }), chat(1, { class: 2 })];
  answers.list_classes = () => [{ ...geography, name: "8b Erdkunde" }, maths];
  tellChats();
  await openChat("Chat 1");
  await vi.waitFor(() => expect(latest()).toMatch(/Chat 3, 8b Erdkunde, Neu: Fertig/));
  chats = [chat(3), chat(1, { class: 2, isNew: true })];
  tellChats();
  // What the teacher sees right now is not new.
  await vi.waitFor(() =>
    expect(latest()).toMatch(/Chat 3, 8b Erdkunde, Fertig.*Chat 1, 10c Mathe, Fertig/)
  );
  // Its row is marked, and a chat that was looked at stays one click away.
  const marked = document.querySelectorAll(".bar .chats [aria-current=page] strong");
  expect([...marked].map((one) => one.textContent)).toEqual(["Chat 1", "Chat 1"]);
  await openChat("Chat 3");
  await screen.findByRole("heading", { name: "8b Erdkunde" });
});

test("a chat is found again where the teacher was", async () => {
  chats = [chat(1), chat(2)];
  const sizes = { clientHeight: 200, scrollHeight: 1000 };
  for (const [name, value] of Object.entries(sizes)) {
    Object.defineProperty(HTMLElement.prototype, name, { configurable: true, get: () => value });
  }
  try {
    render(<App />);
    await openChat("Chat 1");
    const latest = () => screen.queryByRole("button", { name: "Neueste" });
    const box = document.querySelector(".conversation")!;
    box.scrollTop = 300;
    fireEvent.scroll(box);
    expect(latest()).not.toBeNull();
    await openChat("Chat 2");
    expect(latest()).toBeNull();
    await openChat("Chat 1");
    expect(latest()).not.toBeNull();
  } finally {
    for (const name of Object.keys(sizes)) Reflect.deleteProperty(HTMLElement.prototype, name);
  }
});

test("a new chat opens as soon as it has begun", async () => {
  await start();
  answers.begin_chat = () => {
    chats = [chat(1, { state: "working" })];
    tellChats();
    return 1;
  };
  fireEvent.change(await screen.findByLabelText("Nachricht"), { target: { value: "Los." } });
  await click("Senden");
  await screen.findByText("Gesagt in Chat 1");
  expect(called("begin_chat")[0][1]).toMatchObject({ class: 7, text: "Los." });
});

/** The buttons of one chat: the first among the latest ones, the last above the open chat. */
const actions = (what: "Umbenennen" | "Löschen", name: string) =>
  screen.getAllByRole("button", { name: `${what}: ${name}` });

test("renames and deletes the open chat", async () => {
  chats = [chat(3), chat(2)];
  await start();
  await openChat("Chat 3");
  await screen.findByRole("heading", { name: "Chat 3" });
  fireEvent.click(actions("Umbenennen", "Chat 3").at(-1)!);
  const name = screen.getByLabelText<HTMLInputElement>("Name des Chats");
  expect(name.value).toBe("Chat 3");
  fireEvent.change(name, { target: { value: "Vulkane" } });
  answers.rename_chat = () => {
    chats = [chat(3, { name: "Vulkane" }), chat(2)];
    return tellChats();
  };
  await click("Name speichern");
  await screen.findByRole("heading", { name: "Vulkane" });
  expect(called("rename_chat")).toEqual([["rename_chat", { chat: 3, name: "Vulkane" }]]);
  // The keyboard stays where it was.
  expect(document.activeElement).toBe(actions("Umbenennen", "Vulkane").at(-1));

  fireEvent.click(actions("Löschen", "Vulkane").at(-1)!);
  expect(alert()).toMatch(/Die Dateien in deinen Ordnern bleiben/);
  expect(document.activeElement?.textContent).toBe("Behalten");
  await click("Behalten");
  expect(alert()).toBeUndefined();
  expect(document.activeElement).toBe(actions("Löschen", "Vulkane").at(-1));
  expect(called("delete_chat")).toEqual([]);
  fireEvent.click(actions("Löschen", "Vulkane").at(-1)!);
  answers.delete_chat = fail({ kind: "agentWorks" });
  await click("Chat löschen");
  await screen.findByText(/Der Agent arbeitet hier gerade/);
  answers.delete_chat = () => {
    chats = [chat(2)];
    return tellChats();
  };
  await click("Chat löschen");
  await screen.findByText("Was möchtest du vorbereiten?");
  expect(screen.queryByText("Vulkane")).toBeNull();
});

test("an open chat that is deleted among the latest ones closes", async () => {
  chats = [chat(3), chat(2)];
  render(<App />);
  await openChat("Chat 3");
  await screen.findByText("Gesagt in Chat 3");
  const latest = within(screen.getByRole("region", { name: "Letzte Chats" }));
  fireEvent.click(latest.getByRole("button", { name: "Löschen: Chat 3" }));
  answers.delete_chat = () => {
    chats = [chat(2)];
    return tellChats();
  };
  await click("Chat löschen");
  await screen.findByRole("heading", START);
  expect(screen.queryByRole("tab", { name: /Chat 3/ })).toBeNull();
});

test.each([["8b Geografie", 7], ["Ohne Klasse", null]])(
  "opens and deletes a chat in the list of its own: %s",
  async (name, of) => {
    chats = [chat(3, { class: of }), chat(2, { class: of })];
    render(<App />);
    await click(name);
    const own = within(await screen.findByRole("region", { name: "Chats" }));
    fireEvent.click(own.getByRole("button", { name: /^Chat 3/ }));
    await screen.findByText("Gesagt in Chat 3");
    fireEvent.click(own.getByRole("button", { name: "Löschen: Chat 3" }));
    answers.delete_chat = () => {
      chats = chats.slice(1);
      return tellChats();
    };
    await click("Chat löschen");
    await screen.findByText("Was möchtest du vorbereiten?");
    expect(own.getAllByRole("listitem").length).toBe(1);
  },
);

test("renames and deletes chats in the list", async () => {
  chats = [chat(3), chat(2), chat(1, { state: "working" })];
  await start();
  await openChat("Chat 3");
  await screen.findByText("Gesagt in Chat 3");
  fireEvent.click(actions("Umbenennen", "Chat 2")[0]);
  const name = () => screen.queryByLabelText<HTMLInputElement>("Name des Chats");
  fireEvent.change(name()!, { target: { value: "Verworfen" } });
  fireEvent.keyDown(name()!, { key: "Escape" });
  expect(name()).toBeNull();
  expect(called("rename_chat")).toEqual([]);
  fireEvent.click(actions("Umbenennen", "Chat 2")[0]);
  expect(name()!.value).toBe("Chat 2");
  fireEvent.change(name()!, { target: { value: "Vulkane" } });
  answers.rename_chat = fail({ kind: "failed" });
  await click("Name speichern");
  await vi.waitFor(() => expect(alert()).toBe(explain({ kind: "failed" })));
  expect(name()!.value).toBe("Vulkane");
  answers.rename_chat = () => {
    chats = [chat(3), chat(2, { name: "Vulkane" }), chat(1, { state: "working" })];
    return tellChats();
  };
  calls = [];
  await click("Name speichern");
  expect(called("rename_chat")).toEqual([["rename_chat", { chat: 2, name: "Vulkane" }]]);
  await screen.findByRole("button", { name: /^Vulkane/ });
  expect(name()).toBeNull();
  expect(alert()).toBeUndefined();

  // Another chat goes, and the open one stays.
  fireEvent.click(actions("Löschen", "Vulkane")[0]);
  answers.delete_chat = () => {
    chats = chats.slice(0, 1).concat(chats.slice(2));
    return tellChats();
  };
  await click("Chat löschen");
  expect(called("delete_chat")).toEqual([["delete_chat", { chat: 2 }]]);
  expect(screen.queryByRole("button", { name: /^Vulkane/ })).toBeNull();
  screen.getByText("Gesagt in Chat 3");

  // Not while the agent works in it.
  const [remove] = actions("Löschen", "Chat 1");
  expect(remove.ariaDisabled).toBe("true");
  fireEvent.click(remove);
  expect(alert()).toBeUndefined();

  // The tab of the open chat goes with it.
  fireEvent.click(actions("Löschen", "Chat 3")[0]);
  answers.delete_chat = () => {
    chats = chats.slice(1);
    return tellChats();
  };
  await click("Chat löschen");
  await screen.findByRole("heading", START);
});

test("a chat that is opened while another one is deleted stays open", async () => {
  chats = [chat(3), chat(2)];
  await start();
  await openChat("Chat 3");
  await screen.findByText("Gesagt in Chat 3");
  const question = () => screen.getByRole<HTMLButtonElement>("button", { name: "Chat löschen" });
  fireEvent.click(actions("Löschen", "Chat 3")[0]);
  // The agent can begin to work before the teacher has answered.
  chats = [chat(3, { state: "working" }), chat(2)];
  tellChats();
  await vi.waitFor(() => expect(question().disabled).toBe(true));
  chats = [chat(3), chat(2)];
  tellChats();
  await vi.waitFor(() => expect(question().disabled).toBe(false));
  let finish = () => {};
  answers.delete_chat = () => new Promise<null>((resolve) => (finish = () => resolve(null)));
  fireEvent.click(question());
  await vi.waitFor(() => expect(called("delete_chat").length).toBe(1));
  await openChat("Chat 2");
  await screen.findByText("Gesagt in Chat 2");
  await act(() => {
    chats = [chat(2)];
    tellChats();
    finish();
  });
  await vi.waitFor(() => expect(screen.queryByText("Chat 3")).toBeNull());
  screen.getByText("Gesagt in Chat 2");
});

test("deletes a chat on the start page and stays there", async () => {
  chats = [chat(1, { at: Date.now() / 1000 }), chat(4, { class: null })];
  render(<App />);
  // Of today the time counts, and of other days the date.
  expect((await screen.findByRole("button", { name: /^Chat 1/ })).ariaLabel)
    .toMatch(/^Chat 1, 8b Geografie, Fertig, \d\d:\d\d$/);
  fireEvent.click((await screen.findAllByRole("button", { name: "Löschen: Chat 4" }))[0]);
  answers.delete_chat = () => {
    chats = [chat(1)];
    return tellChats();
  };
  await click("Chat löschen");
  expect(called("delete_chat")).toEqual([["delete_chat", { chat: 4 }]]);
  await screen.findByRole("heading", START);
  expect(document.querySelectorAll(".chats li").length).toBe(1);
});

test("an icon says what it does, or why it does nothing", async () => {
  chats = [chat(3), chat(2, { state: "working" })];
  await start();
  const tip = () => document.querySelector(".tip")?.textContent;
  const [rename] = await screen.findAllByRole("button", { name: "Umbenennen: Chat 3" });
  act(() => rename.focus());
  expect(tip()).toBe("Umbenennen");
  fireEvent.keyDown(rename, { key: "Escape" });
  expect(tip()).toBeUndefined();
  const [remove] = actions("Löschen", "Chat 2");
  act(() => remove.focus());
  expect(tip()).toBe("Halte den Agenten zuerst an.");
  const reason = remove.getAttribute("aria-describedby")!;
  expect(document.getElementById(reason)!.textContent).toBe(tip());
  act(() => remove.blur());
  expect(tip()).toBeUndefined();
});

test("a chat without a class can get one", async () => {
  chats = [chat(1, { class: 2 })];
  render(<App />);
  await screen.findByRole("heading", START);
  answers.begin_chat = () => {
    chats = [chat(5, { class: null, state: "asks" }), ...chats];
    tellChats();
    return 5;
  };
  fireEvent.change(await screen.findByLabelText("Nachricht"), { target: { value: "Idee" } });
  await click("Senden");
  expect(called("begin_chat")[0][1]).toMatchObject({ class: null });
  await screen.findByRole("heading", { name: "Ohne Klasse" });
  const assign = screen.getByRole<HTMLButtonElement>("button", { name: "Zuordnen" });
  const notChosen = "Zu welcher Klasse gehört dieser Chat? Klasse wählen";
  expect(classMenu().ariaLabel).toBe(notChosen);
  expect(assign.disabled).toBe(true);
  // The system would draw the list of a `<select>`, without the look of the app.
  expect(document.querySelector("select")).toBeNull();
  fireEvent.click(classMenu());
  expect(classOptions()).toEqual(["8b Geografie", "10c Mathe"]);
  fireEvent.click(screen.getByRole("option", { name: "8b Geografie" }));
  expect(classMenu().textContent).toBe("8b Geografie");
  expect(assign.disabled).toBe(false);
  // The class is gone for a moment, and with it the choice.
  answers.list_classes = () => [maths];
  fireEvent.focus(window);
  await vi.waitFor(() => expect(classMenu().ariaLabel).toBe(notChosen));
  expect(assign.disabled).toBe(true);
  answers.list_classes = () => [geography, maths];
  fireEvent.focus(window);
  await vi.waitFor(() => expect(assign.disabled).toBe(false));
  chats = [chat(5, { class: null, state: "working" }), chat(1, { class: 2 })];
  tellChats();
  await vi.waitFor(() => expect(assign.disabled).toBe(true));
  screen.getByText("Das geht, sobald der Agent fertig ist.");
  chats = [chat(5, { class: null }), chat(1, { class: 2 })];
  tellChats();
  await vi.waitFor(() => expect(assign.disabled).toBe(false));
  expect(screen.queryByText("Das geht, sobald der Agent fertig ist.")).toBeNull();
  answers.assign_chat = () => {
    chats = [chat(5), chat(1, { class: 2 })];
    return tellChats();
  };
  await click("Zuordnen");
  expect(called("assign_chat")).toEqual([["assign_chat", { chat: 5, class: 7 }]]);
  await screen.findByRole("heading", { name: "8b Geografie" });
  await screen.findByText("Gesagt in Chat 5");
});

test("finds each of forty chats", async () => {
  chats = Array.from({ length: 40 }, (_, id) => chat(id, { class: id % 2 ? 7 : 2 }));
  await start();
  const rows = () => document.querySelectorAll(".open-class .chats li").length;
  expect(rows()).toBe(3);
  await click("17 weitere Chats");
  expect(rows()).toBe(20);
  await click("Weniger anzeigen");
  expect(rows()).toBe(3);
});

test("the memory takes the place of the chat until one is opened", async () => {
  chats = [chat(1)];
  await start();
  fireEvent.click(await screen.findByRole("button", { name: "Gedächtnis" }));
  await screen.findByRole("heading", { name: "Was sich der Agent merkt" });
  expect(called("read_notes")).toEqual([["read_notes", { class: 7 }]]);
  // The agent can have remembered something.
  chats = [chat(1)];
  tellChats();
  await vi.waitFor(() => expect(called("read_notes").length).toBe(2));
  await openChat("Chat 1");
  await screen.findByText("Gesagt in Chat 1");
  expect(screen.queryByRole("heading", { name: "Was sich der Agent merkt" })).toBeNull();
});

test("the settings hold everything that the agent remembers", async () => {
  render(<App />);
  await openSettings("Gedächtnis");
  await screen.findByRole("region", { name: "Über dich" });
  expect(called("read_notes")).toEqual([["read_notes", { class: null }]]);
  screen.getByText(/dir ein paar kurze Fragen stellen/);
  answers.begin_chat = fail({ kind: "failed" });
  await click("Gespräch beginnen");
  expect(called("begin_chat")[0][1]).toMatchObject({ class: null });
  // The heading of the point is enough here.
  expect(screen.queryByRole("heading", { name: "Was sich der Agent merkt" })).toBeNull();
});

const searchField = () =>
  screen.getByRole<HTMLInputElement>("searchbox", { name: "Chats durchsuchen" });
const search = (value: string) => fireEvent.change(searchField(), { target: { value } });

test("a search finds chats of all classes and opens one at the message", async () => {
  chats = [chat(1, { class: 2 }), chat(2, { class: null }), chat(3, { name: "Tokio" })];
  // Its class was removed a moment ago.
  chats.push(chat(4, { class: 99 }));
  answers.search_chats = () => [
    { chat: 3, message: null },
    { chat: 1, message: { item: 0, before: "… Gesagt ", word: "in", after: " Chat 1" } },
    { chat: 2, message: null },
    { chat: 4, message: null },
    // It was deleted a moment ago.
    { chat: 9, message: null },
  ];
  await start();
  const scrolled = vi.spyOn(Element.prototype, "scrollIntoView");
  const list = screen.getByRole("region", { name: "Klassen" });
  search(" tok");
  search(" tokio ");
  const found = await screen.findByRole("region", { name: "Gefundene Chats" });
  // Only when the teacher has stopped to write.
  expect(called("search_chats")).toEqual([["search_chats", { words: "tokio" }]]);
  expect(within(found).getAllByRole("listitem").map((one) => one.textContent)).toEqual([
    "Tokio8b Geografie23.12.2026",
    "Chat 1… Gesagt in Chat 110c Mathe23.12.2026",
    "Chat 223.12.2026",
    "Chat 423.12.2026",
  ]);
  expect(dots(".found")).toEqual(["blue", "orange"]);
  expect(found.querySelector("mark")!.textContent).toBe("in");
  expect(found.querySelector("span:empty:not(.class-dot)")).toBeNull();
  expect(list.closest("[hidden]")).not.toBeNull();

  fireEvent.click(button(/^Chat 1/));
  const message = (await screen.findByText("Gesagt in Chat 1")).parentElement!;
  await vi.waitFor(() => expect(message.className).toContain("sought"));
  expect(scrolled.mock.contexts).toContain(message);
  // The results stay for the next one, until the field is empty again.
  fireEvent.click(button(/^Tokio/));
  const other = await screen.findByText("Gesagt in Tokio");
  expect(other.className).not.toContain("sought");
  fireEvent.keyDown(searchField(), { key: "Escape" });
  expect(searchField().value).toBe("");
  expect(screen.queryByRole("region", { name: "Gefundene Chats" })).toBeNull();
  expect(screen.getByRole("region", { name: "Klassen" })).toBe(list);
  expect(list.closest("[hidden]")).toBeNull();
});

test("says when nothing was found, when there is more, and when a search failed", async () => {
  chats = Array.from({ length: 50 }, (_, id) => chat(id));
  render(<App />);
  await screen.findByRole("heading", START);
  search("nichts");
  await screen.findByText("Dazu gibt es keinen Chat.");
  answers.search_chats = () => chats.map(({ id }) => ({ chat: id, message: null }));
  search("chat");
  await screen.findByText(/Es gibt vielleicht noch mehr/);
  answers.search_chats = fail({ kind: "historyUnavailable" });
  search("chats");
  await vi.waitFor(() => expect(alert()).toBe(explain({ kind: "historyUnavailable" })));
});

test("a late answer to earlier words does not replace the newest one", async () => {
  chats = [chat(1), chat(2)];
  let answer = (_: unknown) => {};
  answers.search_chats = () => new Promise((resolve) => answer = resolve);
  render(<App />);
  await screen.findByRole("heading", START);
  search("eins");
  await vi.waitFor(() => expect(called("search_chats").length).toBe(1));
  const late = answer;
  answers.search_chats = () => [{ chat: 2, message: null }];
  search("zwei");
  const found = await screen.findByRole("region", { name: "Gefundene Chats" });
  await act(() => Promise.resolve(late([{ chat: 1, message: null }])));
  expect(within(found).getAllByRole("listitem").map((one) => one.textContent))
    .toEqual([expect.stringMatching(/^Chat 2/)]);
});

test("a search leads to an answer between other steps", async () => {
  chats = [chat(1)];
  const answer = (text: string): Item => ({
    kind: "agent",
    text,
    sources: [],
    searchSuggestions: null,
  });
  more = [{ kind: "listed" }, { kind: "calculated" }, answer("Erstens."), { kind: "listed" }];
  more.push(answer("Zweitens."));
  const found = (item: number) => () => [
    { chat: 1, message: { item, before: "", word: "tens", after: "" } },
  ];
  render(<App />);
  await screen.findByRole("heading", START);
  const sought = () => document.querySelector(".sought")?.textContent;
  answers.search_chats = found(3);
  search("erstens");
  fireEvent.click(await screen.findByRole("button", { name: /^Chat 1tens/ }));
  await vi.waitFor(() => expect(sought()).toBe("Erstens."));
  answers.search_chats = found(5);
  search("zweitens");
  await vi.waitFor(() => expect(called("search_chats").length).toBe(2));
  await act(() => Promise.resolve());
  fireEvent.click(button(/^Chat 1tens/));
  await vi.waitFor(() => expect(sought()).toBe("Zweitens."));
  // Once more leads there once more.
  const scrolled = vi.spyOn(Element.prototype, "scrollIntoView");
  fireEvent.click(button(/^Chat 1tens/));
  await vi.waitFor(() => expect(scrolled).toHaveBeenCalled());
});

test("a problem can be read during a search", async () => {
  answers.create_class = fail({ kind: "failed" });
  render(<App />);
  await screen.findByRole("heading", START);
  await click("Neue Klasse");
  await acceptAdvice();
  await isReady();
  search("globus");
  await screen.findByText("Dazu gibt es keinen Chat.");
  expect(alert()).toMatch(/hat nicht geklappt/);
  expect(screen.getByRole("alert").closest("[hidden]")).toBeNull();
});

test("missing chats are not taken for no results", async () => {
  watching = { kind: "historyUnavailable" };
  answers.search_chats = () => [{ chat: 1, message: null }];
  render(<App />);
  await screen.findByRole("heading", START);
  search("globus");
  await vi.waitFor(() => expect(called("search_chats").length).toBe(1));
  await act(() => Promise.resolve());
  expect(alert()).toMatch(/^Deine Chats fehlen hier/);
  expect(screen.queryByText("Dazu gibt es keinen Chat.")).toBeNull();
});

const openPoint = async (name: string) => {
  render(<App />);
  fireEvent.click(await screen.findByRole("button", { name: "Einstellungen" }));
  fireEvent.click(await screen.findByRole("button", { name }));
};
/** Tells the page how much is done, and ends as the test wants it. */
type Doing = { tell: (done: number) => void; end: (result: unknown) => void };
const doing = (command: Command) => {
  const now = {} as Doing;
  answers[command] = (input) =>
    new Promise((end) => {
      const { done } = input as { done: Channel<number> };
      Object.assign(now, { tell: (part: number) => done.onmessage(part), end });
    });
  return now;
};

const finish = (doing: Doing, result: unknown) =>
  act(() => {
    doing.end(result);
    return Promise.resolve();
  });

test("saves a backup with or without older versions and says where it is", async () => {
  const now = doing("save_backup");
  await openPoint("Sicherung");
  await screen.findByText("Die Datei wird höchstens 240 MB groß.");
  expect(screen.getByText(/enthält alle deine Chats/)).toBeTruthy();
  expect(
    screen.getByText(
      /KI-Zugänge, den Link zu deinem Stundenplan und die Spracherkennung richtest du .* neu ein/,
    ),
  )
    .toBeTruthy();
  fireEvent.click(button("Sicherung speichern"));
  expect(called("save_backup")[0][1]).toMatchObject({ withVersions: true });
  // The teacher is still choosing the place.
  expect(screen.queryByRole("progressbar")).toBeNull();
  expect(button("Sicherung speichern").disabled).toBe(true);
  expect(button("Sicherung auswählen").disabled).toBe(true);
  act(() => now.tell(34));
  const progress = screen.getByRole("progressbar", { name: /gespeichert und geprüft: 34 %/ });
  expect(progress.getAttribute("value")).toBe("34");

  // It goes on while the teacher looks at something else.
  toStart();
  await screen.findByRole("heading", START);
  await finish(now, { location: "/media/stick/a.korrigio", megabytes: 230, leftOut: 2 });
  fireEvent.click(button("Einstellungen"));
  await screen.findByText("Gespeichert und geprüft: /media/stick/a.korrigio (230 MB)");
  expect(screen.getByText(/2 frühere Fassungen waren schon vorher beschädigt/)).toBeTruthy();

  fireEvent.click(await screen.findByRole("checkbox", { name: /Frühere Fassungen .*228 MB/ }));
  expect(screen.getByText("Die Datei wird höchstens 12 MB groß.")).toBeTruthy();
  expect(screen.getByText(/ältere Änderungen .* nicht mehr rückgängig/)).toBeTruthy();
  fireEvent.click(button("Sicherung speichern"));
  expect(called("save_backup")[1][1]).toMatchObject({ withVersions: false });
  expect(screen.queryByText(/Gespeichert und geprüft/)).toBeNull();
  // The teacher has cancelled.
  await finish(now, null);
  expect(screen.queryByText(/Gespeichert und geprüft/)).toBeNull();
  expect(alert()).toBeUndefined();
});

test("a small backup has nothing to choose, and what is wrong stands beside the button", async () => {
  answers.backup_size = () => ({ whole: 3, withoutVersions: 3 });
  answers.save_backup = () => Promise.reject({ kind: "badPlace", detail: "8b" });
  await openPoint("Sicherung");
  await screen.findByText("Die Datei wird höchstens 3 MB groß.");
  expect(screen.queryByRole("checkbox", { name: /Frühere/ })).toBeNull();
  await click("Sicherung speichern");
  await vi.waitFor(() => expect(alert()).toMatch(/gehört zu „8b“/));
  answers.open_backup = () => Promise.reject({ kind: "newer" });
  await click("Sicherung auswählen");
  await vi.waitFor(() => expect(alert()).toMatch(/neueren Version/));
});

const FOUND = {
  made: AT,
  holds: { classes: 2, areas: 0, chats: 41, events: 1 },
  folders: [
    { className: "8b Geografie", location: "C:\\Schule\\8b", isThere: false },
    { className: "10c Mathe", location: "/home/ada/Mathe", isThere: true },
  ],
  replaces: { classes: 1, areas: 0, chats: 3, events: 0 } as Amount | null,
};

test("shows what is in a backup and what it replaces before it comes back", async () => {
  const now = doing("open_backup");
  await openPoint("Sicherung");
  fireEvent.click(await screen.findByRole("button", { name: "Sicherung auswählen" }));
  act(() => now.tell(7));
  expect(screen.getByRole("progressbar", { name: "Die Sicherung wird geprüft: 7 %" })).toBeTruthy();
  await finish(now, FOUND);
  const found = within(screen.getByRole("region", { name: "Gefundene Sicherung" }));
  expect(found.getByText(/^Sicherung vom 23.12.2026, /)).toBeTruthy();
  expect(found.getByText("Darin sind 2 Klassen, 41 Chats und 1 Termin.")).toBeTruthy();
  const [first, second] = found.getAllByRole("listitem").map((one) => one.textContent);
  expect(first).toBe(
    "8b GeografieC:\\Schule\\8bNicht auf diesem Computer. Du wählst ihn danach neu aus.",
  );
  expect(second).toBe("10c Mathe/home/ada/Mathe");
  expect(alert()).toMatch(/ersetzt alles, .*: 1 Klasse, 3 Chats und 0 Termine/);
  expect(found.getByText(/Deine Dateien in den Ordnern bleiben, wie sie sind/)).toBeTruthy();
  await click("Abbrechen");
  expect(called("close_backup").length).toBe(1);
  expect(called("restore_backup").length).toBe(0);
  expect(screen.queryByText(/Darin sind/)).toBeNull();

  answers.open_backup = () => ({ ...FOUND, holds: { ...FOUND.holds, areas: 1 } });
  await click("Sicherung auswählen");
  await screen.findByText("Darin sind 2 Klassen, 1 Bereich, 41 Chats und 1 Termin.");
  await click("Abbrechen");
  answers.open_backup = () => FOUND;
  await click("Sicherung auswählen");
  await screen.findByText(/Darin sind/);
  answers.restore_backup = () => Promise.reject({ kind: "app", detail: { kind: "agentWorks" } });
  await click("Alles zurückholen");
  await screen.findByText(/Der Agent arbeitet gerade in einem Chat/);
  // It can be tried again. Then the app ends, and nothing answers.
  answers.restore_backup = () => new Promise(() => {});
  fireEvent.click(button("Alles zurückholen"));
  expect(button("Alles zurückholen").disabled).toBe(true);
  expect(called("restore_backup").length).toBe(2);
});

test("a backup can be brought back on the first start and when nothing else can be read", async () => {
  answers.read_settings = () => FIRST_START;
  answers.list_classes = () => [];
  answers.open_backup = () => ({ ...FOUND, replaces: { classes: 0, chats: 0, events: 0 } });
  render(<App />);
  await screen.findByRole("heading", WELCOME);
  await click("Sicherung auswählen");
  expect(await screen.findByText(/Darin sind 2 Klassen/)).toBeTruthy();
  // There is nothing to lose.
  expect(alert()).toBeUndefined();
  cleanup();

  answers.list_classes = fail({ kind: "historyUnavailable" });
  answers.open_backup = () => ({ ...FOUND, replaces: null });
  render(<App />);
  await vi.waitFor(() => expect(alert()).toMatch(/aus einer Sicherung zurück/));
  fireEvent.click(button("Einstellungen"));
  fireEvent.click(await screen.findByRole("button", { name: "Sicherung" }));
  fireEvent.click(await screen.findByRole("button", { name: "Sicherung auswählen" }));
  expect(await screen.findByText(/lässt sich nicht lesen. Es wird ersetzt/)).toBeTruthy();
});

test("says once how a restore ended", async () => {
  answers.restore_end = () => ({ kind: "restored", made: AT });
  render(<App />);
  await screen.findByText(/^Deine Sicherung vom 23.12.2026, .* Uhr ist zurückgeholt.$/);
  fireEvent.click(button("Hinweis schließen"));
  expect(screen.queryByText(/zurückgeholt/)).toBeNull();
  cleanup();
  answers.restore_end = () => ({ kind: "asBefore" });
  render(<App />);
  await screen.findByText(/In der App ist alles wie vorher/);
});

test("the start page lists folders that are gone until they are found", async () => {
  const gone = { class: 7, className: "8b Geografie", name: "8b", location: "C:\\Schule\\8b" };
  answers.missing_folders = () => [gone, { ...gone, class: 2, className: "10c Mathe" }];
  answers.find_folder = fail({ kind: "otherFolder", files: ["8b"] });
  render(<App />);
  await screen.findByRole("heading", { name: "2 Ordner fehlen" });
  expect(screen.getAllByText("Bisher: C:\\Schule\\8b").length).toBe(2);
  const name = "Ordner 8b von 8b Geografie auswählen";
  await click(name);
  expect(alert()).toMatch(/liegt keine der Dateien, .* „8b“/);
  answers.find_folder = () => {
    answers.missing_folders = () => [];
    return null;
  };
  const read = called("list_classes").length;
  await click(name);
  expect(called("find_folder").at(-1)![1]).toEqual({ class: 7, name: "8b" });
  await vi.waitFor(() => expect(screen.queryByRole("heading", { name: /Ordner fehl/ })).toBeNull());
  expect(called("list_classes").length).toBeGreaterThan(read);
});

test("a folder that has moved is chosen again beside the chat", async () => {
  answers.list_files = () => ({ ...listing, files: [], missing: ["Unterricht 8b"] });
  await start();
  answers.find_folder = () => {
    const folders = [{ name: "Unterricht 8b", location: "/home/ada/neu", shared: [] }];
    answers.list_classes = () => [{ ...geography, folders }, maths];
    answers.list_files = () => listing;
    return null;
  };
  await click("Ordner auswählen");
  expect(called("find_folder")).toEqual([["find_folder", { class: 7, name: "Unterricht 8b" }]]);
  await vi.waitFor(() => expect(listed()).toEqual(closedFiles));
  // The place of the folder is new everywhere.
  await click("Klasse bearbeiten");
  await screen.findByText("/home/ada/neu");
});

test("every problem with a backup has a sentence", () => {
  const sentences: [BackupProblem, RegExp][] = [
    [{ kind: "noSpace" }, /nicht genug Platz/],
    [{ kind: "badPlace", detail: null }, /eigene Ordner der App/],
    [{ kind: "foreign" }, /keine Sicherung von Korrigio Agent/],
    [{ kind: "damaged" }, /unvollständig oder beschädigt/],
    [{ kind: "app", detail: { kind: "calendarUnavailable" } }, /Kalender/],
    [{ kind: "app", detail: { kind: "unfinished" } }, /noch nicht abgeschlossen/],
  ];
  for (const [problem, sentence] of sentences) expect(explainBackup(problem)).toMatch(sentence);
  expect(explain({ kind: "noSpace" })).toMatch(/nicht genug Platz/);
});

const TAKE_ALONG = "Für eine andere Klasse verwenden";
const PREPARE = "Chat vorbereiten";
const ofOtherClass = () => screen.queryByRole("region", { name: "Aus einer anderen Klasse" });
const message = () => screen.getByLabelText<HTMLTextAreaElement>("Nachricht").value;

/** Opens the chat "Globus", in which the agent has read, made and renamed files and the teacher has added one. */
async function openGlobus(rest: Partial<ChatEntry> = {}) {
  chats = [chat(5, { name: "Globus", ...rest })];
  more = [
    { kind: "opened", files: ["8b/Plan.docx", "8b/Weg.docx", "8b/Alt.docx"], added: [] },
    { kind: "saved", description: "Erstellt.", files: ["8b/Blatt.docx"], unchecked: [] },
    {
      kind: "planned",
      answer: 1,
      newFolders: [],
      moves: [{ from: "8b/Blatt.docx", to: "8b/Globus/Blatt.docx" }],
      copies: [],
      unsure: [],
    },
    {
      kind: "teacher",
      text: "Dazu das Foto.",
      places: [],
      files: [{ path: "Angehängt/Tafel.jpg", preview: null }],
      origin: null,
    },
  ];
  answers.list_files = () => ({
    ...listing,
    files: [
      { folder: "8b", name: "Plan.docx", document: null },
      { folder: "8b", name: "Alt.docx", document: null },
      { folder: "8b/Globus", name: "Blatt.docx", document: 1 },
      { folder: "8b", name: "Fremd.docx", document: null },
    ],
  });
  render(<App />);
  const latest = await screen.findByRole("region", { name: "Letzte Chats" });
  fireEvent.click(within(latest).getByText("Globus"));
  await screen.findByText("Dazu das Foto.");
}

/** Opens the choice and returns its files with their ticks. */
async function openChoice() {
  await click(TAKE_ALONG);
  const list = await screen.findByRole("list", { name: "Dateien, die mitgehen" });
  return within(list).getAllByRole<HTMLInputElement>("checkbox");
}
const rows = (boxes: HTMLInputElement[]) =>
  boxes.map((box) => [box.closest("label")!.querySelector("span")!.textContent, box.checked]);
const isClosed = () => vi.waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());

test("takes a lesson along into another class, where it waits until it is sent", async () => {
  await openGlobus();
  const boxes = await openChoice();
  // What the chat made comes first and is ticked. What is gone or was never used is not there.
  expect(rows(boxes)).toEqual([
    ["Blatt.docx8b / Globus", true],
    ["Alt.docx8b", false],
    ["Plan.docx8b", false],
    ["Tafel.jpgAngehängt", false],
  ]);
  // There is only one other class.
  screen.getByRole("combobox", { name: "Klasse: 10c Mathe" });
  fireEvent.click(boxes[3]);
  fireEvent.click(boxes[1]);
  fireEvent.click(boxes[1]);
  await click(PREPARE);
  await isClosed();
  expect(called("hand_over")).toEqual([
    ["hand_over", {
      chat: 5,
      files: ["8b/Globus/Blatt.docx", "Angehängt/Tafel.jpg"],
      receiver: "otherClass",
    }],
  ]);

  expect(heading()).toBe("10c Mathe");
  expect(ofOtherClass()!.textContent).toContain("Aus dem Chat „Globus“ der Klasse „8b Geografie“");
  const summary = () => screen.getByLabelText<HTMLTextAreaElement>("Ziel und Konzept");
  expect(summary().value).toBe("Ziel: Orte finden.");
  screen.getByText("Blatt.docx");
  expect(message()).toContain("Was würdest du dafür ändern?");
  expect(called("begin_chat")).toEqual([]);

  // It waits while the teacher is somewhere else.
  fireEvent.change(summary(), { target: { value: "Ziel: Orte schnell finden." } });
  toStart();
  await click("10c Mathe");
  expect(summary().value).toBe("Ziel: Orte schnell finden.");
  fireEvent.change(screen.getByLabelText("Nachricht"), { target: { value: "Mehr Übungen." } });
  answers.begin_chat = () => {
    chats = [chat(6, { class: 2, name: "Globus" }), ...chats];
    tellChats();
    return 6;
  };
  await click("Senden");
  await vi.waitFor(() => expect(called("begin_chat").length).toBe(1));
  expect(called("begin_chat")[0][1]).toMatchObject({
    class: 2,
    text: "Mehr Übungen.",
    files: [21],
    background: {
      prepares: [],
      origin: { chat: "Globus", class: "8b Geografie", summary: "Ziel: Orte schnell finden." },
    },
  });
  await click("Neuer Chat");
  await screen.findByRole("heading", { name: "Was möchtest du vorbereiten?" });
  expect([ofOtherClass(), message()]).toEqual([null, ""]);
  expect(called("remove_files")).toEqual([]);
});

test("what was taken along can be discarded, and a message from before stays", async () => {
  await openGlobus();
  await click("10c Mathe");
  fireEvent.change(await screen.findByLabelText("Nachricht"), { target: { value: "Angefangen" } });
  const take = async (id: number) => {
    answers.hand_over = () => handed({ files: [{ id, name: `${id}.docx`, preview: null }] });
    await click("8b Geografie");
    await openChat("Globus");
    await openChoice();
    await click(PREPARE);
    await isClosed();
    await screen.findByText(`${id}.docx`);
  };
  await take(21);
  // Another one takes its place, and the app gets the files of the first one back.
  await take(22);
  expect(screen.queryByText("21.docx")).toBeNull();
  expect(called("remove_files")).toEqual([["remove_files", { files: [21] }]]);
  await click("Was aus der anderen Klasse kommt, verwerfen");
  expect([ofOtherClass(), message()]).toEqual([null, "Angefangen"]);
  expect(screen.queryByText("22.docx")).toBeNull();
  expect(called("remove_files").at(-1)).toEqual(["remove_files", { files: [22] }]);

  // Why it could not be sent goes with it, also when that comes only after it was discarded.
  await take(24);
  let refuse = () => {};
  answers.begin_chat = () => new Promise((_, reject) => refuse = () => reject({ kind: "failed" }));
  await click("Senden");
  await vi.waitFor(() => expect(called("begin_chat").length).toBe(1));
  refuse();
  await screen.findByRole("alert");
  await take(25);
  expect(alert()).toBeUndefined();
  fireEvent.click(button("Senden"));
  await vi.waitFor(() => expect(called("begin_chat").length).toBe(2));
  await click("Was aus der anderen Klasse kommt, verwerfen");
  await take(26);
  expect(button("Senden").disabled).toBe(false);
  refuse();
  await settle();
  expect(alert()).toBeUndefined();
  // Nor does the chat take the place of the next one, when it could be begun.
  let begin = () => {};
  answers.begin_chat = () => new Promise((done) => begin = () => done(6));
  fireEvent.click(button("Senden"));
  await vi.waitFor(() => expect(called("begin_chat").length).toBe(3));
  await click("Was aus der anderen Klasse kommt, verwerfen");
  await take(27);
  begin();
  await settle();
  screen.getByText("27.docx");
  expect(ofOtherClass()).not.toBeNull();

  // It goes with its class.
  await take(23);
  await click("Klasse bearbeiten");
  await click(/^Klasse entfernen/);
  await click(/^(Klasse )?[Ee]ntfernen$/);
  await vi.waitFor(() =>
    expect(called("remove_files").at(-1)).toEqual(["remove_files", { files: [23] }])
  );
});

test("says which files cannot come along and goes on without them", async () => {
  await openGlobus();
  const refuse = (name: string, reason: "tooLarge" | "damaged") => ({ name, reason });
  answers.hand_over = () => ({
    kind: "refused",
    value: [refuse("8b/Globus/Blatt.docx", "damaged"), refuse("Angehängt/Tafel.jpg", "tooLarge")],
  });
  const boxes = await openChoice();
  fireEvent.click(boxes[3]);
  await click(PREPARE);
  await vi.waitFor(() => expect(alert()).toContain("Nicht hinzugefügt: „Blatt.docx“"));
  expect(alert()).toContain("„Tafel.jpg“. Das ist zu groß.");
  expect(boxes.map(({ checked }) => checked)).toEqual([false, false, false, false]);

  // One that is gone since the list was read.
  fireEvent.click(boxes[2]);
  answers.hand_over = fail({ kind: "missing", files: ["8b/Plan.docx"] });
  answers.list_files = () => ({
    ...listing,
    files: [{ folder: "8b", name: "Alt.docx", document: null }],
  });
  await click(PREPARE);
  await vi.waitFor(() => expect(alert()).toContain("„8b/Plan.docx“ ist nicht mehr"));
  await vi.waitFor(() => expect(screen.getAllByRole("checkbox").length).toBe(2));
  answers.hand_over = () => handed({ files: [] });
  await click(PREPARE);
  await isClosed();
  expect(called("hand_over").at(-1)![1]).toEqual({ chat: 5, files: [], receiver: "otherClass" });
  expect(ofOtherClass()).not.toBeNull();
});

test("what was taken along waits while a chosen lesson is prepared", async () => {
  const occasion = { ...lesson.occasion, class: 2 };
  answers.read_upcoming = withLesson({ ...lesson, occasion });
  answers.begin_chat = () => 9;
  await openGlobus();
  await openChoice();
  await click(PREPARE);
  await isClosed();
  expect(ofOtherClass()).not.toBeNull();
  toStart();
  await click("Noch nichts vorbereitet");
  expect(ofOtherClass()).toBeNull();
  expect(message()).toBe("");
  await click("Vorschlag für diese Stunde");
  await vi.waitFor(() => expect(called("begin_chat").length).toBe(1));
  expect(called("begin_chat")[0][1]).toMatchObject({
    background: { prepares: occasion.parts, origin: null },
  });
  // So it does for a chosen teaching sequence.
  answers.read_year = schoolYear;
  await click("Neuer Chat");
  await click("Mein Schuljahr");
  await click("Klima");
  screen.getByText(/^Für die Unterrichtssequenz/);
  expect(ofOtherClass()).toBeNull();
  // It is still there afterwards, with its files.
  await click("Neuer Chat");
  await vi.waitFor(() => expect(ofOtherClass()).not.toBeNull());
  screen.getByText("Blatt.docx");
});

test("a chat without files and one without a summary can be taken along too", async () => {
  await openGlobus();
  await click(TAKE_ALONG);
  await screen.findByRole("list", { name: "Dateien, die mitgehen" });
  await click("Abbrechen");
  await isClosed();
  expect(called("hand_over")).toEqual([]);

  // Files in a folder that cannot be reached are not gone.
  answers.list_files = () => ({ ...listing, files: [], missing: ["Stick"] });
  await click(TAKE_ALONG);
  await vi.waitFor(() => expect(alert()).toContain("lässt sich nicht öffnen: „Stick“"));
  expect(rows(screen.getAllByRole("checkbox"))).toEqual([["Tafel.jpgAngehängt", false]]);
  await click("Abbrechen");
  answers.list_files = fail({ kind: "historyUnavailable" });
  await click(TAKE_ALONG);
  await vi.waitFor(() => expect(alert()).toContain("lassen sich nicht laden"));

  answers.hand_over = () =>
    handed({
      files: [],
      problem: "limitReached",
      origin: { chat: "Globus", class: "8b Geografie", summary: "" },
    });
  await click(PREPARE);
  await isClosed();
  expect(ofOtherClass()!.textContent).toContain("Das Limit deines KI-Zugangs ist erreicht.");
  expect(screen.getByLabelText<HTMLTextAreaElement>("Ziel und Konzept").value).toBe("");
});

test("what arrives after the teacher has cancelled is given back", async () => {
  await openGlobus();
  await openChoice();
  let arrive: (handed: HandedOver) => void = () => {};
  answers.hand_over = () => new Promise<HandedOver>((resolve) => arrive = resolve);
  fireEvent.click(screen.getByRole("button", { name: PREPARE }));
  await screen.findByText("Deine KI fasst den Chat zusammen …");
  expect(screen.getByRole<HTMLButtonElement>("button", { name: PREPARE }).disabled).toBe(true);
  fireEvent.click(screen.getByRole("button", { name: "Abbrechen" }));
  await isClosed();
  act(() => arrive(handed()));
  await vi.waitFor(() =>
    expect(called("remove_files")).toEqual([["remove_files", { files: [21] }]])
  );
  expect(heading()).toBe("8b Geografie");
  await click("10c Mathe");
  expect(ofOtherClass()).toBeNull();
});

test("says when a chat cannot be taken along, and lets the teacher choose the class", async () => {
  await openGlobus({ state: "working" });
  const button = () => screen.findByRole("button", { name: TAKE_ALONG });
  const reason = async () => (await button()).textContent;
  expect(await reason()).toBe("Das geht wieder, sobald der Agent fertig ist.");
  fireEvent.click(await button());
  expect(screen.queryByRole("dialog")).toBeNull();
  cleanup();

  answers.list_classes = () => [geography];
  await openGlobus();
  expect(await reason()).toBe("Dafür brauchst du eine zweite Klasse.");
  cleanup();

  const history: Class = {
    id: 9,
    name: "9a Geschichte",
    kind: "class" as const,
    colour: "violet",
    folders: [],
  };
  answers.list_classes = () => [geography, maths, history];
  await openGlobus();
  await openChoice();
  const prepare = screen.getByRole<HTMLButtonElement>("button", { name: PREPARE });
  expect(prepare.disabled).toBe(true);
  fireEvent.click(screen.getByRole("combobox", { name: "Klasse: Klasse auswählen" }));
  const options = screen.getAllByRole("option").map((option) => option.textContent);
  expect(options).toEqual(["9a Geschichte", "10c Mathe"]);
  fireEvent.click(screen.getByRole("option", { name: "9a Geschichte" }));
  expect(prepare.disabled).toBe(false);
  await click(PREPARE);
  await isClosed();
  expect(heading()).toBe("9a Geschichte");
  cleanup();

  await openGlobus({ class: null });
  expect(screen.queryByRole("button", { name: TAKE_ALONG })).toBeNull();
});

test("a chat says from which chat and class it comes", async () => {
  chats = [chat(5, { name: "Globus" })];
  more = [{
    kind: "teacher",
    text: "Was würdest du ändern?",
    places: [],
    files: [],
    origin: { chat: "Längengrade", class: "9c", summary: "Ziel: Orte finden." },
  }];
  render(<App />);
  const latest = await screen.findByRole("region", { name: "Letzte Chats" });
  fireEvent.click(within(latest).getByText("Globus"));
  const origin = await screen.findByText("Aus dem Chat „Längengrade“ der Klasse „9c“");
  expect(origin.closest(".teacher")!.querySelector("details")!.textContent)
    .toBe("Ziel und KonzeptZiel: Orte finden.");
});

const PASS_ON = "An Kollegen weitergeben";
const OPEN_LESSON = "Material von Kollegen öffnen";
const field = (name: string) => screen.getByLabelText<HTMLTextAreaElement>(name);
const saveLesson = () =>
  screen.getByRole<HTMLButtonElement>("button", { name: "Als ZIP-Datei speichern" });

test("gives a lesson to a colleague as a file, with what the teacher has seen", async () => {
  // It needs no second class.
  answers.list_classes = () => [geography];
  await openGlobus();
  answers.hand_over = () =>
    handed({ origin: { chat: "", class: null, summary: "Ziel: Orte finden." } });
  await click(PASS_ON);
  await screen.findByRole("list", { name: "Dateien, die mitgehen" });
  expect(screen.queryByRole("combobox", { name: /^Klasse/ })).toBeNull();
  await click("Weiter");
  await screen.findByLabelText("Titel");
  expect(called("hand_over")).toEqual([
    ["hand_over", { chat: 5, files: ["8b/Globus/Blatt.docx"], receiver: "colleague" }],
  ]);
  within(screen.getByRole("list", { name: "Dateien, die mitgehen" })).getByText("Blatt.docx");
  screen.getByText(/das du weitergeben darfst, und keine Daten von Schülern/);
  // Without a title nobody knows what it is.
  expect(saveLesson().disabled).toBe(true);
  fireEvent.change(field("Titel"), { target: { value: "Der Globus" } });
  fireEvent.change(field("Ziel und Konzept"), { target: { value: "Ziel: Orte schnell finden." } });

  // The teacher closes the dialog of the system, and then the drive is full.
  answers.save_lesson = () => null;
  fireEvent.click(saveLesson());
  await vi.waitFor(() => expect(saveLesson().disabled).toBe(false));
  expect(screen.queryByText(/^Gespeichert:/)).toBeNull();
  answers.save_lesson = fail({ kind: "noSpace" });
  fireEvent.click(saveLesson());
  await vi.waitFor(() => expect(alert()).toMatch(/nicht genug Platz/));
  answers.save_lesson = () => "/home/ada/Der Globus.zip";
  fireEvent.click(saveLesson());
  await screen.findByText(
    /^Gespeichert: \/home\/ada\/Der Globus.zip. .* Die App verschickt nichts/,
  );
  expect(called("save_lesson").at(-1)).toEqual([
    "save_lesson",
    { title: "Der Globus", summary: "Ziel: Orte schnell finden.", files: [21] },
  ]);
  // What is written afterwards is not in the file.
  fireEvent.change(field("Titel"), { target: { value: "Der Atlas" } });
  expect(screen.queryByText(/^Gespeichert:/)).toBeNull();
  expect(called("remove_files")).toEqual([]);
  await click("Abbrechen");
  await isClosed();
  expect(called("remove_files")).toEqual([["remove_files", { files: [21] }]]);
  expect(called("begin_chat")).toEqual([]);
});

test("the copies for a colleague are given back when the chat is left", async () => {
  await openGlobus();
  answers.hand_over = () => ({
    kind: "refused",
    value: [{ name: "8b/Globus/Blatt.docx", reason: "keepsNames" }],
  });
  await click(PASS_ON);
  await screen.findByRole("list", { name: "Dateien, die mitgehen" });
  await click("Weiter");
  await vi.waitFor(() => expect(alert()).toMatch(/„Blatt.docx“.*Namen des Verfassers nicht/));
  answers.hand_over = () =>
    handed({ problem: "limitReached", origin: { chat: "Globus", class: null, summary: "" } });
  await click("Weiter");
  await screen.findByLabelText("Titel");
  expect(alert()).toContain("Das Limit deines KI-Zugangs ist erreicht.");
  act(() => clickMessage(null));
  await isClosed();
  expect(called("remove_files")).toEqual([["remove_files", { files: [21] }]]);
});

test("opens the file of a colleague, which then waits in a class", async () => {
  render(<App />);
  await click(OPEN_LESSON);
  answers.open_lesson = () => null;
  await click("ZIP-Datei auswählen");
  await vi.waitFor(() => expect(called("open_lesson").length).toBe(1));
  expect(screen.queryByText("Der Globus")).toBeNull();
  answers.open_lesson = () => Promise.reject({ kind: "newer" });
  await click("ZIP-Datei auswählen");
  await vi.waitFor(() => expect(alert()).toMatch(/neueren Version/));
  answers.open_lesson = () => ofColleague(31);
  await click("ZIP-Datei auswählen");
  await screen.findByRole("heading", { name: "Der Globus" });
  screen.getByText("Ziel: Orte finden.");
  screen.getByText("Karte.pdf");
  expect(alert()).toBeUndefined();
  // Another file is dropped on the dialog, and the app forgets the first one.
  answers.open_lesson = () => ofColleague(32);
  const { drag } = called("watch_drops" as Command).at(-1)![1] as { drag: Channel<string> };
  act(() => drag.onmessage("dropped"));
  await vi.waitFor(() =>
    expect(called("remove_files")).toEqual([["remove_files", { files: [31] }]])
  );
  expect(called("open_lesson").map(([, input]) => input)).toEqual([
    { isDropped: false },
    { isDropped: false },
    { isDropped: false },
    { isDropped: true },
  ]);
  const prepare = screen.getByRole<HTMLButtonElement>("button", { name: PREPARE });
  expect(prepare.disabled).toBe(true);
  fireEvent.click(screen.getByRole("combobox", { name: "Klasse: Klasse auswählen" }));
  fireEvent.click(screen.getByRole("option", { name: "10c Mathe" }));
  await click(PREPARE);
  await isClosed();
  expect(heading()).toBe("10c Mathe");
  const from = screen.getByRole("region", { name: "Von Kollegen" });
  expect(from.textContent).toContain("„Der Globus“ aus einer ZIP-Datei von Kollegen");
  expect(from.textContent).not.toContain("anderen Klasse");
  expect(message()).toContain("von Kollegen bekommen");
  await click("Senden");
  await vi.waitFor(() => expect(called("begin_chat").length).toBe(1));
  expect(called("begin_chat")[0][1]).toMatchObject({
    class: 2,
    files: [32],
    background: { origin: { chat: "Der Globus", class: null, summary: "Ziel: Orte finden." } },
  });
  expect(called("remove_files").length).toBe(1);
});

test("the file of a colleague is forgotten without a class and after closing", async () => {
  answers.list_classes = () => [];
  render(<App />);
  await click(OPEN_LESSON);
  await click("ZIP-Datei auswählen");
  await screen.findByText(/^Dafür brauchst du eine Klasse/);
  expect(screen.queryByRole("button", { name: PREPARE })).toBeNull();
  await click("Abbrechen");
  await isClosed();
  expect(called("remove_files")).toEqual([["remove_files", { files: [31] }]]);
  // What arrives only after closing is not wanted either.
  let arrive: (taken: unknown) => void = () => {};
  answers.open_lesson = () => new Promise((resolve) => arrive = resolve);
  await click(OPEN_LESSON);
  fireEvent.click(button("ZIP-Datei auswählen"));
  await screen.findByText("Die Datei wird gelesen …");
  fireEvent.click(button("Abbrechen"));
  await isClosed();
  arrive(ofColleague(33));
  await vi.waitFor(() =>
    expect(called("remove_files").at(-1)).toEqual(["remove_files", { files: [33] }])
  );
});

test("every problem with the file of a colleague has a sentence", () => {
  const sentences: [LessonProblem, RegExp][] = [
    [{ kind: "foreign" }, /nicht aus Korrigio Agent/],
    [{ kind: "damaged" }, /unvollständig/],
    [{ kind: "tooLarge" }, /100 MB/],
    [{ kind: "several" }, /mehrere Dateien/],
    [{ kind: "files", detail: [{ name: "a.docx", reason: "damaged" }] }, /„a.docx“/],
    [{ kind: "app", detail: { kind: "historyUnavailable" } }, /lassen sich nicht laden/],
  ];
  for (const [problem, sentence] of sentences) expect(explainLesson(problem)).toMatch(sentence);
});
