import type { Channel } from "@tauri-apps/api/core";
import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { App } from "./App.tsx";
import type {
  ChatEntry_Serialize as ChatEntry,
  Class_Serialize as Class,
  Comparison_Serialize as Comparison,
  Content,
  Document_Serialize as Document,
  Drawing,
  FileChange_Serialize as FileChange,
  Item_Serialize as Item,
  LastChange,
  ListedFile_Serialize as ListedFile,
  Listing_Serialize as Listing,
  NextMessage_Serialize as NextMessage,
  PdfOfDocument,
  Problem,
  Progress_Serialize as Progress,
  Settings_Serialize as Settings,
  Unshown,
} from "./bindings.ts";
import { filesOf } from "./FilesPanel.tsx";
import { explain } from "./problems.ts";

const ROOT = "Unterricht 8b";
const geography: Class = {
  id: 7,
  name: "8b Geografie",
  kind: "class" as const,
  colour: "blue",
  folders: [{ name: ROOT, location: "/home/ada/Unterricht 8b", shared: [] }],
};
const maths: Class = { ...geography, id: 2, name: "10c Mathe" };
const file = (path: string): ListedFile => {
  const at = path.lastIndexOf("/");
  return { folder: path.slice(0, at), name: path.slice(at + 1), document: null };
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
const PLAN = `${ROOT}/Plan.docx`;
const A4: [number, number] = [595, 842];

let calls: [string, Record<string, unknown>][];
let files: string[];
let gone: ListedFile[];
/** What `open_file` waits for. */
let opening: Promise<null> | null;
let settings: Settings | Problem;
let items: Item[];
let chats: ChatEntry[];
let tell: (step: Progress) => void;
/** The document that `show_document` returns, or why it does not. */
let shown: Document | Problem;
/** Answers for `show_document` when it takes long. */
let reading: (() => Promise<Document>) | null;
/** What `file_stamp` returns while it differs from the stamp of the document. */
let stamp: string | Problem | null;
/** How `draw_pages` answers. */
let draw: (first: number, last: number, version: string) => Drawing | null | Promise<Drawing>;
/** The change of the class that can be undone. */
let lastChange: LastChange | null;
/** What `compare_change` returns. */
let compared: Comparison | Problem | null;
/** Why a command does not work. */
let refusals: Record<string, Problem>;
/** A message that comes back into the field. */
let taken: NextMessage | null;
/** What `save_pdf` and `open_to_print` return, one after the other. */
let pdfs: (PdfOfDocument | Unshown | null)[];

const pages = (count: number, version = "a"): Document => ({
  stamp: version,
  change: null,
  hasOldPdf: false,
  content: { kind: "pages", value: { version, sizes: Array.from({ length: count }, () => A4) } },
});
const only = (content: Content): Document => ({
  stamp: "a",
  content,
  change: null,
  hasOldPdf: false,
});
const range = (first: number, last: number) =>
  Array.from({ length: last - first + 1 }, (_, index) => first + index);
const drawn = (first: number, last: number): Drawing => ({
  kind: "pages",
  value: range(first, last).map((page) => ({
    page,
    picture: `data:image/jpeg;base64,${"stamp" in shown ? shown.stamp : ""}${page}`,
    incomplete: page === 3,
  })),
});
const orFail = <T,>(value: T | Problem): T | Promise<never> =>
  typeof value === "object" && value !== null && "kind" in value && !("value" in value)
    ? Promise.reject(value)
    : value as T;

/** jsdom has no layout, so the tests say what is visible. */
let see: (first: number, last: number) => void;
/** The panel or the window has got another size. */
let resize: () => void;

beforeEach(() => {
  vi.useFakeTimers({ shouldAdvanceTime: true });
  calls = [];
  files = [PLAN, `${ROOT}/Globus/1.10 Zeitzonen.pptx`, `${ROOT}/Globus/1.9 Längengrade.pptx`];
  gone = [];
  opening = null;
  settings = SETTINGS;
  items = [{ kind: "teacher", origin: null, text: "Plane eine Stunde.", places: [], files: [] }];
  chats = [4, 5].map((id) => ({
    id,
    class: 7,
    name: `Chat ${id}`,
    at: 1,
    state: "finished",
    isNew: false,
  }));
  shown = pages(100);
  stamp = null;
  reading = null;
  draw = drawn;
  lastChange = null;
  compared = null;
  taken = null;
  refusals = {};
  pdfs = [];
  Element.prototype.scrollIntoView = () => Promise.resolve();
  vi.stubGlobal(
    "ResizeObserver",
    class {
      constructor(tell: () => void) {
        resize = tell;
      }
      observe() {}
      disconnect() {}
    },
  );
  vi.stubGlobal(
    "IntersectionObserver",
    class {
      all: HTMLElement[] = [];
      constructor(tell: (entries: object[]) => void) {
        see = (first, last) =>
          act(() =>
            tell(this.all.map((target) => {
              const page = Number(target.dataset.page);
              return { target, isIntersecting: page >= first && page <= last };
            }))
          );
      }
      observe(page: HTMLElement) {
        this.all.push(page);
      }
      disconnect() {
        this.all = [];
      }
    },
  );
  mockIPC((command, input) => {
    const given = input as Record<string, unknown>;
    calls.push([command, given]);
    if (refusals[command]) return Promise.reject(refusals[command]);
    switch (command) {
      case "missing_folders":
        return [];
      case "list_classes":
        return [geography, maths];
      case "ai_accounts":
        return {
          chatGpt: { state: "connected", email: null, free: false },
          gemini: { state: "notConnected" },
          grok: { state: "notConnected" },
          own: { state: "notConnected" },
          ownModel: null,
        };
      case "read_settings":
        return orFail(settings);
      case "watch_chats":
        return (given.list as Channel<ChatEntry[]>).onmessage(chats);
      case "open_chat": {
        tell = (step) => (given.progress as Channel<Progress>).onmessage(step);
        const choice = { model: "astra", effort: "balanced" } as const;
        return tell({ kind: "now", value: { choice, items, live: null, pause: null, next: null } });
      }
      case "list_files": {
        const known = given.class === 7 ? geography : maths;
        const rest = { truncated: false, unreadable: false, missing: [], gone };
        return {
          ...known,
          ...rest,
          files: files.map(file),
          last_change: lastChange,
        } satisfies Listing;
      }
      case "take_next":
        return taken;
      case "open_file":
        return opening;
      case "show_history":
        return [];
      case "show_document":
        return reading?.() ?? orFail(shown);
      case "file_stamp":
        return orFail(stamp ?? ("stamp" in shown ? shown.stamp : shown));
      case "draw_pages":
        return draw(given.first as number, given.last as number, given.version as string);
      case "compare_change":
        return orFail(compared);
      case "save_pdf":
      case "open_to_print":
        return pdfs.shift();
      case "begin_chat":
        return 5;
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
  vi.useRealTimers();
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

const called = (command: string) =>
  calls.filter(([name]) => name === command).map(([, input]) => input);
const button = (name: string | RegExp) => screen.getByRole<HTMLButtonElement>("button", { name });
const click = async (name: string | RegExp) =>
  fireEvent.click(await screen.findByRole("button", { name }));
/** Opens a chat from the latest ones in the bar. An open class shows its chats a second time. */
const openChat = async (name: string) => {
  const latest = within(await screen.findByRole("region", { name: "Letzte Chats" }));
  fireEvent.click(await latest.findByRole("button", { name: new RegExp(`^${name}`) }));
};
const panel = () => screen.queryByRole("complementary", { name: "Dateien" });
const rows = () =>
  [...document.querySelectorAll(".folder > button, .file > :first-child")].map((row) =>
    row.textContent
  );
const pictures = () =>
  screen.queryAllByRole<HTMLImageElement>("img", { name: /^Seite/ }).map((one) =>
    one.src.replace("data:image/jpeg;base64,", "")
  );
const wait = (seconds: number) => act(() => vi.advanceTimersByTimeAsync(seconds * 1000));

/** Opens a chat of the class. */
async function start(name = "Chat 4") {
  render(<App />);
  await click("8b Geografie");
  await openChat(name);
  await screen.findByText("Plane eine Stunde.");
}

/** Shows the plan in the panel. */
async function showPlan() {
  await start();
  await click("Dateien");
  await click("Plan.docx");
  return await screen.findByRole("region", { name: "Plan.docx" });
}

const pagesOfPlan = () => screen.findByRole("region", { name: "Seiten von Plan.docx" });

/** Every new arrangement of the panel that was stored. The tabs are stored with the other settings as well. */
const arranged = () => {
  const all = called("write_settings").map(({ settings }) => (settings as Settings).files);
  const before = [(settings as Settings).files, ...all];
  return all.filter((files, index) => JSON.stringify(files) !== JSON.stringify(before[index]));
};

test("the panel opens, closes and changes its width, and remembers this", async () => {
  await start();
  expect(panel()).toBeNull();
  expect(called("list_files")).toEqual([]);
  await click("Dateien");
  expect(panel()).not.toBeNull();
  await vi.waitFor(() => expect(rows()).toEqual(["Globus2", "Plan.docx"]));
  const edge = screen.getByRole("separator", { name: "Breite der Dateien" });
  fireEvent.keyDown(edge, { key: "ArrowLeft" });
  expect(edge.getAttribute("aria-valuenow")).toBe("464");
  // Never narrower than a name needs.
  for (let press = 0; press < 20; press += 1) fireEvent.keyDown(edge, { key: "ArrowRight" });
  expect(edge.getAttribute("aria-valuenow")).toBe("280");
  await click("Dateien schließen");
  expect(panel()).toBeNull();
  await vi.waitFor(() => {
    const stored = arranged();
    expect(stored.slice(0, 2)).toEqual([{ open: true, width: 440 }, { open: true, width: 464 }]);
    expect(stored.at(-1)).toEqual({ open: false, width: 280 });
  });
});

test("the mouse moves the edge, and only the last width is stored", async () => {
  settings = { ...SETTINGS, files: { open: true, width: 500 } };
  await start();
  const edge = await screen.findByRole("separator", { name: "Breite der Dateien" });
  edge.setPointerCapture = vi.fn();
  const move = (clientX: number) =>
    fireEvent(edge, new MouseEvent("pointermove", { bubbles: true, clientX }));
  move(100);
  expect(edge.getAttribute("aria-valuenow")).toBe("500");
  fireEvent(edge, new MouseEvent("pointerdown", { bubbles: true }));
  move(globalThis.innerWidth - 600);
  move(globalThis.innerWidth - 640);
  expect(edge.getAttribute("aria-valuenow")).toBe("640");
  expect(arranged()).toEqual([]);
  fireEvent(edge, new MouseEvent("lostpointercapture", { bubbles: true }));
  await vi.waitFor(() => expect(arranged()).toEqual([{ open: true, width: 640 }]));
});

test("the panel works without settings", async () => {
  settings = { kind: "failed" };
  await start();
  await click("Dateien");
  expect(panel()).not.toBeNull();
  fireEvent.keyDown(screen.getByRole("separator"), { key: "ArrowLeft" });
  expect(screen.getByRole("separator").getAttribute("aria-valuenow")).toBe("464");
  expect(called("write_settings")).toEqual([]);
});

test("there is a panel beside a new chat, and none without a class", async () => {
  settings = { ...SETTINGS, files: { open: true, width: 440 } };
  chats = chats.map((chat) => chat.id === 5 ? { ...chat, class: null } : chat);
  render(<App />);
  await screen.findByRole("heading", { name: "Was möchtest du vorbereiten?" });
  expect(panel()).toBeNull();
  await click("8b Geografie");
  expect(panel()).not.toBeNull();
  await click("Gedächtnis");
  expect(panel()).toBeNull();
  await click("Ohne Klasse");
  await openChat("Chat 5");
  await screen.findByText("Plane eine Stunde.");
  expect(panel()).toBeNull();
  expect(screen.queryByRole("button", { name: "Dateien" })).toBeNull();
});

test("five hundred files are closed at first and found by their names", async () => {
  files = range(1, 500).map((number) =>
    `${ROOT}/Kapitel ${number % 20}/Teil ${number % 5}/${number} Übung.docx`
  );
  // As macOS can store it.
  files.push(`${ROOT}/Kapitel 3/U\u0308bung Wüste.pdf`);
  await start();
  await click("Dateien");
  await vi.waitFor(() => expect(rows().length).toBe(20));
  expect(rows().slice(0, 4)).toEqual(["Kapitel 025", "Kapitel 125", "Kapitel 225", "Kapitel 326"]);
  await click(/^Kapitel 3/);
  expect(rows().slice(3, 6)).toEqual(["Kapitel 326", "Teil 325", "U\u0308bung Wüste.pdf"]);
  const search = screen.getByRole("searchbox", { name: "Dateien suchen" });
  const find = (value: string) => {
    fireEvent.change(search, { target: { value } });
    return rows();
  };
  expect(find("ÜBUNG wüs")).toEqual(["U\u0308bung Wüste.pdfKapitel 3"]);
  expect(find(" 499 ")).toEqual(["499 Übung.docxKapitel 19/Teil 4"]);
  // The name of a folder helps as well.
  expect(find("wüste kapitel").length).toBe(1);
  expect(find("übung").length).toBe(200);
  screen.getByText(/Es gibt noch mehr/);
  expect(find("gibt es nicht")).toEqual([]);
  screen.getByText("Keine Datei heißt so.");
  // What was open is still open.
  expect(find("").length).toBe(22);
});

test("the files of the chat come first", async () => {
  files.push(...range(1, 7).map((number) => `${ROOT}/Neu/${number}.docx`));
  items = [
    {
      kind: "opened",
      files: [PLAN, ...range(1, 6).map((one) => `${ROOT}/Neu/${one}.docx`)],
      added: [],
    },
    { kind: "lookedAt", file: `${ROOT}/noch nicht da.docx` },
    { kind: "saved", description: "Neu.", files: [`${ROOT}/weg.docx`, PLAN], unchecked: [] },
  ];
  render(<App />);
  await click("8b Geografie");
  await openChat("Chat 4");
  await click("Dateien");
  const used = await screen.findByRole("region", { name: "In diesem Chat" });
  const names = () => within(used).getAllByRole("listitem").map((one) => one.textContent);
  expect(names()).toEqual(["Plan.docx", ...[6, 5, 4, 3].map((one) => `${one}.docxNeu`)]);
  await click("2 weitere Dateien anzeigen");
  expect(names().length).toBe(7);
  // The next step of the agent brings the next file.
  act(() =>
    tell({ kind: "item", value: { kind: "opened", files: [`${ROOT}/Neu/7.docx`], added: [] } })
  );
  expect(names()[0]).toBe("7.docxNeu");
  // Another chat has its own.
  items = [{ kind: "teacher", origin: null, text: "Etwas anderes.", places: [], files: [] }];
  await openChat("Chat 5");
  await screen.findByText("Etwas anderes.");
  expect(screen.queryByRole("region", { name: "In diesem Chat" })).toBeNull();
});

test("says that one more file is hidden", async () => {
  files = range(1, 6).map((number) => `${ROOT}/${number}.docx`);
  items.push({ kind: "opened", files, added: [] });
  await start();
  await click("Dateien");
  await click("1 weitere Datei anzeigen");
  const used = screen.getByRole("region", { name: "In diesem Chat" });
  expect(within(used).getAllByRole("listitem").length).toBe(6);
});

/** What the browser sends for so many quick clicks. */
const clicks = (element: HTMLElement, count: number) =>
  range(1, count).forEach((detail) => fireEvent.click(element, { detail }));

test("a button in the list opens a file at once, one after the other", async () => {
  files = [PLAN, `${ROOT}/Karte.GGB`, `${ROOT}/Skript.py`, `${ROOT}/ohne Endung`, `${ROOT}/.docx`];
  await start();
  await click("Dateien");
  await screen.findByRole("button", { name: "Plan.docx" });
  const names = () =>
    screen.getAllByRole("button", { name: /Programm|Ordner/ }).map((one) => one.ariaLabel);
  expect(names()).toEqual([
    "Im Ordner zeigen: .docx",
    "In deinem Programm öffnen: Karte.GGB",
    "Im Ordner zeigen: ohne Endung",
    "In deinem Programm öffnen: Plan.docx",
    "Im Ordner zeigen: Skript.py",
  ]);
  // Whoever clicks twice wants it once, and nobody waits for the first file.
  clicks(button("In deinem Programm öffnen: Plan.docx"), 2);
  clicks(button("In deinem Programm öffnen: Karte.GGB"), 1);
  expect(called("open_file").map(({ path }) => path)).toEqual([PLAN, `${ROOT}/Karte.GGB`]);
  await wait(1);
  expect(called("show_document")).toEqual([]);
  expect(screen.queryByRole("alert")).toBeNull();
  // The list of a search has the buttons as well.
  fireEvent.change(screen.getByRole("searchbox", { name: "Dateien suchen" }), {
    target: { value: "skript" },
  });
  expect(names()).toEqual(["Im Ordner zeigen: Skript.py"]);
  await click("Skript.py");
  const shownFile = within(await screen.findByRole("region", { name: "Skript.py" }));
  shownFile.getByRole("button", { name: "Im Ordner zeigen" });
});

test("a double click opens a file, and only a single one shows it", async () => {
  await start();
  await click("Dateien");
  const row = await screen.findByRole("button", { name: "Plan.docx" });
  const region = () => screen.queryByRole("region", { name: "Plan.docx" });
  fireEvent.click(row, { detail: 1 });
  await wait(0.2);
  expect(region()).toBeNull();
  fireEvent.click(row, { detail: 2 });
  expect(called("open_file")).toEqual([{ class: 7, path: PLAN }]);
  await wait(1);
  expect(region()).toBeNull();
  clicks(row, 1);
  await wait(0.35);
  expect(region()).not.toBeNull();
  expect(called("open_file").length).toBe(1);
  // The keyboard has no double click, so nothing waits.
  await click("Alle Dateien");
  expect(region()).toBeNull();
  fireEvent.click(row, { detail: 0 });
  expect(region()).not.toBeNull();
});

test("what follows a click at once is not covered by the document", async () => {
  gone = [{ ...file(`${ROOT}/weg.docx`), document: 3 }];
  await start();
  await click("Dateien");
  const row = await screen.findByRole("button", { name: "Plan.docx" });
  for (
    const name of [
      "In deinem Programm öffnen: Plan.docx",
      "Verlauf von weg.docx",
      /^Globus/,
      "Dateien schließen",
    ]
  ) {
    clicks(row, 1);
    clicks(button(name), 1);
    await wait(0.5);
    expect(called("show_document")).toEqual([]);
  }
  expect(panel()).toBeNull();
  // With the keys the teacher can leave the list without a click.
  await click("Dateien");
  clicks(await screen.findByRole("button", { name: "Plan.docx" }), 1);
  fireEvent.keyDown(document.body, { key: "Tab", ctrlKey: true });
  await vi.waitFor(() => expect(panel()).toBeNull());
  await wait(0.5);
  await openChat("Chat 4");
  await screen.findByRole("button", { name: "Plan.docx" });
  expect(called("show_document")).toEqual([]);
});

test("the list says why a file cannot be opened", async () => {
  refusals.open_file = { kind: "noProgram" };
  await start();
  await click("Dateien");
  await click("In deinem Programm öffnen: Plan.docx");
  const alert = await screen.findByRole("alert");
  expect(alert.textContent).toBe(explain({ kind: "noProgram" }));
  expect(alert.closest(".files-list")).not.toBeNull();
  // Another file that was slower and has opened does not take the message away.
  refusals = {};
  let open = (_: null) => {};
  opening = new Promise((resolve) => open = resolve);
  await click("In deinem Programm öffnen: Plan.docx");
  expect(screen.queryByRole("alert")).toBeNull();
  refusals.open_file = { kind: "noProgram" };
  await click("In deinem Programm öffnen: Plan.docx");
  await screen.findByRole("alert");
  open(null);
  await wait(0.1);
  screen.getByRole("alert");
  refusals = {};
  await click("In deinem Programm öffnen: Plan.docx");
  await wait(0.1);
  expect(screen.queryByRole("alert")).toBeNull();
});

test("a file that is no longer in the folder has only its history", async () => {
  gone = [{ ...file(`${ROOT}/weg.docx`), document: 3 }];
  await start();
  await click("Dateien");
  const section = await screen.findByRole("region", { name: "Nicht mehr im Ordner" });
  expect(within(section).getAllByRole("button").map((one) => one.ariaLabel))
    .toEqual(["Verlauf von weg.docx"]);
});

test("a file of the chat is known by the name that tidying gave it", () => {
  const plan = { answer: 1, copies: [], newFolders: [], unsure: [] };
  const items = [
    { kind: "opened", files: ["8b/a.docx"], added: [] },
    {
      kind: "planned",
      ...plan,
      moves: [{ from: "8b/a.docx", to: "8b/Neu/a.docx" }, { from: "8b/b", to: "8b/Neu/b" }],
    },
  ] as unknown as Item[];
  expect(filesOf(items)).toEqual(["8b/Neu/a.docx", "8b/a.docx"]);
});

test("a click in the chat opens the panel with the document", async () => {
  items.push({ kind: "saved", description: "Neu.", files: [PLAN], unchecked: [] });
  await start();
  await click("In deinem Programm öffnen: Plan.docx");
  expect(called("open_file")).toEqual([{ class: 7, path: PLAN }]);
  expect(panel()).toBeNull();
  await click("Plan.docx");
  await pagesOfPlan();
  expect(called("show_document")).toEqual([{ class: 7, path: PLAN }]);
  // It belongs to the tab of this chat, and it is there again when the teacher comes back.
  await openChat("Chat 5");
  await vi.waitFor(() => expect(screen.queryByRole("region", { name: "Plan.docx" })).toBeNull());
  expect(panel()).not.toBeNull();
  await openChat("Chat 4");
  await pagesOfPlan();
  await click("10c Mathe");
  await vi.waitFor(() => expect(called("list_files").at(-1)).toEqual({ class: 2 }));
  expect(screen.queryByRole("region", { name: "Plan.docx" })).toBeNull();
  expect(called("leave_document").length).toBe(2);
});

test("two tabs can be at different places of the same document", async () => {
  // Each page is 500 high.
  vi.spyOn(HTMLElement.prototype, "offsetTop", "get").mockImplementation(
    function (this: HTMLElement) {
      return (Number(this.dataset.page ?? 1) - 1) * 500;
    },
  );
  vi.spyOn(HTMLElement.prototype, "offsetHeight", "get").mockReturnValue(500);
  items.push({ kind: "saved", description: "Neu.", files: [PLAN], unchecked: [] });
  const width = async () => within(await pagesOfPlan()).getByRole("list").style.width;
  await start();
  await click("Plan.docx");
  const box = await pagesOfPlan();
  box.scrollTop = 1250;
  fireEvent.scroll(box);
  await screen.findByText("Seite 3 von 100");
  await click("Größer");
  await openChat("Chat 5");
  await vi.waitFor(() => expect(rows()).toContain("Plan.docx"));
  fireEvent.click(within(panel()!).getAllByRole("button", { name: "Plan.docx" })[0]);
  expect((await pagesOfPlan()).scrollTop).toBe(0);
  screen.getByText("Seite 1 von 100");
  expect(await width()).toBe("100%");
  await openChat("Chat 4");
  await screen.findByText("Seite 3 von 100");
  expect((await pagesOfPlan()).scrollTop).toBe(1250);
  expect(await width()).toBe("150%");
});

test("a long document has a place for each page and pictures for the visible ones", async () => {
  await showPlan();
  const list = within(await pagesOfPlan()).getAllByRole("listitem");
  expect(list.length).toBe(100);
  expect(list[0].style.aspectRatio).toBe("595 / 842");
  expect(called("draw_pages")).toEqual([]);
  see(1, 2);
  await vi.waitFor(() => expect(pictures()).toEqual(["a1", "a2", "a3", "a4"]));
  expect(called("draw_pages")).toEqual([{ version: "a", first: 1, last: 4 }]);
  screen.getByText("Auf dieser Seite fehlt hier etwas.");
  // The visible pages come before those beside them, and never more than five at once.
  see(50, 56);
  await vi.waitFor(() => expect(pictures().length).toBe(11));
  expect(called("draw_pages").slice(1).map(({ first, last }) => [first, last]))
    .toEqual([[50, 54], [55, 58], [48, 49]]);
  // Those far away are dropped and drawn again when they are needed.
  expect(pictures()).not.toContain("a1");
  see(1, 1);
  await vi.waitFor(() => expect(pictures()).toContain("a1"));
});

test("asks for pages one call after the other", async () => {
  let answer = (_: Drawing) => {};
  draw = () => new Promise((resolve) => answer = resolve);
  await showPlan();
  await pagesOfPlan();
  see(1, 1);
  see(20, 20);
  see(40, 40);
  expect(called("draw_pages").length).toBe(1);
  await act(() => Promise.resolve(answer(drawn(1, 3))));
  await vi.waitFor(() => expect(called("draw_pages").length).toBe(2));
  expect(called("draw_pages")[1].first).toBe(40);
});

test("says which page cannot be shown, and shows the others", async () => {
  draw = (first, last) =>
    first <= 2 && last >= 2 ? { kind: "nothing", value: "damaged" } : drawn(first, last);
  await showPlan();
  await pagesOfPlan();
  see(1, 1);
  await screen.findByText("Seite 2 lässt sich hier nicht zeigen.");
  await vi.waitFor(() => expect(pictures()).toEqual(["a1", "a3"]));
  see(1, 2);
  expect(called("draw_pages").map(({ first, last }) => [first, last]))
    .toEqual([[1, 3], [1, 1], [2, 2], [3, 3], [4, 4]]);
});

test("says that a page is too large", async () => {
  draw = () => ({ kind: "nothing", value: "tooLarge" });
  await showPlan();
  await pagesOfPlan();
  see(1, 1);
  await screen.findByText("Seite 1 ist zu groß, um sie hier zu zeigen.");
});

test("a fault of the app is not tried again for each page", async () => {
  draw = () => ({ kind: "nothing", value: "appFault" });
  await showPlan();
  await pagesOfPlan();
  see(1, 1);
  await screen.findByText("Seite 1 lässt sich hier nicht zeigen.");
  see(1, 1);
  expect(called("draw_pages").length).toBe(1);
});

test("a changed document is shown again at the same page", async () => {
  await showPlan();
  const box = await pagesOfPlan();
  // Each page is 100 high.
  const list = within(box).getAllByRole("listitem");
  list.forEach((page, index) => {
    Object.defineProperty(page, "offsetTop", { value: index * 100 });
    Object.defineProperty(page, "offsetHeight", { value: 100 });
  });
  box.scrollTop = 650;
  fireEvent.scroll(box);
  screen.getByText("Seite 7 von 100");
  see(7, 7);
  await vi.waitFor(() => expect(pictures()).toContain("a7"));
  await wait(3);
  expect(called("show_document").length).toBe(1);

  // Somebody is still writing: the stamp is another one each time.
  shown = pages(90, "b");
  for (const next of ["1", "2", "3"]) {
    stamp = next;
    await wait(1);
  }
  expect(called("show_document").length).toBe(1);
  stamp = null;
  let answer = (_: Drawing) => {};
  draw = () => new Promise((resolve) => answer = resolve);
  await wait(1);
  expect(called("show_document").length).toBe(1);
  await wait(1);
  expect(called("show_document").length).toBe(2);
  await screen.findByText("Seite 7 von 90");
  see(7, 7);
  // The old page is there until the new one is drawn.
  await vi.waitFor(() => expect(called("draw_pages").at(-1)!.version).toBe("b"));
  const { first, last } = called("draw_pages").at(-1) as { first: number; last: number };
  expect(pictures()).toContain("a7");
  await act(() => Promise.resolve(answer(drawn(first, last))));
  await vi.waitFor(() => expect(pictures()).toContain("b7"));
  expect(pictures()).not.toContain("a7");
  expect(await pagesOfPlan()).toBe(box);
  expect(box.scrollTop).toBe(650);
});

test("nothing is asked about the file while it is read", async () => {
  await showPlan();
  await pagesOfPlan();
  let answer = (_: Document) => {};
  reading = () => new Promise((resolve) => answer = resolve);
  shown = pages(2, "b");
  await wait(3);
  const asked = called("file_stamp").length;
  expect(called("show_document").length).toBe(2);
  await wait(10);
  expect(called("show_document").length).toBe(2);
  expect(called("file_stamp").length).toBe(asked);
  await act(() => Promise.resolve(answer(pages(2, "b"))));
  await screen.findByText("Seite 1 von 2");
  await wait(2);
  expect(called("file_stamp").length).toBeGreaterThan(asked);
  expect(called("show_document").length).toBe(2);
});

test("a larger page stays where the teacher was", async () => {
  await showPlan();
  const box = await pagesOfPlan();
  let height = 100;
  within(box).getAllByRole("listitem").forEach((page, index) => {
    Object.defineProperty(page, "offsetTop", { get: () => index * height });
    Object.defineProperty(page, "offsetHeight", { get: () => height });
  });
  box.scrollTop = 650;
  fireEvent.scroll(box);
  expect(button("Kleiner").disabled).toBe(true);
  height = 150;
  await click("Größer");
  expect(box.scrollTop).toBe(975);
  // The edge of the panel was moved.
  height = 200;
  resize();
  expect(box.scrollTop).toBe(1300);
  await click("Größer");
  await click("Größer");
  expect(button("Größer").disabled).toBe(true);
});

test("a new version that cannot be shown is read only once", async () => {
  await showPlan();
  await pagesOfPlan();
  shown = { ...only({ kind: "nothing", value: "damaged" }), stamp: "b" };
  await wait(6);
  await screen.findByText(
    "Diese Datei lässt sich hier nicht zeigen. Vielleicht ist sie beschädigt.",
  );
  expect(called("show_document").length).toBe(2);
  // Repaired, it is there again.
  shown = pages(2, "c");
  await wait(3);
  expect(within(await pagesOfPlan()).getAllByRole("listitem").length).toBe(2);
});

test("says once that the file is gone or its drive is missing, and keeps the pages", async () => {
  const region = within(await showPlan());
  await pagesOfPlan();
  for (
    const problem of [
      { kind: "missing", files: [PLAN] },
      { kind: "folderUnreadable", files: [ROOT] },
    ] as Problem[]
  ) {
    vi.mocked(console.error).mockClear();
    stamp = problem;
    await wait(5);
    expect(region.getByRole("alert").textContent).toBe(explain(problem));
    expect(console.error).toHaveBeenCalledTimes(1);
    expect(region.getAllByRole("listitem").length).toBe(100);
  }
  stamp = null;
  await wait(2);
  expect(region.queryByRole("alert")).toBeNull();
  expect(called("show_document").length).toBe(1);
});

test("a file that a program kept for itself is read when the teacher comes back", async () => {
  const problem: Problem = { kind: "open", files: [PLAN] };
  shown = problem;
  stamp = "a";
  const region = within(await showPlan());
  await vi.waitFor(() => expect(region.getByRole("alert").textContent).toBe(explain(problem)));
  await wait(6);
  const before = called("show_document").length;
  await wait(6);
  expect(called("show_document").length).toBe(before);
  expect(region.queryByRole("alert")).not.toBeNull();
  shown = pages(3);
  fireEvent.focus(globalThis.window);
  await wait(2);
  await pagesOfPlan();
  expect(region.queryByRole("alert")).toBeNull();
});

test("shows a picture, and says when it is damaged", async () => {
  shown = only({ kind: "picture", value: "data:image/png;base64,AAAA" });
  await showPlan();
  const picture = await screen.findByRole<HTMLImageElement>("img", { name: "Plan.docx" });
  expect(picture.src).toBe("data:image/png;base64,AAAA");
  fireEvent.error(picture);
  await screen.findByText(/Vielleicht ist sie beschädigt/);
  expect(screen.queryByRole("img", { name: "Plan.docx" })).toBeNull();
  button("Öffnen");
});

test("says for every reason why a file cannot be shown, and offers its program", async () => {
  const texts = [];
  for (const reason of ["unknownKind", "locked", "damaged", "tooLarge", "appFault"] as const) {
    shown = only({ kind: "nothing", value: reason });
    const region = await showPlan();
    texts.push((await within(region).findByRole("status")).textContent);
    expect(screen.queryByRole("button", { name: "Größer" })).toBeNull();
    await click("Öffnen");
    expect(called("open_file").at(-1)).toEqual({ class: 7, path: PLAN });
    cleanup();
  }
  expect(new Set(texts).size).toBe(5);
});

/** Draws on a page that is shown in this size, between two points in shares of it. */
function drag(page: number, [fromX, fromY]: number[], [toX, toY]: number[], width = 400) {
  const target = document.querySelector<HTMLElement>(`[data-page="${page}"]`)!;
  const [left, top, height] = [30, 1000, width * 842 / 595];
  target.getBoundingClientRect = () => ({ left, top, width, height }) as DOMRect;
  const list = target.parentElement!;
  list.setPointerCapture = vi.fn();
  const send = (on: Element, type: string, x: number, y: number) =>
    fireEvent(
      on,
      new MouseEvent(type, {
        bubbles: true,
        cancelable: true,
        clientX: left + x * width,
        clientY: top + y * height,
      }),
    );
  send(target, "pointerdown", fromX, fromY);
  // The mouse is already somewhere else.
  send(list, "pointermove", toX, toY);
  return () => send(list, "pointerup", toX, toY);
}

const marks = () =>
  screen.queryAllByRole("list", { name: "Markierte Stellen" }).map((list) =>
    within(list).getAllByRole("listitem").map((one) => one.textContent)
  );
const frames = () =>
  [...document.querySelectorAll<HTMLElement>(".frame")].map((frame) => [
    frame.closest<HTMLElement>(".paper")?.dataset.page,
    frame.textContent,
    frame.style.left,
    frame.style.width,
  ]);
const field = () => screen.getByLabelText<HTMLTextAreaElement>("Nachricht");
const send = (text: string) => {
  fireEvent.change(field(), { target: { value: text } });
  fireEvent.click(button("Senden"));
};
const markOf = (page: number, area: number[], version = "a") => {
  const [left, top, width, height] = area;
  return { path: PLAN, version, page, area: { left, top, width, height } };
};

test("a frame on a page goes with the next message, whatever size the page has", async () => {
  await showPlan();
  await pagesOfPlan();
  // Without the button nothing is marked.
  drag(2, [0.1, 0.1], [0.5, 0.5])();
  expect(marks()).toEqual([]);
  await click("Stelle markieren");
  screen.getByText(/^Zieh mit der Maus einen Rahmen/);
  const end = drag(4, [0.5, 0.4], [0.2, 0.1]);
  expect(frames()).toEqual([["4", "", "20%", "30%"]]);
  end();
  screen.getByText(/^Schreib im Chat, was sich dort ändern soll/);
  // The same place on a page of half the size, and one that goes beyond the edge of its page.
  drag(5, [0.2, 0.1], [0.5, 0.4], 200)();
  drag(6, [0.9, 0.9], [3, 3])();
  expect(marks()).toEqual([[
    "1Seite 4 in „Plan.docx“",
    "2Seite 5 in „Plan.docx“",
    "3Seite 6 in „Plan.docx“",
  ]]);
  expect(frames().map(([page, number]) => [page, number]))
    .toEqual([["4", "1"], ["5", "2"], ["6", "3"]]);

  await click("Stelle 1 entfernen");
  expect(frames().map(([page, number]) => [page, number])).toEqual([["5", "1"], ["6", "2"]]);
  // It is not lost when the message cannot be sent.
  refusals = { send_message: { kind: "agentWorks" } };
  send("1 größer, 2 weg.");
  await screen.findByRole("alert");
  expect(marks()[0].length).toBe(2);
  refusals = {};
  fireEvent.click(button("Senden"));
  await vi.waitFor(() => expect(marks()).toEqual([]));
  expect(frames()).toEqual([]);
  expect(called("send_message").at(-1)).toMatchObject({
    text: "1 größer, 2 weg.",
    places: [markOf(5, [200, 100, 300, 300]), markOf(6, [900, 900, 100, 100])],
  });

  // It waited for the agent and could not go out.
  taken = {
    text: "1 größer.",
    choice: { model: "astra", effort: "balanced" },
    places: [markOf(5, [200, 100, 300, 300])],
    files: [],
    isReturned: true,
    problem: null,
  };
  tell({ kind: "next", value: taken });
  await vi.waitFor(() =>
    expect(frames().map(([page, number]) => [page, number])).toEqual([["5", "1"]])
  );
});

test("a click marks a small part of the page and the keyboard the whole one", async () => {
  await showPlan();
  const pages = await pagesOfPlan();
  await click("Stelle markieren");
  drag(1, [0.5, 0.02], [0.503, 0.02])();
  fireEvent.keyDown(pages, { key: "Enter" });
  // A frame that is given up, and then the end of marking.
  const end = drag(3, [0.1, 0.1], [0.5, 0.5]);
  fireEvent.keyDown(pages, { key: "Escape" });
  end();
  expect(button("Stelle markieren").getAttribute("aria-pressed")).toBe("true");
  fireEvent.keyDown(pages, { key: "Escape" });
  expect(button("Stelle markieren").getAttribute("aria-pressed")).toBe("false");
  fireEvent.keyDown(pages, { key: "Enter" });
  send("Hier.");
  await vi.waitFor(() =>
    expect(called("send_message").at(-1)?.places).toEqual([
      markOf(1, [450, 0, 103, 70]),
      markOf(1, [0, 0, 1000, 1000]),
    ])
  );
});

test("places wait for their chat, and only ten fit into a message", async () => {
  await showPlan();
  const pages = await pagesOfPlan();
  await click("Stelle markieren");
  fireEvent.keyDown(pages, { key: "Enter" });
  await openChat("Chat 5");
  await vi.waitFor(() => expect(marks()).toEqual([]));
  await openChat("Chat 4");
  await vi.waitFor(() => expect(marks()[0].length).toBe(1));
  await click("Stelle markieren");
  for (let press = 0; press < 12; press += 1) {
    fireEvent.keyDown(await pagesOfPlan(), { key: "Enter" });
  }
  expect(marks()[0].length).toBe(10);
  screen.getByText("Mehr Stellen passen nicht in eine Nachricht.");
  await click("Stelle 10 entfernen");
  fireEvent.keyDown(await pagesOfPlan(), { key: "Enter" });
  expect(marks()[0].length).toBe(10);
});

test("a new chat begins with a marked place", async () => {
  settings = { ...SETTINGS, files: { open: true, width: 440 } };
  render(<App />);
  await click("8b Geografie");
  await click("Plan.docx");
  await click("Stelle markieren");
  fireEvent.keyDown(await pagesOfPlan(), { key: "Enter" });
  send("Mach diese Seite kürzer.");
  await vi.waitFor(() =>
    expect(called("begin_chat").at(-1)?.places).toEqual([markOf(1, [0, 0, 1000, 1000])])
  );
  await screen.findByText("Plane eine Stunde.");
  expect(marks()).toEqual([]);
});

test("marked places keep a new chat, until it gets another class", async () => {
  settings = { ...SETTINGS, files: { open: true, width: 440 } };
  render(<App />);
  await click("Neuer Chat in neuem Tab");
  const choose = async (name: string) => {
    fireEvent.click(await screen.findByRole("combobox"));
    fireEvent.click(screen.getByRole("option", { name }));
  };
  await choose("8b Geografie");
  await click("Plan.docx");
  await click("Stelle markieren");
  fireEvent.keyDown(await pagesOfPlan(), { key: "Enter" });
  expect(marks()[0].length).toBe(1);
  await click("10c Mathe");
  expect(marks()).toEqual([]);
  fireEvent.click(screen.getByRole("tab", { name: "Neuer Chat, 8b Geografie" }));
  expect(marks()[0].length).toBe(1);
  // They belong to files of the class.
  await choose("10c Mathe");
  await choose("8b Geografie");
  expect(marks()).toEqual([]);
});

test("a newer version does not show the frame of an older one", async () => {
  await showPlan();
  await click("Stelle markieren");
  fireEvent.keyDown(await pagesOfPlan(), { key: "Enter" });
  expect(frames().length).toBe(1);
  shown = pages(100, "b");
  await wait(3);
  expect(frames()).toEqual([]);
  // The agent learns from the version that the page may have changed.
  send("Hier.");
  await vi.waitFor(() => expect(called("send_message").at(-1)?.places).toHaveLength(1));
  expect(called("send_message").at(-1)?.places).toMatchObject([{ version: "a" }]);
});

test("a message shows its places, and a click goes to the page", async () => {
  const places = [markOf(40, [0, 0, 100, 100]), markOf(2, [0, 0, 100, 100])];
  items = [{ kind: "teacher", origin: null, text: "Plane eine Stunde.", places, files: [] }];
  const scrolled = vi.spyOn(HTMLElement.prototype, "offsetTop", "get").mockImplementation(
    function (this: HTMLElement) {
      return Number(this.dataset.page ?? 0) * 500;
    },
  );
  await start();
  await click("Seite 40 in „Plan.docx“");
  const pages = await pagesOfPlan();
  expect(pages.scrollTop).toBe(40 * 500);
  await click("Seite 2 in „Plan.docx“");
  expect(pages.scrollTop).toBe(2 * 500);
  scrolled.mockRestore();
});

const CHANGE: FileChange = {
  answer: 12,
  description: "Aufgabe 2 gekürzt.",
  at: 1_766_000_000,
  renamedFrom: null,
  isOutdated: false,
};
const LAST: LastChange = { answer: 12, description: "Aufgabe 2 gekürzt.", at: 1_766_000_000 };
const side = (page: number) => ({ page, size: A4 });
const DIFFERENT: Comparison = {
  kind: "pages",
  value: {
    before: "alt",
    after: "a",
    differences: [
      { before: side(2), after: side(2), area: { left: 100, top: 200, width: 300, height: 50 } },
      { before: side(3), after: null, area: null },
      { before: null, after: side(7), area: null },
      { before: side(7), after: side(8), area: null },
    ],
    uncertain: [],
  },
};

/** jsdom has no layout, so this says that all pages of the comparison are visible. */
let seePages: () => void;

/** Shows what the agent has changed in the plan. */
async function compare(change: Partial<FileChange> = {}, last: LastChange | null = LAST) {
  shown = { ...pages(9), change: { ...CHANGE, ...change } };
  lastChange = last;
  const Observer = globalThis.IntersectionObserver;
  vi.stubGlobal(
    "IntersectionObserver",
    class {
      all: Element[] = [];
      constructor(tell: (entries: object[]) => void) {
        const old = new Observer(tell as IntersectionObserverCallback);
        this.observe = (target) => {
          this.all.push(target);
          old.observe(target);
        };
        seePages = () =>
          act(() => tell(this.all.map((target) => ({ target, isIntersecting: true }))));
      }
      observe: (target: Element) => void;
      disconnect() {}
    },
  );
  await showPlan();
  await click("Was hat sich geändert?");
}

test("shows changed, added and removed pages before and after", async () => {
  compared = DIFFERENT;
  draw = (first, last, version) =>
    version === "alt" && first === 3 ? { kind: "nothing", value: "tooLarge" } : {
      kind: "pages",
      value: [{
        page: first,
        picture: `data:image/jpeg;base64,${version}${last}`,
        incomplete: false,
      }],
    };
  await compare();
  const region = await screen.findByRole("region", { name: "Vergleich von Plan.docx" });
  expect(called("compare_change")).toEqual([{ class: 7, path: PLAN, answer: 12 }]);
  expect(within(region).getAllByRole("heading").map((one) => one.textContent)).toEqual([
    "Seite 2 ist anders",
    "Seite 3 ist weg",
    "Seite 7 ist neu",
    "Seite 8 (vorher Seite 7) ist anders",
  ]);
  expect(within(region).getAllByRole("figure").map((one) => one.textContent))
    .toEqual(["Vorher", "Nachher", "Vorher", "Nachher", "Vorher", "Nachher"]);
  within(region).getByText("Alle anderen Seiten sind gleich geblieben.");
  // The same frame on both.
  expect(frames().map(([, , left, width]) => [left, width]))
    .toEqual([["10%", "30%"], ["10%", "30%"]]);
  await vi.waitFor(() => {
    seePages();
    expect(pictures()).toEqual(["alt2", "a2", "a7", "alt7", "a8"]);
  });
  within(region).getByText("Seite 3 ist zu groß, um sie hier zu zeigen.");

  // Marking needs the pages of the document again.
  await click("Stelle markieren");
  await pagesOfPlan();
  screen.getByText(/^Zieh mit der Maus einen Rahmen/);
});

test("undoes the change from the comparison and shows the file as it is then", async () => {
  compared = DIFFERENT;
  await compare({ isOutdated: true });
  screen.getByText("Danach wurde die Datei noch einmal geändert. Das siehst du hier nicht.");
  const change = screen.getByRole("region", { name: "Änderung des Agenten" });
  expect(change.textContent).toContain("Aufgabe 2 gekürzt.");
  // A program has the file open.
  refusals = { undo_change: { kind: "open", files: ["Plan.docx"] } };
  const undo = () => within(change).getByRole("button", { name: "Rückgängig machen" });
  await within(change).findByRole("button");
  fireEvent.click(undo());
  const problem = explain({ kind: "open", files: ["Plan.docx"] });
  await screen.findByText(problem);
  await screen.findByRole("region", { name: "Vergleich von Plan.docx" });

  refusals = {};
  shown = pages(3, "vorher");
  lastChange = null;
  const before = called("list_files").length;
  await vi.waitFor(() => expect((undo() as HTMLButtonElement).disabled).toBe(false));
  fireEvent.click(undo());
  await pagesOfPlan();
  await screen.findByText("Seite 1 von 3");
  expect(called("undo_change").at(-1)).toEqual({ class: 7, answer: 12 });
  expect(called("list_files").length).toBe(before + 1);
  expect(screen.queryByRole("button", { name: "Was hat sich geändert?" })).toBeNull();
  expect(screen.queryByText(problem)).toBeNull();
});

test("a file that also got another name is shown under its old one after undoing", async () => {
  compared = DIFFERENT;
  await compare({ renamedFrom: `${ROOT}/Entwurf.docx` });
  const change = screen.getByRole("region", { name: "Änderung des Agenten" });
  fireEvent.click(await within(change).findByRole("button", { name: "Rückgängig machen" }));
  await screen.findByRole("region", { name: "Entwurf.docx" });
  const path = `${ROOT}/Entwurf.docx`;
  await vi.waitFor(() => expect(called("show_document").at(-1)).toEqual({ class: 7, path }));
});

test("undoes nothing that would take back something else", async () => {
  compared = DIFFERENT;
  await compare({}, { ...LAST, answer: 13 });
  const change = screen.getByRole("region", { name: "Änderung des Agenten" });
  await within(change).findByText(/^Diese Änderung ist nicht die letzte\./);
  expect(within(change).queryByRole("button")).toBeNull();
});

test("says when there is nothing to compare", async () => {
  const same = { before: "alt", after: "a", differences: [], uncertain: [3, 5] };
  for (
    const [result, expected] of [
      [{ kind: "pages", value: same }, /kein Unterschied zu sehen.*Auf Seite 3 und 5 kann die App/],
      [{ kind: "nothing", value: "locked" }, /lassen sich nicht vergleichen. Diese Datei ist mit/],
      [{ kind: "historyUnavailable" }, new RegExp(explain({ kind: "historyUnavailable" }))],
    ] as [Comparison | Problem, RegExp][]
  ) {
    compared = result;
    await compare();
    await screen.findByText(expected);
    cleanup();
  }
});

const PDF = `${ROOT}/Plan.pdf`;
const savedPdf: PdfOfDocument = { kind: "saved", value: PDF };

test("saves the document as a PDF and says where it is", async () => {
  pdfs = [savedPdf];
  await showPlan();
  await pagesOfPlan();
  const [lists, reads] = [called("list_files").length, called("show_document").length];
  await click("Als PDF speichern");
  await screen.findByText(/^Neben dem Dokument liegt jetzt „Plan.pdf“/);
  expect(called("save_pdf")).toEqual([{ class: 7, path: PLAN, replaces: null }]);
  // The list has a new file, and there is something to undo.
  expect(called("list_files").length).toBe(lists + 1);
  await vi.waitFor(() => expect(called("show_document").length).toBe(reads + 1));
  expect(screen.queryByRole("dialog")).toBeNull();
});

test("offers to renew an old PDF and does nothing by itself", async () => {
  shown = { ...pages(2), hasOldPdf: true };
  pdfs = [savedPdf];
  await showPlan();
  await screen.findByText(/^Das PDF daneben zeigt noch eine frühere Fassung/);
  await wait(5);
  expect(called("save_pdf")).toEqual([]);
  shown = pages(2);
  await click("PDF erneuern");
  await vi.waitFor(() => expect(screen.queryByText(/^Das PDF daneben/)).toBeNull());
  expect(called("save_pdf").length).toBe(1);
});

test("asks before another PDF is replaced", async () => {
  const foreign = (version: string): PdfOfDocument => ({
    kind: "foreign",
    value: { path: PDF, version },
  });
  pdfs = [foreign("x"), foreign("y"), foreign("z"), savedPdf];
  await showPlan();
  await click("Als PDF speichern");
  const question = await screen.findByRole("dialog", { name: "Vorhandenes PDF ersetzen?" });
  expect(question.textContent).toContain("„Plan.pdf“");
  await click("Behalten");
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(called("save_pdf").length).toBe(1);

  await click("Als PDF speichern");
  await click("Ersetzen");
  // It was changed once more while the question was there.
  await vi.waitFor(() => expect(called("save_pdf").length).toBe(3));
  await click("Ersetzen");
  await screen.findByText(/^Neben dem Dokument liegt jetzt „Plan.pdf“/);
  expect(called("save_pdf").map(({ replaces }) => replaces)).toEqual([null, null, "y", "z"]);
  expect(screen.queryByRole("dialog")).toBeNull();
});

test("opens a PDF for printing and says where to go on", async () => {
  pdfs = [null, "locked"];
  await showPlan();
  await click("Zum Drucken öffnen");
  await screen.findByText(/^Das PDF öffnet sich in deinem PDF-Programm/);
  expect(called("open_to_print")).toEqual([{ class: 7, path: PLAN }]);
  await click("Zum Drucken öffnen");
  await screen.findByText(/^Diese Datei ist mit einem Passwort geschützt/);
  expect(screen.queryByText(/^Das PDF öffnet sich/)).toBeNull();
  refusals = { open_to_print: { kind: "noProgram" } };
  await vi.waitFor(() => expect(button("Zum Drucken öffnen").disabled).toBe(false));
  await click("Zum Drucken öffnen");
  await screen.findByText(explain({ kind: "noProgram" }));
  expect(screen.queryByText(/^Das PDF öffnet sich/)).toBeNull();
});

test("a PDF can be printed but not saved as one", async () => {
  files = [PDF];
  await start();
  await click("Dateien");
  await click("Plan.pdf");
  await screen.findByRole("button", { name: "Zum Drucken öffnen" });
  expect(screen.queryByRole("button", { name: "Als PDF speichern" })).toBeNull();
});

test("says why no PDF was saved", async () => {
  const open: Problem = { kind: "open", files: ["Plan.pdf"] };
  const large: Problem = { kind: "tooLarge", files: ["Plan.pdf"] };
  pdfs = [{ kind: "nothing", value: "tooLarge" }];
  await showPlan();
  await click("Als PDF speichern");
  await screen.findByText(/^Diese Datei ist zu groß/);
  for (const problem of [open, large]) {
    refusals = { save_pdf: problem };
    await vi.waitFor(() => expect(button("Als PDF speichern").disabled).toBe(false));
    await click("Als PDF speichern");
    await screen.findByText(explain(problem));
  }
  expect(explain(large)).toContain("256 MB");
});

test("shows no buttons for a PDF of something without pages", async () => {
  shown = only({ kind: "nothing", value: "damaged" });
  await showPlan();
  await screen.findByText(/^Diese Datei lässt sich hier nicht zeigen/);
  expect(screen.queryByRole("button", { name: /PDF|Drucken/ })).toBeNull();
});
