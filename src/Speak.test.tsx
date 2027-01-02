import type { Channel } from "@tauri-apps/api/core";
import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { App } from "./App.tsx";
import type { Dictation, DictationProblem, LoadProblem } from "./bindings.ts";
import { explainDictation, FAILED } from "./problems.ts";
import { insertAt } from "./useSpeech.ts";

const SIZE = 671_607_391;
const CLASS = {
  id: 7,
  name: "8b",
  kind: "class" as const,
  colour: "blue",
  folders: [{ name: "8b", location: "/home/ada/8b", shared: [] }],
};

let calls: [string, Record<string, unknown>][];
/** The model for speech is there. */
let isReady: boolean;
/** Why no recording begins. */
let refusal: DictationProblem | null;
/** The files of the model cannot be deleted. */
let isStuck: boolean;
/** What the window learns about the recording that began last. */
let tell: (step: Dictation) => void;
/** How much of the model is loaded, and how the loading ends. */
let loading: { tell: (bytes: number) => void; end: (problem?: LoadProblem) => Promise<void> };

beforeEach(() => {
  calls = [];
  isReady = true;
  refusal = null;
  isStuck = false;
  Element.prototype.scrollIntoView = () => Promise.resolve();
  mockIPC((command, input) => {
    const given = input as Record<string, unknown>;
    calls.push([command, given]);
    switch (command) {
      case "missing_folders":
        return [];
      case "list_classes":
        return [CLASS];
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
          noticed: ["chatGpt"],
          wording: "short",
          files: { open: false, width: 440 },
          silent: false,
          reading: { automatic: false, speed: 100 },
          tabs: [],
          openTab: null,
        };
      case "watch_chats": {
        const chat = { class: 7, at: 1, state: "finished", isNew: false };
        const chats = [4, 5].map((id) => ({ ...chat, id, name: `Chat ${id}` }));
        return (given.list as Channel<unknown>).onmessage(chats);
      }
      case "open_chat": {
        const choice = { model: "astra", effort: "balanced" };
        const items = [{ kind: "teacher", origin: null, text: "Hallo.", places: [], files: [] }];
        const value = { choice, items, live: null, pause: null, next: null };
        return (given.progress as Channel<unknown>).onmessage({ kind: "now", value });
      }
      case "speech_download":
        return { isReady: given.download === "voice" ? false : isReady, size: SIZE };
      case "load_speech_download":
        return new Promise((resolve, reject) => {
          loading = {
            tell: (bytes) => act(() => (given.loaded as Channel<number>).onmessage(bytes)),
            end: (problem) =>
              act(async () => {
                isReady = problem === undefined;
                await (problem ? reject(problem) : resolve(null));
              }),
          };
        });
      case "stop_loading_speech_download":
        void loading.end("stopped");
        return isStuck ? Promise.reject({ kind: "failed" }) : null;
      case "remove_speech_download":
        if (isStuck) return Promise.reject({ kind: "failed" });
        isReady = false;
        return null;
      case "begin_dictation":
        if (refusal) return Promise.reject(refusal);
        tell = (step) => act(() => (given.dictation as Channel<Dictation>).onmessage(step));
        return null;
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

const called = (command: string) => calls.filter(([name]) => name === command).length;
const input = () => screen.getByLabelText<HTMLTextAreaElement>("Nachricht");
const button = (name: string) => screen.getByRole<HTMLButtonElement>("button", { name });
/** And waits for what the app answers. */
const press = (element: HTMLElement) =>
  act(async () => {
    fireEvent.click(element);
    await Promise.resolve();
  });
const click = (name: string) => press(button(name));
const write = (value: string) => fireEvent.change(input(), { target: { value } });

const SPEAK = "Sprechen statt tippen";
const END = "Aufnahme beenden";
const LOUD: Dictation = { kind: "loudness", content: 40 };
const ended = (text: string, problem: DictationProblem | null = null): Dictation => ({
  kind: "ended",
  content: { text, problem },
});

async function start() {
  render(<App />);
  await vi.waitFor(() => input());
}

async function speak() {
  await click(SPEAK);
  tell(LOUD);
}

async function openChat(name: string) {
  const latest = within(await screen.findByRole("region", { name: "Letzte Chats" }));
  await press(await latest.findByRole("button", { name: new RegExp(`^${name}`) }));
  await screen.findByText("Hallo.");
}

test("what was said appears at the cursor and is not sent", async () => {
  await start();
  write("Für die 8b morgen.");
  await speak();
  input().setSelectionRange(10, 10);
  expect(screen.getByRole("status").textContent).toMatch(/^Sprich jetzt/);
  await click(END);
  expect(called("end_dictation")).toBe(1);
  tell({ kind: "writing" });
  expect(screen.getByRole("status").textContent).toBe("Dein Text wird aufgeschrieben …");
  tell(ended("bitte ein Quiz"));
  expect(input().value).toBe("Für die 8b bitte ein Quiz morgen.");
  await vi.waitFor(() => expect(input().selectionStart).toBe("Für die 8b bitte ein Quiz".length));
  expect(screen.queryByRole("status")).toBeNull();
  expect(called("begin_chat")).toBe(0);

  write(`${input().value} Danke.`);
  await click("Senden");
  expect(calls.find(([name]) => name === "begin_chat")?.[1].text).toBe(
    "Für die 8b bitte ein Quiz morgen. Danke.",
  );
});

test("Enter ends a recording, and nothing is sent before its text is there", async () => {
  await start();
  write("Hallo");
  await click(SPEAK);
  // The microphone is not open yet.
  expect(button("Senden").disabled).toBe(true);
  tell(LOUD);
  fireEvent.keyDown(input(), { key: "Enter" });
  expect(called("end_dictation")).toBe(1);
  tell({ kind: "writing" });
  fireEvent.keyDown(input(), { key: "Enter" });
  expect(called("end_dictation")).toBe(1);
  expect(button("Senden").disabled).toBe(true);
  tell(ended("zusammen"));
  expect(called("begin_chat")).toBe(0);
  expect(button("Senden").disabled).toBe(false);
});

test("the recording shows its time and how loud it is", async () => {
  await start();
  vi.useFakeTimers();
  await speak();
  act(() => void vi.advanceTimersByTime(65_000));
  expect(screen.getByRole("timer").textContent).toBe("1:05");
  tell({ kind: "loudness", content: 90 });
  expect(button(END).parentElement!.style.getPropertyValue("--loudness")).toBe("90");
});

test("whoever goes on to another chat finds the text in the first one", async () => {
  await start();
  await openChat("Chat 4");
  write("Zuerst:");
  await speak();
  await openChat("Chat 5");
  expect(called("end_dictation")).toBe(1);
  // There is one microphone, and the text before must not get lost.
  tell({ kind: "writing" });
  expect(button(SPEAK).getAttribute("aria-disabled")).toBe("true");
  await click(SPEAK);
  expect(called("begin_dictation")).toBe(1);
  tell(ended("ein Quiz", "incomplete"));
  expect(input().value).toBe("");
  expect(screen.queryByRole("alert")).toBeNull();
  expect(button(SPEAK).getAttribute("aria-disabled")).toBeNull();
  await openChat("Chat 4");
  expect(input().value).toBe("Zuerst: ein Quiz");
  expect(screen.getByRole("alert").textContent).toContain("ließ sich nicht aufschreiben");
});

test("whoever comes back before the text is there gets it at once", async () => {
  await start();
  await openChat("Chat 4");
  await speak();
  await openChat("Chat 5");
  tell({ kind: "writing" });
  await openChat("Chat 4");
  expect(screen.getByRole("status").textContent).toBe("Dein Text wird aufgeschrieben …");
  tell(ended("ein Quiz"));
  expect(input().value).toBe("ein Quiz");
});

test("says what did not work, keeps what was said and forgets it with the next recording", async () => {
  await start();
  await speak();
  tell({ kind: "writing" });
  tell(ended("Bis hierher", "microphoneLost"));
  expect(input().value).toBe("Bis hierher");
  expect(screen.getByRole("alert").textContent).toContain("Der Text geht bis zu dieser Stelle.");
  refusal = "noMicrophone";
  await click(SPEAK);
  expect(screen.getByRole("alert").textContent).toContain("Die App findet kein Mikrofon.");
  refusal = null;
  await click(SPEAK);
  expect(screen.queryByRole("alert")).toBeNull();
  expect(input().value).toBe("Bis hierher");
});

test.each([
  ["Mozilla/5.0 (Windows NT 10.0; Win64; x64)", "Desktop-Apps"],
  ["Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7)", "Systemeinstellungen"],
  ["Mozilla/5.0 (X11; Linux x86_64)", "Einstellungen deines Computers"],
])("a refused microphone is explained for the system: %s", (userAgent, expected) => {
  vi.stubGlobal("navigator", { userAgent });
  const text = explainDictation("notAllowed");
  expect(text).toMatch(/^Die App darf dein Mikrofon nicht benutzen\. /);
  expect(text).toContain(expected);
});

test("offers the download with its size, shows how far it is and is ready then", async () => {
  isReady = false;
  refusal = "noModel";
  await start();
  await click(SPEAK);
  const offer = screen.getByRole("region", { name: "Spracheingabe" });
  expect(offer.textContent).toContain("einmal 672 MB aus dem Internet");
  expect(offer.textContent).toContain("wird nicht verschickt und nicht gespeichert");
  expect(called("load_speech_download")).toBe(0);
  await click("Spracherkennung laden");
  loading.tell(120_000_000);
  expect(offer.textContent).toContain("120 von 672 MB");
  expect(screen.getByRole("progressbar").getAttribute("value")).toBe("120000000");
  await loading.end();
  expect(offer.textContent).toContain("Klicke auf das Mikrofon und sprich.");
  refusal = null;
  await speak();
  expect(screen.queryByRole("region", { name: "Spracheingabe" })).toBeNull();
  expect(screen.getByRole("timer")).toBeTruthy();
});

test("a download can be stopped, and after a lost connection it goes on", async () => {
  isReady = false;
  refusal = "noModel";
  await start();
  await click(SPEAK);
  await click("Spracherkennung laden");
  await click("Abbrechen");
  expect(called("stop_loading_speech_download")).toBe(1);
  expect(screen.queryByRole("alert")).toBeNull();
  await click("Spracherkennung laden");
  await loading.end("unreachable");
  expect(screen.getByRole("alert").textContent).toContain(
    "Was schon geladen ist, bleibt erhalten.",
  );
  await click("Noch einmal versuchen");
  expect(screen.queryByRole("alert")).toBeNull();
  await loading.end();
  await click("Schließen");
  expect(screen.queryByRole("region", { name: "Spracheingabe" })).toBeNull();
});

test("the settings show the download that runs, and delete the model", async () => {
  isReady = false;
  refusal = "noModel";
  await start();
  await click(SPEAK);
  await click("Spracherkennung laden");
  loading.tell(300_000_000);
  await click("Einstellungen");
  await click("Sprechen und Vorlesen");
  const section = screen.getByRole("region", { name: "Sprechen und Vorlesen" });
  expect(section.textContent).toContain("300 von 672 MB");
  await loading.end();
  expect(section.textContent).toContain("belegt 672 MB");
  await click("Spracherkennung löschen");
  expect(called("remove_speech_download")).toBe(1);
  expect(button("Spracherkennung laden")).toBeTruthy();
});

test("says when the model cannot be deleted", async () => {
  isStuck = true;
  await start();
  await click("Einstellungen");
  await click("Sprechen und Vorlesen");
  await click("Spracherkennung löschen");
  expect(screen.getByRole("alert").textContent).toBe(FAILED);
  expect(button("Spracherkennung löschen")).toBeTruthy();
  cleanup();

  isReady = false;
  await start();
  await click("Einstellungen");
  await click("Sprechen und Vorlesen");
  await click("Spracherkennung laden");
  await click("Abbrechen");
  await vi.waitFor(() => expect(screen.getByRole("alert").textContent).toBe(FAILED));
});

test("the model is not deleted while a text is being written down", async () => {
  await start();
  await speak();
  await click("Einstellungen");
  await click("Sprechen und Vorlesen");
  tell({ kind: "writing" });
  expect(button("Spracherkennung löschen").disabled).toBe(true);
  tell(ended("ein Quiz"));
  expect(button("Spracherkennung löschen").disabled).toBe(false);
});

test("a page that is loaded again closes a microphone that was forgotten", async () => {
  await start();
  expect(called("discard_dictation")).toBe(1);
});

test("a text gets the spaces that it needs", () => {
  expect(insertAt("", "Hallo")).toEqual({ draft: "Hallo", cursor: 5 });
  expect(insertAt("Ein Quiz.", "Danke.").draft).toBe("Ein Quiz. Danke.");
  expect(insertAt("Ein  bitte", "Quiz", 4, 4)).toEqual({ draft: "Ein Quiz bitte", cursor: 8 });
  expect(insertAt("Ein, bitte", "Quiz", 3).draft).toBe("Ein Quiz, bitte");
  expect(insertAt("Ein Test bitte", "Quiz", 4, 8).draft).toBe("Ein Quiz bitte");
});
