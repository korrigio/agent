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
import { NewChat } from "./NewChat.tsx";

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
  live: null,
  pause,
});
const working = (items: Item[], text = ""): Talk => ({
  ...talk(items),
  live: { text, waiting: null },
});

let calls: [string, Record<string, unknown>][];
/** The chat with the number 4. Without one, a new chat is shown. */
let stored: Talk | null;
/** Tells the window what happens in the open chat. */
let tell: (step: Progress) => void;
const now = (value: Talk) => tell({ kind: "now", value });
/** Why commands do not work. */
let refusals: Record<string, unknown>;
let drafts: Map<string, string>;
const events = { onBegun: vi.fn(), onOpenFile: vi.fn() };

beforeEach(() => {
  calls = [];
  stored = null;
  refusals = {};
  drafts = new Map();
  mockIPC((command, input) => {
    calls.push([command, input as Record<string, unknown>]);
    if (refusals[command]) return Promise.reject(refusals[command]);
    if (command === "begin_chat") return 4;
    if (command !== "open_chat") return null;
    const { progress } = input as { progress: Channel<Progress> };
    tell = (step) => progress.onmessage(step);
    now(stored!);
    return null;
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
  const props = { connected, freeGemini, drafts };
  if (!stored) return render(<NewChat classId={3} {...props} onBegun={events.onBegun} />);
  render(<Conversation chat={4} {...props} onOpenFile={events.onOpenFile} />);
  await vi.waitFor(() => expect(input().disabled).toBe(!connected.includes(stored!.service)));
}

function write(text: string) {
  fireEvent.change(input(), { target: { value: text } });
  fireEvent.keyDown(input(), { key: "Enter" });
}

test("a new chat is open for everything that a teacher prepares", async () => {
  await show();
  const text = document.body.textContent;
  expect(text).toMatch(/Stunde, eine ganze Reihe, eine Prüfung oder nur ein Arbeitsblatt/);
  expect(text).toMatch(/erst eine Idee besprechen, ganz ohne Dateien/);
  expect(text).not.toMatch(/Präsentation|Folien/);
  // There are no kinds of tasks to choose from.
  expect(screen.getAllByRole("button").map((one) => one.textContent))
    .toEqual(["Senden", "Verbrauch ansehen"]);
});

test("a new chat begins with the first message", async () => {
  await show();
  write(" Plane eine Stunde. ");
  await vi.waitFor(() => expect(events.onBegun).toHaveBeenCalledWith(4));
  expect(called("begin_chat")).toEqual([
    ["begin_chat", { class: 3, service: "chatGpt", text: QUESTION.text }],
  ]);
  expect(input().value).toBe("");
  expect(called("send_message")).toEqual([]);
});

test("says in one line what the agent remembers and forgets", async () => {
  const texts = ["Kapitel 1/2 ist fertig", "Mag Stationen"];
  stored = talk([{ kind: "remembered", text: "Buch: Terra 8" }, { kind: "forgotten", texts }]);
  await show();
  const steps = screen.getAllByRole("listitem").map((step) => step.textContent);
  expect(steps).toEqual([
    "Gemerkt: Buch: Terra 8",
    "Aus dem Gedächtnis gelöscht: „Kapitel 1/2 ist fertig“, „Mag Stationen“",
  ]);
});

test("shows the steps while the agent works and then the answer", async () => {
  stored = talk([agent("Hallo.")]);
  await show();
  write(" Plane eine Stunde. ");
  await vi.waitFor(() =>
    expect(called("send_message")).toEqual([["send_message", { chat: 4, text: QUESTION.text }]])
  );
  await vi.waitFor(() => expect(input().value).toBe(""));
  now(working([]));
  tell({ kind: "item", value: QUESTION });
  await screen.findByText(QUESTION.text);
  expect(screen.getByRole("status").textContent).toBe("Der Agent arbeitet …");
  tell({ kind: "text", value: "Ich **seh" });
  tell({ kind: "text", value: "e** nach" });
  await vi.waitFor(() => expect(document.querySelector("strong")?.textContent).toBe("sehe"));
  tell({ kind: "textLost" });
  await vi.waitFor(() => expect(log()).not.toContain("nach"));
  tell({ kind: "waiting", value: "service" });
  await vi.waitFor(() =>
    expect(screen.getByRole("status").textContent).toMatch(/antwortet gerade nicht/)
  );
  tell({ kind: "waiting", value: "turn" });
  await vi.waitFor(() =>
    expect(screen.getByRole("status").textContent).toMatch(/Ein anderer Chat rechnet gerade/)
  );
  tell({ kind: "waiting", value: null });
  await vi.waitFor(() =>
    expect(screen.getByRole("status").textContent).toBe("Der Agent arbeitet …")
  );
  tell({ kind: "item", value: saved });
  await screen.findByText(/Blatt erstellt. Gespeichert:/);
  // A new message can be prepared, but Enter does not send it yet.
  write("Und");
  expect(called("send_message").length).toBe(1);
  const seen = called("see_chat").length;

  now(talk([QUESTION, saved, agent("Fertig.")]));
  await screen.findByText("Fertig.");
  expect(screen.queryByRole("status")).toBeNull();
  expect(called("see_chat").slice(seen)).toEqual([["see_chat", { chat: 4 }]]);
  expect(input().value).toBe("Und");
  fireEvent.click(button("Blatt.docx"));
  expect(events.onOpenFile).toHaveBeenCalledWith("Globus/Blatt.docx");
});

test("a chat that is opened in the middle of an answer goes on with it", async () => {
  stored = working([QUESTION], "Ich beg");
  await show();
  tell({ kind: "text", value: "inne" });
  await screen.findByText("Ich beginne");
  expect(button("Anhalten")).not.toBeNull();
});

test("stops, says why the agent paused, and goes on", async () => {
  stored = working([QUESTION]);
  await show();
  fireEvent.click(button("Anhalten"));
  await vi.waitFor(() => expect(called("stop_chat")).toEqual([["stop_chat", { chat: 4 }]]));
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
    now(talk([QUESTION], pause));
    await vi.waitFor(() => expect(alert()).toMatch(text));
    fireEvent.click(button("Weiter"));
    await vi.waitFor(() => expect(called("continue_chat").length).toBe(index + 1));
    expect(called("continue_chat")[index][1]).toEqual({ chat: 4 });
    now(working([QUESTION]));
    await vi.waitFor(() => expect(alert()).toBeUndefined());
  }
});

test("a message that was not sent waits until the teacher comes back", async () => {
  await show();
  fireEvent.change(input(), { target: { value: "Neu, halb" } });
  cleanup();
  stored = talk([QUESTION]);
  await show();
  expect(input().value).toBe("");
  fireEvent.change(input(), { target: { value: "Alt, halb" } });
  cleanup();
  stored = null;
  await show();
  expect(input().value).toBe("Neu, halb");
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
  await screen.findByText(/Verbinde ChatGPT in den Einstellungen wieder/);
  expect(screen.queryByText(/Dieser Chat nutzt/)).toBeNull();
  expect(screen.queryByRole("button", { name: "Verbrauch ansehen" })).toBeNull();
});

test("keeps the text when it could not be sent", async () => {
  await show();
  refusals.begin_chat = { kind: "folderUnreadable", files: ["8b"] };
  write("Los.");
  await vi.waitFor(() => expect(alert()).toMatch(/Ordner lässt sich nicht öffnen: „8b“/));
  expect(input().value).toBe("Los.");
  expect(events.onBegun).not.toHaveBeenCalled();
  cleanup();
  stored = talk([QUESTION]);
  refusals.send_message = { kind: "agentWorks" };
  await show();
  write("Los.");
  await vi.waitFor(() => expect(alert()).toMatch(/Der Agent arbeitet hier gerade/));
  expect(input().value).toBe("Los.");
});

test("says why a chat cannot be shown", async () => {
  stored = talk([]);
  refusals.open_chat = { kind: "historyUnavailable" };
  render(
    <Conversation
      chat={4}
      connected={["chatGpt"]}
      freeGemini={false}
      drafts={drafts}
      onOpenFile={events.onOpenFile}
    />,
  );
  await vi.waitFor(() => expect(alert()).toMatch(/Chats lassen sich nicht laden/));
  expect(input().disabled).toBe(true);
});

test("only sends a finished text", async () => {
  await show();
  expect(button("Senden").disabled).toBe(true);
  fireEvent.change(input(), { target: { value: "  " } });
  fireEvent.keyDown(input(), { key: "Enter" });
  fireEvent.change(input(), { target: { value: "eins" } });
  fireEvent.keyDown(input(), { key: "Enter", shiftKey: true });
  fireEvent.keyDown(input(), { key: "Enter", isComposing: true });
  expect(called("begin_chat")).toEqual([]);
  fireEvent.click(button("Senden"));
  await vi.waitFor(() => expect(called("begin_chat").length).toBe(1));
});

test("a chat begins with the chosen service and stays with it", async () => {
  await show(["chatGpt", "gemini"]);
  expect(screen.getByRole<HTMLInputElement>("radio", { name: "ChatGPT" }).checked).toBe(true);
  fireEvent.click(screen.getByRole("radio", { name: "Google Gemini" }));
  write("Los.");
  await vi.waitFor(() => expect(called("begin_chat")[0][1]).toMatchObject({ service: "gemini" }));
  cleanup();

  stored = talk([QUESTION], { kind: "stopped" });
  calls = [];
  await show(["gemini"]);
  await vi.waitFor(() =>
    expect(screen.queryByText(/Verbinde ChatGPT in den Einstellungen wieder/)).not.toBeNull()
  );
  expect(input().disabled && button("Weiter").disabled).toBe(true);
  expect(screen.queryByRole("radio")).toBeNull();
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
    { kind: "searchOff", free: false },
    { kind: "searchOff", free: true },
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
    "Kostenloser Zugang: ohne Suche im Internet",
    expect.stringMatching(/^Der Chat ist lang geworden/),
    expect.stringMatching(/Gespeichert: Blatt.docx.*nicht geprüft: „Blatt.docx“/),
  ], ["Im Ordner nachgesehen"]]);
});

test("names saved files without a link when their class is gone", async () => {
  stored = talk([saved]);
  render(
    <Conversation
      chat={4}
      connected={["chatGpt"]}
      freeGemini={false}
      drafts={drafts}
      onOpenFile={null}
    />,
  );
  await screen.findByText(/Gespeichert: „Blatt.docx“/);
  expect(screen.queryByRole("button", { name: /Blatt/ })).toBeNull();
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
  refusals.open_link = "noBrowser";
  fireEvent.click(links[0]);
  await vi.waitFor(() => expect(alert()).toMatch(/Browser lässt sich nicht öffnen/));
});

/** What the teacher sees of a formula, without its second form for screen readers. */
const seen = (one: Element) => (one.querySelector(".katex-html") ?? one).textContent;

/** Shows an answer and returns its formulas. */
async function formulas(text: string) {
  stored = talk([agent(text)]);
  await show();
  await vi.waitFor(() => expect(log()).not.toBe(""));
  return [...document.querySelectorAll(".formula")];
}

test("shows formulas in a line, on their own line and for chemistry", async () => {
  const shown = await formulas(
    "Es gilt $$v = \\frac{s}{t}$$ für die Geschwindigkeit.\n\n$$E = m c^2$$\n\n" +
      "$$\n\\sqrt{2}\n$$\n\n$$\\ce{2 H2 + O2 -> 2 H2O}$$",
  );
  expect(shown.map((one) => one.classList.contains("block"))).toEqual([false, true, true, true]);
  const large = shown.map((one) => one.querySelector(".katex-display") !== null);
  expect(large).toEqual([false, true, true, true]);
  expect(shown.every((one) => one.querySelector(".katex-html"))).toBe(true);
  expect(shown[0].querySelector(".mfrac")).not.toBeNull();
  expect(shown[0].closest("p")!.textContent).toMatch(/^Es gilt .* für die Geschwindigkeit\.$/s);
  expect(shown[2].querySelector(".sqrt")).not.toBeNull();
  expect(seen(shown[3])).toMatch(/H.*2.*O/s);
  expect(seen(shown[3])).not.toContain("ce");
});

test("keeps a formula readable while it arrives and when it is wrong", async () => {
  for (const half of ["Es gilt $$v = \\frac{s", "$$v = \\frac{s}{t", "Also:\n\n$$\nv = \\frac{s"]) {
    expect(await formulas(half)).toEqual([]);
    expect(log()).toContain("v = \\frac{s");
    cleanup();
  }
  // What came before stays a formula.
  expect((await formulas("Mit $$a^2$$ und $$b^")).length).toBe(1);
  expect(log()).toContain("$$b^");
  cleanup();
  const [wrong] = await formulas("Es gilt $$\\frac{s}{$$ hier.\n\nDanach geht es weiter.");
  expect(wrong.textContent).toBe("\\frac{s}{");
  expect(log()).toContain("Danach geht es weiter.");
});

test("a formula with several lines ends where its signs are", async () => {
  const lines = ["\\begin{aligned}", "a &= b \\\\", "c &= d", "\\end{aligned}"];
  const inside = (first: string, others: string) => `${first}$$${lines.join(`\n${others}`)}$$`;
  for (
    const text of [
      inside("", ""),
      `$$\n${lines.join("\n")}$$`,
      `$$${lines.join("\n")}\n$$`,
      // With its signs alone on their lines, a formula can contain an empty line and what looks like a list.
      "$$\na\n\n+ b\n$$",
      inside("1. Zuerst\n\n   ", "   "),
      inside("- ", "  "),
      `${inside("> ", "> ")}\n>`,
      "> $$\n> a\n> + b\n> $$\n>",
    ]
  ) {
    const [shown, ...others] = await formulas(`${text}\n\nDanach **geht** es mit $$x^2$$ weiter.`);
    expect(shown.querySelector(".katex-html")).not.toBeNull();
    expect(others.length).toBe(1);
    const source = shown.querySelector("annotation")!.textContent;
    if (text.includes("aligned")) expect(source).toMatch(/begin.*a &= b.*c &= d.*end/s);
    expect(document.querySelector("strong")!.textContent).toBe("geht");
    cleanup();
  }
  // In the middle of a sentence it stays there.
  const [shown] = await formulas("Hier gilt $$a\n= b$$ immer.");
  expect(shown.closest("p")!.textContent).toMatch(/^Hier gilt .* immer\.$/s);
});

test("a broken formula leaves the others as they are", async () => {
  const whole = "$$\na\n\n+ b\n$$";
  const shown = "a\n\n+ b";
  for (
    const [text, expected] of [
      [`${whole}\n\n$$\nc =`, [shown]],
      [`${whole}\n\n$$c =`, [shown]],
      [`> ${whole.replaceAll("\n", "\n> ")}\n\n$$\nc =`, [shown]],
      [`${whole.replaceAll("\n", "\r\n")}\r\n\r\n$$c = 1\r\n+ 2`, [shown]],
      [`$$\nc\n$$ eingesetzt:\n\n${whole}`, ["c", shown]],
      [`$$\nc\n= d$$\n\n${whole}\n\n$$e\n= f$$`, ["c\n= d", shown, "e\n= f"]],
    ] as const
  ) {
    const sources = (await formulas(text)).map((one) =>
      one.querySelector("annotation")?.textContent?.replaceAll("\r", "").trim()
    );
    expect(sources).toEqual(expected);
    cleanup();
  }
  // Fewer signs than at its beginning do not end a block.
  await formulas("$$$\na\n$$\n\nDanach **geht** es weiter.");
  expect(document.querySelector("strong")!.textContent).toBe("geht");
});

test("a formula is found beside code and broken ones", async () => {
  const code = "```bash\necho $$\n```";
  for (
    const text of [
      "Schreib `$$` davor, dann gilt $$x^2$$.",
      `${code}\n\nDanach gilt $$x^2$$.`,
      "~~~bash\necho $$\n~~~\nDanach gilt $$x^2$$.",
      "Es kostet \\$$5, und es gilt $$x^2$$.",
      "Pfad\\\\$$x^2$$",
      "Kaputt: $$a + b\r\n\r\nDanach gilt $$x^2$$.",
      "$$x^2$$\n\n$$\na + b",
    ]
  ) {
    const shown = await formulas(text);
    expect(shown.map((one) => one.querySelector("annotation")!.textContent)).toEqual(["x^2"]);
    cleanup();
  }
  expect(await formulas(`Der Code \`echo $$\` am Ende.\n\n${code}`)).toEqual([]);
  const shown = [...document.querySelectorAll("code")].map((one) => one.textContent!.trim());
  expect(shown).toEqual(["echo $$", "echo $$"]);
  expect(document.querySelector("pre > code")).not.toBeNull();
  cleanup();
  // Code that still arrives, code without a mark, and a language that only sounds like formulas.
  for (const text of ["```bash\necho $$", "Beispiel:\n\n    echo $$"]) {
    expect(await formulas(text)).toEqual([]);
    expect(document.querySelector("pre > code")!.textContent!.trim()).toBe("echo $$");
    cleanup();
  }
  expect(await formulas("```mathematica\nx = 1\n```")).toEqual([]);
});

test("takes no price and no code for a formula", async () => {
  expect(await formulas("Es kostet 5 $ oder 10 $, also $5 bis $10. `x = 1`")).toEqual([]);
  expect(log()).toBe("Es kostet 5 $ oder 10 $, also $5 bis $10. x = 1");
  expect(document.querySelector("code")!.textContent).toBe("x = 1");
});

test("a formula opens no link and loads nothing", async () => {
  const evil = "https://evil.example/?d=8b";
  const shown = await formulas(
    `$$\\href{${evil}}{x}$$ und $$\\url{${evil}}$$ und $$\\includegraphics{${evil}}$$ und ` +
      `$$\\htmlStyle{background: url(${evil})}{x}$$ und $$\\text{<img src="${evil}">}$$`,
  );
  expect(shown.length).toBe(5);
  expect(document.querySelector("a, img, iframe, [href], [src], [style*=evil]")).toBeNull();
});
