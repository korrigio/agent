import type { Channel } from "@tauri-apps/api/core";
import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { App } from "./App.tsx";
import type {
  ChatEntry_Serialize as ChatEntry,
  Class_Serialize as Class,
  Content,
  Document,
  Drawing,
  Item_Serialize as Item,
  ListedFile_Serialize as ListedFile,
  Listing_Serialize as Listing,
  Problem,
  Progress_Serialize as Progress,
  Settings_Serialize as Settings,
} from "./bindings.ts";
import { filesOf } from "./FilesPanel.tsx";
import { explain } from "./problems.ts";

const ROOT = "Unterricht 8b";
const geography: Class = {
  id: 7,
  name: "8b Geografie",
  folders: [{ name: ROOT, location: "/home/ada/Unterricht 8b" }],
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
};
const PLAN = `${ROOT}/Plan.docx`;
const A4: [number, number] = [595, 842];

let calls: [string, Record<string, unknown>][];
let files: string[];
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
let draw: (first: number, last: number) => Drawing | null | Promise<Drawing>;

const pages = (count: number, version = "a"): Document => ({
  stamp: version,
  content: { kind: "pages", value: { version, sizes: Array.from({ length: count }, () => A4) } },
});
const only = (content: Content): Document => ({ stamp: "a", content });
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
  typeof value === "object" && value !== null && "kind" in value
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
  settings = SETTINGS;
  items = [{ kind: "teacher", text: "Plane eine Stunde." }];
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
    switch (command) {
      case "list_classes":
        return [geography, maths];
      case "ai_accounts":
        return {
          chatGpt: { state: "connected", email: null, free: false },
          gemini: { state: "notConnected" },
        };
      case "read_settings":
        return orFail(settings);
      case "watch_chats":
        return (given.list as Channel<ChatEntry[]>).onmessage(chats);
      case "open_chat": {
        tell = (step) => (given.progress as Channel<Progress>).onmessage(step);
        const choice = { model: "astra", effort: "balanced" } as const;
        return tell({ kind: "now", value: { choice, items, live: null, pause: null } });
      }
      case "list_files": {
        const known = given.class === 7 ? geography : maths;
        const rest = { truncated: false, unreadable: false, missing: [], gone: [] };
        return { ...known, ...rest, files: files.map(file), last_change: null } satisfies Listing;
      }
      case "show_document":
        return reading?.() ?? orFail(shown);
      case "file_stamp":
        return orFail(stamp ?? ("stamp" in shown ? shown.stamp : shown));
      case "draw_pages":
        return draw(given.first as number, given.last as number);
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
  await click(new RegExp(`^${name}`));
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
    const stored = called("write_settings").map(({ settings }) => (settings as Settings).files);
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
  expect(called("write_settings")).toEqual([]);
  fireEvent(edge, new MouseEvent("lostpointercapture", { bubbles: true }));
  await vi.waitFor(() => expect(called("write_settings").length).toBe(1));
  expect((called("write_settings")[0].settings as Settings).files).toEqual({
    open: true,
    width: 640,
  });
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
  await click(/^Chat 5/);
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
    { kind: "opened", files: [PLAN, ...range(1, 6).map((one) => `${ROOT}/Neu/${one}.docx`)] },
    { kind: "lookedAt", file: `${ROOT}/noch nicht da.docx` },
    { kind: "saved", description: "Neu.", files: [`${ROOT}/weg.docx`, PLAN], unchecked: [] },
  ];
  render(<App />);
  await click("8b Geografie");
  await click(/^Chat 4/);
  await click("Dateien");
  const used = await screen.findByRole("region", { name: "In diesem Chat" });
  const names = () => within(used).getAllByRole("listitem").map((one) => one.textContent);
  expect(names()).toEqual(["Plan.docx", ...[6, 5, 4, 3].map((one) => `${one}.docxNeu`)]);
  await click("Weitere 2 anzeigen");
  expect(names().length).toBe(7);
  // The next step of the agent brings the next file.
  act(() => tell({ kind: "item", value: { kind: "opened", files: [`${ROOT}/Neu/7.docx`] } }));
  expect(names()[0]).toBe("7.docxNeu");
  // Another chat has its own.
  items = [{ kind: "teacher", text: "Etwas anderes." }];
  await click(/^Chat 5/);
  await screen.findByText("Etwas anderes.");
  expect(screen.queryByRole("region", { name: "In diesem Chat" })).toBeNull();
});

test("a file of the chat is known by the name that tidying gave it", () => {
  const plan = { answer: 1, copies: [], newFolders: [], unsure: [] };
  const items = [
    { kind: "opened", files: ["8b/a.docx"] },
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
  await click("Plan.docx");
  await pagesOfPlan();
  expect(called("show_document")).toEqual([{ class: 7, path: PLAN }]);
  // It stays while the teacher goes to another chat of the class, but not in another class.
  await click(/^Chat 5/);
  await pagesOfPlan();
  await click("10c Mathe");
  await vi.waitFor(() => expect(called("list_files").at(-1)).toEqual({ class: 2 }));
  expect(screen.queryByRole("region", { name: "Plan.docx" })).toBeNull();
  expect(called("leave_document").length).toBe(1);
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
  shown = { stamp: "b", content: { kind: "nothing", value: "damaged" } };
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
