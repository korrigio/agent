import type { Channel } from "@tauri-apps/api/core";
import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import { cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import type {
  Conversation_Serialize as Talk,
  Item_Serialize as Item,
  Pause,
  Progress_Serialize as Progress,
  Service,
} from "./bindings.ts";
import { Conversation } from "./Conversation.tsx";

const QUESTION: Item = { kind: "teacher", text: "Plane eine Stunde." };
const agent = (text: string, rest: Partial<Extract<Item, { kind: "agent" }>> = {}): Item => ({
  kind: "agent",
  text,
  sources: [],
  searchSuggestions: null,
  ...rest,
});
const saved: Item = {
  kind: "saved",
  description: "Blatt erstellt.",
  files: ["Globus/Blatt.docx"],
  unchecked: [],
};
const talk = (items: Item[], pause: Pause | null = null): Talk => ({
  service: "chatGpt",
  items,
  pause,
});

/** What the app does with a message: tells its steps, and ends with the chat or a problem. */
type Work = {
  tell: (step: Progress) => void;
  end: (talk: Talk) => void;
  fail: (problem: unknown) => void;
};

let calls: [string, Record<string, unknown>][];
let stored: Talk | null;
let work: Work;
/** Why a link does not open. */
let refusal: string | null;
const events = { onWorking: vi.fn(), onSaved: vi.fn(), onOpenFile: vi.fn() };

beforeEach(() => {
  calls = [];
  stored = null;
  refusal = null;
  mockIPC((command, input) => {
    calls.push([command, input as Record<string, unknown>]);
    if (command === "show_chat") return stored;
    if (command === "open_link" && refusal) return Promise.reject(refusal);
    if (command !== "send_message" && command !== "continue_chat") return null;
    const { progress } = input as { progress: Channel<Progress> };
    return new Promise((end, fail) =>
      work = { tell: (step) => progress.onmessage(step), end, fail }
    );
  });
  vi.spyOn(console, "error").mockImplementation(() => {});
});

afterEach(() => {
  cleanup();
  clearMocks();
  vi.restoreAllMocks();
  vi.clearAllMocks();
});

const called = (command: string) => calls.filter(([name]) => name === command);
const input = () => screen.getByLabelText<HTMLTextAreaElement>("Nachricht");
const button = (name: string) => screen.getByRole<HTMLButtonElement>("button", { name });
const log = () => screen.getByRole("log").textContent;
const alert = () => screen.queryByRole("alert")?.textContent;

async function show(connected: Service[] = ["chatGpt"], freeGemini = false) {
  render(
    <Conversation
      classId={3}
      connected={connected}
      freeGemini={freeGemini}
      accountsButton={(disabled) => <button type="button" disabled={disabled}>KI</button>}
      {...events}
    />,
  );
  // The chat is loaded.
  if (!stored) await vi.waitFor(() => expect(input().disabled).toBe(false));
}

async function write(text: string) {
  fireEvent.change(input(), { target: { value: text } });
  fireEvent.keyDown(input(), { key: "Enter" });
  await vi.waitFor(() => expect(screen.queryByRole("button", { name: "Anhalten" })).not.toBeNull());
}

test("an empty chat is open for everything that a teacher prepares", async () => {
  await show();
  expect(log()).toMatch(/Stunde, eine ganze Reihe, eine Prüfung oder nur ein Arbeitsblatt/);
  expect(log()).toMatch(/erst eine Idee besprechen, ganz ohne Dateien/);
  expect(log()).not.toMatch(/Präsentation|Folien/);
  // There are no kinds of tasks to choose from.
  expect(within(screen.getByRole("log")).queryAllByRole("button")).toEqual([]);
});

test("shows the steps while the agent works and then the answer", async () => {
  await show();
  await write(" Plane eine Stunde. ");
  expect(called("send_message")[0][1]).toMatchObject({
    class: 3,
    text: QUESTION.text,
    service: "chatGpt",
  });
  expect(input().value).toBe("");
  expect(events.onWorking).toHaveBeenLastCalledWith(true);
  expect(button("KI").disabled).toBe(true);

  work.tell({ kind: "item", value: QUESTION });
  await screen.findByText(QUESTION.text);
  expect(screen.getByRole("status").textContent).toBe("Der Agent arbeitet …");
  work.tell({ kind: "text", value: "Ich **seh" });
  work.tell({ kind: "text", value: "e** nach" });
  await vi.waitFor(() => expect(document.querySelector("strong")?.textContent).toBe("sehe"));
  work.tell({ kind: "textLost" });
  await vi.waitFor(() => expect(log()).not.toContain("nach"));
  work.tell({ kind: "waiting", value: "overloaded" });
  await vi.waitFor(() =>
    expect(screen.getByRole("status").textContent).toMatch(/antwortet gerade nicht/)
  );
  expect(events.onSaved).not.toHaveBeenCalled();
  work.tell({ kind: "item", value: saved });
  await screen.findByText(/Blatt erstellt. Gespeichert:/);
  expect(events.onSaved).toHaveBeenCalledOnce();
  // A new message can be prepared, but Enter does not send it yet.
  fireEvent.change(input(), { target: { value: "Und" } });
  fireEvent.keyDown(input(), { key: "Enter" });
  expect(called("send_message").length).toBe(1);

  work.end(talk([QUESTION, saved, agent("Fertig.")]));
  await screen.findByText("Fertig.");
  expect(screen.queryByRole("status")).toBeNull();
  expect(events.onWorking).toHaveBeenLastCalledWith(false);
  expect(input().value).toBe("Und");
  fireEvent.click(button("Blatt.docx"));
  expect(events.onOpenFile).toHaveBeenCalledWith("Globus/Blatt.docx");
});

test("stops, says why the agent paused, and goes on", async () => {
  await show();
  await write("Los.");
  fireEvent.click(button("Anhalten"));
  await vi.waitFor(() => expect(called("stop_agent").length).toBe(1));
  const pauses: [Pause, RegExp][] = [
    [{ kind: "stopped" }, /^Angehalten/],
    [{ kind: "interrupted" }, /war geschlossen/],
    [{ kind: "tooManySteps" }, /sehr lange/],
    [
      { kind: "ai", problem: "limitReached" },
      /Limit deines KI-Zugangs.*Der Chat und deine Dateien sind gespeichert/,
    ],
    [{ kind: "files", problem: { kind: "open", files: ["a.docx"] } }, /„a.docx“ ist noch/],
  ];
  for (const [index, [pause, text]] of pauses.entries()) {
    work.end(talk([QUESTION], pause));
    await vi.waitFor(() => expect(alert()).toMatch(text));
    fireEvent.click(button("Weiter"));
    await vi.waitFor(() => expect(called("continue_chat").length).toBe(index + 1));
    expect(alert()).toBeUndefined();
  }
});

test("says which plan the chat uses and where the rest of it can be seen", async () => {
  const plans: [Service, boolean, string, string][] = [
    ["chatGpt", false, "Dieser Chat nutzt dein ChatGPT-Abo.", "chatGptUsage"],
    // The other account has the free plan.
    ["chatGpt", true, "Dieser Chat nutzt dein ChatGPT-Abo.", "chatGptUsage"],
    ["gemini", false, "Dieser Chat nutzt dein Google-Konto mit Abrechnung.", "geminiUsage"],
    ["gemini", true, "Dieser Chat nutzt deinen kostenlosen Zugang bei Google.", "geminiUsage"],
  ];
  for (const [service, free, text, page] of plans) {
    calls = [];
    stored = { ...talk([QUESTION], { kind: "ai", problem: "limitReached" }), service };
    await show(["chatGpt", "gemini"], free);
    await screen.findByText(text);
    // The message about the limit offers the same page and does not say when it goes on.
    expect(alert()).toMatch(/Limit deines KI-Zugangs ist erreicht. Was noch übrig ist, siehst du/);
    expect(alert()).not.toMatch(/später|Uhr|Stunde/i);
    const buttons = screen.getAllByRole("button", { name: "Verbrauch ansehen" });
    expect(buttons.length).toBe(2);
    buttons.forEach((button) => fireEvent.click(button));
    expect(called("open_page").map(([, input]) => input)).toEqual([{ page }, { page }]);
    cleanup();
  }
  // Another problem has nothing to do with the usage.
  stored = talk([QUESTION], { kind: "ai", problem: "overloaded" });
  await show();
  await vi.waitFor(() => expect(alert()).toMatch(/überlastet/));
  expect(alert()).not.toContain("Verbrauch ansehen");
  cleanup();
  // The service of this chat is not connected any more.
  stored = talk([QUESTION], { kind: "stopped" });
  await show(["gemini"]);
  await screen.findByText(/Verbinde ChatGPT wieder/);
  expect(screen.queryByText(/Dieser Chat nutzt/)).toBeNull();
  expect(screen.queryByRole("button", { name: "Verbrauch ansehen" })).toBeNull();
});

test("every request names the class", async () => {
  stored = talk([QUESTION], { kind: "stopped" });
  await show();
  fireEvent.click(await screen.findByRole("button", { name: "Weiter" }));
  await vi.waitFor(() => expect(called("continue_chat").length).toBe(1));
  work.end(talk([QUESTION, agent("Fertig.")]));
  await screen.findByText("Fertig.");
  fireEvent.click(button("Neuer Chat"));
  await vi.waitFor(() => expect(called("new_chat").length).toBe(1));
  for (const command of ["show_chat", "continue_chat", "new_chat"]) {
    expect(called(command)[0][1]).toMatchObject({ class: 3 });
  }
});

test("gives the text back when it could not be sent", async () => {
  await show();
  await write("Los.");
  work.fail({ kind: "folderUnreadable", files: ["8b"] });
  await vi.waitFor(() => expect(alert()).toMatch(/Ordner lässt sich nicht öffnen: „8b“/));
  expect(input().value).toBe("Los.");
  // It was already part of the chat this time.
  fireEvent.keyDown(input(), { key: "Enter" });
  await vi.waitFor(() => expect(called("send_message").length).toBe(2));
  work.tell({ kind: "item", value: QUESTION });
  stored = talk([QUESTION], { kind: "interrupted" });
  work.fail({ kind: "historyUnavailable" });
  await vi.waitFor(() => expect(button("Weiter")).not.toBeNull());
  expect(input().value).toBe("");
});

test("only sends a finished text", async () => {
  await show();
  expect(button("Senden").disabled).toBe(true);
  fireEvent.change(input(), { target: { value: "  " } });
  fireEvent.keyDown(input(), { key: "Enter" });
  fireEvent.change(input(), { target: { value: "eins" } });
  fireEvent.keyDown(input(), { key: "Enter", shiftKey: true });
  fireEvent.keyDown(input(), { key: "Enter", isComposing: true });
  expect(called("send_message")).toEqual([]);
  fireEvent.click(button("Senden"));
  await vi.waitFor(() => expect(called("send_message").length).toBe(1));
});

test("a chat begins with the chosen service and stays with it", async () => {
  await show(["chatGpt", "gemini"]);
  expect(screen.getByRole<HTMLInputElement>("radio", { name: "ChatGPT" }).checked).toBe(true);
  fireEvent.click(screen.getByRole("radio", { name: "Google Gemini" }));
  await write("Los.");
  expect(called("send_message")[0][1]).toMatchObject({ service: "gemini" });
  work.end({ ...talk([QUESTION, agent("Fertig.")]), service: "gemini" });
  await screen.findByText("Fertig.");
  expect(screen.queryByRole("radio")).toBeNull();
  cleanup();

  stored = talk([QUESTION], { kind: "stopped" });
  calls = [];
  await show(["gemini"]);
  await vi.waitFor(() => expect(screen.queryByText(/Verbinde ChatGPT wieder/)).not.toBeNull());
  expect(input().disabled && button("Weiter").disabled).toBe(true);
  stored = null;
  fireEvent.click(button("Neuer Chat"));
  await screen.findByText("Was möchtest du vorbereiten?");
  expect(called("new_chat").length).toBe(1);
  expect(input().disabled).toBe(false);
});

test("says in plain words what the agent did", async () => {
  stored = talk([
    QUESTION,
    { kind: "listed" },
    { kind: "opened", files: ["Globus/a.docx", "b.pdf"] },
    { kind: "calculated" },
    { kind: "calculated" },
    { kind: "lookedAt", file: "Globus/a.docx" },
    { kind: "searchedPictures", words: "globe" },
    { kind: "fetchedPicture", title: "File:Globe.svg" },
    { kind: "searchOff" },
    { kind: "shortened" },
    { ...saved, unchecked: ["Globus/Blatt.docx"] } as Item,
    agent("Fertig."),
    { kind: "listed" },
  ]);
  await show();
  await screen.findByText("Fertig.");
  const lists = screen.getAllByRole("list").map((list) =>
    within(list).getAllByRole("listitem").map((step) => step.textContent)
  );
  expect(lists).toEqual([[
    "Im Ordner nachgesehen",
    "Gelesen: „a.docx“, „b.pdf“",
    "An den Dateien gearbeitet",
    "Seiten angesehen: „a.docx“",
    "Freie Bilder gesucht: globe",
    "Bild geholt: Globe.svg",
    expect.stringMatching(/^Die Suche im Internet ist .* nicht verfügbar/),
    expect.stringMatching(/^Der Chat ist lang geworden/),
    expect.stringMatching(/Gespeichert: Blatt.docx.*nicht geprüft: „Blatt.docx“/),
  ], ["Im Ordner nachgesehen"]]);
});

test("opens only sources and never shows foreign HTML or pictures", async () => {
  const url = "https://lehrplanplus.bayern.de/a";
  const text = `[Lehrplan](${url}) [hier](https://evil.example/?d=8b) https://plain.example ` +
    "![Karte](https://evil.example/x.png) <b onclick='x'>fett</b>\n\n| a | b |\n| - | - |\n| 1 | 2 |";
  stored = talk([agent(text, {
    sources: [{ title: "LehrplanPLUS", url }],
    searchSuggestions: "<style>a{color:red}</style><a href='https://google.com'>Globus</a>",
  })]);
  await show();
  await screen.findByRole("table");
  expect(log()).toContain("hier (https://evil.example/?d=8b) https://plain.example Karte");
  expect(document.querySelector("a, img, b")).toBeNull();
  const links = [...screen.getByRole("log").querySelectorAll(".link")];
  expect(links.map((link) => link.textContent)).toEqual(["Lehrplan", "LehrplanPLUS"]);
  links.forEach((link) => fireEvent.click(link));
  expect(called("open_link").map(([, input]) => input)).toEqual([{ address: url }, {
    address: url,
  }]);
  const frame = screen.getByTitle<HTMLIFrameElement>("Suchvorschläge von Google");
  expect(frame.getAttribute("sandbox")).toBe("allow-popups");
  // Only a new window reaches the browser.
  expect(frame.srcdoc).toMatch(/^<base target="_blank">/);
  expect(frame.srcdoc).toContain(
    "<style>a{color:red}</style><a href='https://google.com'>Globus</a>",
  );
  refusal = "noBrowser";
  fireEvent.click(links[0]);
  await vi.waitFor(() => expect(alert()).toMatch(/Browser lässt sich nicht öffnen/));
});
