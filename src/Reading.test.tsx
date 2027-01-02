import type { Channel } from "@tauri-apps/api/core";
import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { App } from "./App.tsx";
import type {
  Dictation,
  Item_Serialize as Item,
  LoadProblem,
  Progress_Serialize as Progress,
  Reading_Serialize as Step,
  ReadingProblem,
} from "./bindings.ts";
import { agent } from "./testChat.ts";

let calls: [string, Record<string, unknown>][];
/** The voice is there. */
let isReady: boolean;
let isAutomatic: boolean;
let refusal: ReadingProblem | null;
let tell: (step: Step) => void;
let progress: (step: Progress) => void;
/** The app takes so long for this command. */
let slow: { command: string; until: Promise<unknown> } | null;
let dictate: (step: Dictation) => void;
let endLoading: (problem?: LoadProblem) => Promise<void>;

const ANSWER = "## Einstieg\n\nEine Karte. Ein Atlas.\n\nDas Ende.";
const ITEMS: Item[] = [
  { kind: "teacher", origin: null, text: "Hallo.", places: [], files: [] },
  agent(ANSWER),
];
const now = (items: Item[], live: { text: string; waiting: null } | null = null): Progress => ({
  kind: "now",
  value: { choice: { model: "astra", effort: "balanced" }, items, live, pause: null, next: null },
});

beforeEach(() => {
  calls = [];
  Element.prototype.scrollIntoView = () => Promise.resolve();
  isReady = true;
  isAutomatic = false;
  refusal = null;
  slow = null;
  mockIPC(async (command, input) => {
    const given = (input ?? {}) as Record<string, unknown>;
    calls.push([command, given]);
    if (slow?.command === command) await slow.until;
    switch (command) {
      case "speech_download":
        return { isReady: given.download === "voice" ? isReady : true, size: 114_000_000 };
      case "load_speech_download":
        return new Promise((resolve, reject) => {
          endLoading = (problem) =>
            act(async () => {
              isReady = problem === undefined;
              await (problem ? reject(problem) : resolve(null));
            });
        });
      case "read_aloud":
        if (refusal) return Promise.reject(refusal);
        tell = (step) => act(() => (given.reading as Channel<Step>).onmessage(step));
        return null;
      default:
        return answers[command]?.(given) ?? null;
    }
  });
  vi.spyOn(console, "error").mockImplementation(() => {});
});

afterEach(async () => {
  cleanup();
  // The reading is still ended then.
  await settle();
  clearMocks();
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

/** What the app needs to show two chats. */
const answers: Record<string, (given: Record<string, unknown>) => unknown> = {
  missing_folders: () => [],
  list_classes: () => [{ id: 7, name: "8b", kind: "class" as const, colour: "blue", folders: [] }],
  ai_accounts: () => ({
    chatGpt: { state: "connected", email: null, free: false },
    gemini: { state: "notConnected" },
    grok: { state: "notConnected" },
    own: { state: "notConnected" },
    ownModel: null,
  }),
  read_settings: () => ({
    introduced: true,
    newChats: null,
    noticed: ["chatGpt", "gemini"],
    wording: "short",
    files: { open: false, width: 440 },
    silent: false,
    reading: { automatic: isAutomatic, speed: 100 },
    state: null,
    calendarSpan: null,
    tabs: [],
    openTab: null,
    barHidden: false,
    tabsExplained: true,
  }),
  watch_chats: (given) => {
    const chat = { class: 7, at: 1, state: "finished", isNew: false };
    const chats = [4, 5].map((id) => ({ ...chat, id, name: `Chat ${id}` }));
    return (given.list as Channel<unknown>).onmessage(chats);
  },
  open_chat: (given) => {
    progress = (step) => act(() => (given.progress as Channel<Progress>).onmessage(step));
    return (given.progress as Channel<Progress>).onmessage(now(ITEMS));
  },
  begin_dictation: (given) => {
    dictate = (step) => act(() => (given.dictation as Channel<Dictation>).onmessage(step));
    return null;
  },
  window_shape: () => ({ maximized: false, fullscreen: false }),
};

const called = (command: string) => calls.filter(([name]) => name === command);
const changes = () => called("change_reading").map(([, { change }]) => change);
const button = (name: string) => screen.getByRole<HTMLButtonElement>("button", { name });
const has = (name: string) => screen.queryByRole("button", { name }) !== null;
/** And waits for what the app answers. */
const settle = () => act(async () => await new Promise((resolve) => setTimeout(resolve)));
const click = async (element: HTMLElement) => {
  fireEvent.click(element);
  await settle();
};

async function openChat(name: string) {
  const latest = within(await screen.findByRole("region", { name: "Letzte Chats" }));
  await click(await latest.findByRole("button", { name: new RegExp(`^${name}`) }));
  await screen.findByText("Hallo.");
}

async function start() {
  render(<App />);
  await openChat("Chat 4");
}

const READ = "Antwort vorlesen";
async function read() {
  await start();
  await click(button(READ));
  tell({ kind: "sentence", content: 0 });
}

test("reads the sentences of the answer, with a pause, the next paragraph and another speed", async () => {
  await read();
  const [[, { sentences, speed }]] = called("read_aloud") as [[string, Record<string, unknown>]];
  expect((sentences as { text: string; paragraph: number }[]).map(({ text, paragraph }) => [
    paragraph,
    text,
  ])).toEqual([[0, "Einstieg."], [0, "Eine Karte."], [0, "Ein Atlas."], [1, "Das Ende."]]);
  expect(Object.keys((sentences as object[])[0]!)).toEqual(["text", "pause", "paragraph"]);
  expect(speed).toBe(100);

  const bar = within(screen.getByRole("group", { name: "Vorlesen" }));
  await click(bar.getByRole("button", { name: "Pause" }));
  await click(bar.getByRole("button", { name: "Weiter" }));
  await click(bar.getByRole("button", { name: "Nächster Absatz" }));
  await click(bar.getByRole("combobox", { name: /^Tempo/ }));
  await click(screen.getByRole("option", { name: "1,5×" }));
  expect(changes()).toEqual([
    { kind: "pause" },
    { kind: "goOn" },
    { kind: "nextParagraph" },
    { kind: "speed", content: 150 },
  ]);
  const [, stored] = called("write_settings").at(-1)!;
  expect(stored.settings).toMatchObject({ reading: { automatic: false, speed: 150 } });

  tell({ kind: "ended", content: null });
  expect(screen.queryByRole("group", { name: "Vorlesen" })).toBeNull();
  await click(button(READ));
  expect(called("read_aloud").at(-1)![1].speed).toBe(150);
});

test("marks the sentence that can be heard", async () => {
  const marks = new Map<string, { place: Range }>();
  vi.stubGlobal("CSS", { highlights: marks });
  vi.stubGlobal(
    "Highlight",
    class {
      constructor(readonly place: Range) {}
    },
  );
  await read();
  expect(marks.get("spoken")!.place.toString()).toBe("Einstieg");
  tell({ kind: "sentence", content: 2 });
  expect(marks.get("spoken")!.place.toString()).toBe("Ein Atlas.");
  tell({ kind: "ended", content: null });
  expect(marks.size).toBe(0);
});

test("the button, Escape, another tab and a new message end it", async () => {
  await read();
  const before = called("stop_reading").length;
  const ended = () => called("stop_reading").length - before;
  const isOver = () => expect(screen.queryByRole("group", { name: "Vorlesen" })).toBeNull();
  await click(screen.getAllByRole("button", { name: "Vorlesen beenden" })[0]!);
  expect(ended()).toBe(1);
  isOver();

  await click(button(READ));
  tell({ kind: "sentence", content: 0 });
  await click(screen.getByRole("combobox", { name: /^Tempo/ }));
  // This one only closes the list.
  fireEvent.keyDown(screen.getByRole("combobox", { name: /^Tempo/ }), { key: "Escape" });
  expect(ended()).toBe(1);
  fireEvent.keyDown(button("Pause"), { key: "Escape" });
  await settle();
  expect(ended()).toBe(2);
  expect(called("stop_chat")).toHaveLength(0);
  isOver();

  await click(button(READ));
  // What the reading before still tells does not count.
  const late = tell;
  await openChat("Chat 5");
  expect(ended()).toBe(3);
  await click(button(READ));
  late({ kind: "ended", content: null });
  expect(screen.getByRole("group", { name: "Vorlesen" })).toBeTruthy();

  fireEvent.change(screen.getByLabelText("Nachricht"), { target: { value: "Danke." } });
  await click(button("Senden"));
  expect(called("send_message")).toHaveLength(1);
  expect(ended()).toBe(4);
  isOver();
});

test("offers the voice, and reads as soon as it is loaded", async () => {
  isReady = false;
  await start();
  await click(button(READ));
  const offer = screen.getByRole("region", { name: "Vorlesen" });
  expect(offer.textContent).toContain("einmal 114 MB aus dem Internet");
  expect(called("read_aloud")).toHaveLength(0);
  await click(button("Stimme laden"));
  expect(called("load_speech_download").at(-1)![1].download).toBe("voice");
  await endLoading();
  await settle();
  expect(called("read_aloud")).toHaveLength(1);
  expect(screen.queryByRole("region", { name: "Vorlesen" })).toBeNull();
});

test("whoever does not want it any more hears nothing when the voice is loaded", async () => {
  isReady = false;
  await start();
  await click(button(READ));
  await click(button("Stimme laden"));
  await openChat("Chat 5");
  await endLoading();
  await settle();
  expect(called("read_aloud")).toHaveLength(0);
});

test("says what did not work", async () => {
  refusal = "failed";
  await start();
  await click(button(READ));
  expect(screen.getByRole("alert").textContent).toContain("ließ sich nicht vorlesen");
  refusal = null;
  await click(button(READ));
  expect(screen.queryByRole("alert")).toBeNull();
  tell({ kind: "ended", content: "noLoudspeaker" });
  expect(screen.getByRole("alert").textContent).toContain("keinen Lautsprecher");
  // Something else has deleted it.
  refusal = "noVoice";
  isReady = false;
  await click(button(READ));
  expect(screen.getByRole("region", { name: "Vorlesen" })).toBeTruthy();
});

test("an answer without a word says so", async () => {
  await start();
  progress(now([ITEMS[0]!, agent("🙂")]));
  await click(button(READ));
  expect(screen.getByRole("alert").textContent).toBe(
    "In dieser Antwort gibt es nichts zum Vorlesen.",
  );
  expect(called("read_aloud")).toHaveLength(0);
});

test.each([true, false])(
  "reads a new answer by itself only if it is wanted: %s",
  async (wanted) => {
    isAutomatic = wanted;
    await start();
    await settle();
    // One that was there already is not read.
    expect(called("read_aloud")).toHaveLength(0);
    progress(now(ITEMS, { text: "", waiting: null }));
    progress({ kind: "item", value: agent("Ich sehe nach.") });
    await settle();
    expect(called("read_aloud")).toHaveLength(0);
    progress({ kind: "item", value: agent("Fertig.") });
    progress(now([...ITEMS, agent("Ich sehe nach."), agent("Fertig.")]));
    await settle();
    expect(called("read_aloud").map(([, { sentences }]) => sentences)).toMatchObject(
      wanted ? [[{ text: "Fertig." }]] : [],
    );
  },
);

test("the settings load and delete the voice, and turn on the reading by itself", async () => {
  await start();
  await click(button("Einstellungen"));
  await click(button("Sprechen und Vorlesen"));
  const wanted = screen.getByRole<HTMLInputElement>("checkbox", { name: /von selbst vorlesen/ });
  expect(wanted.checked).toBe(false);
  await click(wanted);
  const [, stored] = called("write_settings").at(-1)!;
  expect(stored.settings).toMatchObject({ reading: { automatic: true, speed: 100 } });
  isReady = false;
  await click(button("Stimme löschen"));
  expect(called("remove_speech_download").at(-1)![1].download).toBe("voice");
  expect(screen.queryByRole("checkbox", { name: /von selbst vorlesen/ })).toBeNull();
  expect(has("Stimme laden")).toBe(true);
});

test("a stop waits for the begin before it, and a command that fails does not hold up the next one", async () => {
  await start();
  const stops = called("stop_reading").length;
  let go = () => {};
  slow = { command: "read_aloud", until: new Promise((_, reject) => go = () => reject("failed")) };
  await click(button(READ));
  await click(screen.getAllByRole("button", { name: "Vorlesen beenden" })[0]!);
  expect(called("stop_reading")).toHaveLength(stops);
  go();
  await settle();
  expect(called("stop_reading")).toHaveLength(stops + 1);
  expect(screen.queryByRole("alert")).toBeNull();
});

test("a recording ends the reading, and nothing is read while it runs", async () => {
  isAutomatic = true;
  await read();
  await click(button("Sprechen statt tippen"));
  expect(screen.queryByRole("group", { name: "Vorlesen" })).toBeNull();
  dictate({ kind: "loudness", content: 40 });
  expect(button(READ).getAttribute("aria-disabled")).toBe("true");
  await click(button(READ));
  progress(now(ITEMS, { text: "", waiting: null }));
  progress(now([...ITEMS, agent("Fertig.")]));
  await settle();
  expect(called("read_aloud")).toHaveLength(1);
});

test("a recording takes back the wish to hear an answer", async () => {
  isReady = false;
  await start();
  await click(button(READ));
  await click(button("Sprechen statt tippen"));
  expect(screen.queryByRole("region", { name: "Vorlesen" })).toBeNull();
});

test("an answer after which the agent could not go on is not read by itself", async () => {
  isAutomatic = true;
  await start();
  progress(now(ITEMS, { text: "", waiting: null }));
  const step = now([...ITEMS, agent("Ich sehe nach.")]);
  if (step.kind === "now") step.value.pause = { kind: "stopped" };
  progress(step);
  await settle();
  expect(called("read_aloud")).toHaveLength(0);
});
