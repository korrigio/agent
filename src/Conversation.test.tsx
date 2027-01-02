import type { Channel } from "@tauri-apps/api/core";
import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { AllAttached } from "./Attached.tsx";
import type {
  AiProblem,
  Choice,
  Conversation_Serialize as Talk,
  Item_Serialize as Item,
  MarkedPlace,
  NextMessage_Serialize as NextMessage,
  Pause,
  Progress_Serialize as Progress,
  Service,
} from "./bindings.ts";
import { Conversation } from "./Conversation.tsx";
import { NewChat } from "./NewChat.tsx";
import { agent, SILENT, talk, UNREAD, WithUnsent } from "./testChat.ts";
import type { Speech } from "./useSpeech.ts";

const QUESTION: Item = {
  kind: "teacher",
  origin: null,
  text: "Plane eine Stunde.",
  places: [],
  files: [],
};
const saved: Item = {
  kind: "saved",
  description: "Blatt erstellt.",
  files: ["Globus/Blatt.docx"],
  unchecked: [],
};
const ASTRA: Choice = { model: "astra", effort: "balanced" };
const HELIUM: Choice = { model: "helium", effort: "balanced" };
const BOTH: Service[] = ["chatGpt", "gemini"];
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
/** What the app gives back when the teacher takes back a message. */
let taken: NextMessage | null;
/** Whether a message still waits when it shall go out at once. */
let isWaiting: boolean;
let attached: AllAttached;
let speech: Speech;
const marked = {
  places: [] as MarkedPlace[],
  onRemove: vi.fn(),
  onSent: vi.fn(),
  onReturned: vi.fn(),
};
const NAMES = new Map([[7, "8b Geografie"]]);
let choices: Map<string, Choice>;
/** The services whose notice the teacher has read. */
let noticed: Service[];
const events = {
  onItems: vi.fn(),
  onBegun: vi.fn(),
  onOpenFile: vi.fn(),
  onRead: vi.fn(),
  onConnect: vi.fn(),
  onEdit: vi.fn(),
  onAnswered: vi.fn(),
};

beforeEach(() => {
  calls = [];
  stored = null;
  refusals = {};
  drafts = new Map();
  taken = null;
  isWaiting = true;
  attached = new AllAttached();
  speech = SILENT;
  marked.places = [];
  choices = new Map();
  noticed = [...BOTH];
  mockIPC((command, input) => {
    calls.push([command, input as Record<string, unknown>]);
    if (refusals[command]) return Promise.reject(refusals[command]);
    if (command === "begin_chat") return 4;
    if (command === "take_next") return taken;
    if (command === "send_next_now") return isWaiting;
    if (command !== "open_chat") return null;
    const { progress } = input as { progress: Channel<Progress> };
    tell = (step) => progress.onmessage(step);
    now(stored!);
    return null;
  });
  vi.spyOn(console, "error").mockImplementation(() => {});
  vi.spyOn(document, "hasFocus").mockReturnValue(true);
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

const talking = (connected: Service[], freeGemini: boolean) => ({
  access: { connected, freeGemini, own: null },
  drafts,
  attached,
  speech,
  choices,
  noticed: { services: noticed, onRead: events.onRead },
  onConnect: events.onConnect,
});

async function show(
  connected: Service[] = ["chatGpt"],
  freeGemini = false,
  wanted: Choice | null = null,
  classId: number | null = 7,
) {
  const props = talking(connected, freeGemini);
  if (!stored) {
    return render(
      <WithUnsent>
        {(unsent) => (
          <NewChat
            place="new in 3"
            classId={3}
            wanted={wanted}
            {...props}
            unsent={unsent}
            onBegun={events.onBegun}
          />
        )}
      </WithUnsent>,
    );
  }
  render(
    <WithUnsent>
      {(unsent) => (
        <Conversation
          reading={UNREAD}
          unsent={unsent}
          chat={4}
          {...props}
          positions={new Map()}
          marked={marked}
          onItems={events.onItems}
          classId={classId}
          classNames={NAMES}
          onOpenFile={events.onOpenFile}
          feedback={events}
        />
      )}
    </WithUnsent>,
  );
  await vi.waitFor(() => expect(screen.queryByRole("button", { name: /^Modell/ })).not.toBeNull());
}

/** The button that shows what the chat works with, and opens the choice. */
const menu = () => screen.getByRole<HTMLButtonElement>("button", { name: /^Modell und/ });
const radio = (name: RegExp) => screen.getByRole<HTMLInputElement>("radio", { name });

function write(text: string) {
  fireEvent.change(input(), { target: { value: text } });
  fireEvent.keyDown(input(), { key: "Enter" });
}

test("a new chat is open for everything that a teacher prepares", async () => {
  await show();
  const text = document.body.textContent;
  expect(text).toMatch(/Stunde, eine Unterrichtssequenz, eine Prüfung oder nur ein Arbeitsblatt/);
  expect(text).toMatch(/erst eine Idee besprechen, ganz ohne Dateien/);
  expect(text).not.toMatch(/Präsentation|Folien/);
  // There are no kinds of tasks to choose from.
  expect(screen.getAllByRole("button").map((one) => one.ariaLabel ?? one.textContent)).toEqual([
    "Fotos und Dateien hinzufügen",
    "Sprechen statt tippen",
    expect.stringContaining("GPT-6.3 Astra"),
    "Senden",
    "Verbrauch ansehen",
  ]);
});

test("a new chat begins with the first message", async () => {
  await show();
  write(" Plane eine Stunde. ");
  await vi.waitFor(() => expect(events.onBegun).toHaveBeenCalledWith(4));
  expect(called("begin_chat")).toEqual([
    ["begin_chat", {
      class: 3,
      choice: ASTRA,
      text: QUESTION.text,
      places: [],
      files: [],
      background: { prepares: [], origin: null },
    }],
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

test("shows what the agent would like to remember and that it was stored", async () => {
  const note = {
    place: { kind: "teacher" as const },
    text: "Mag Stationen",
    replaces: [],
    isNew: false,
  };
  stored = talk([{ kind: "suggestedNotes", notes: [note] }, { kind: "storedNotes" }]);
  await show();
  const suggestion = within(screen.getByRole("region", { name: "Vorschlag für das Gedächtnis" }));
  expect(suggestion.getByRole("listitem").textContent).toBe("Mag Stationen");
  screen.getByText("Gemerkt, wie du es bestätigt hast.");
});

test("only a chat without a class says to which class each change belongs", async () => {
  const date = {
    class: 7,
    kind: "exam" as const,
    title: "Globus",
    first: "2027-01-18",
    last: "2027-01-18",
    begins: null,
    ends: null,
    note: "",
  };
  const plan = { year: "2026-08-01", rate: null, sequences: [], gone: [], balance: null };
  stored = talk([
    { kind: "eventChange", change: 1, before: [], after: [{ id: 3, details: date }] },
    { kind: "changedYear", change: 2, class: 7, difference: plan },
  ]);
  await show(undefined, undefined, undefined, null);
  screen.getByText(/„Globus“ für 8b Geografie/);
  screen.getByRole("heading", { name: /^Neuer Plan für 8b Geografie/ });
  cleanup();
  await show();
  screen.getByText(/„Globus“, Mo\./);
  expect(screen.queryByText(/für 8b/)).toBeNull();
});

test("shows a plan for the school year that an older version suggested and stored", async () => {
  const suggestion = {
    year: "2026-08-01",
    rate: null,
    sequences: [{
      details: { title: "Globus", lessons: 8, section: "", note: "" },
      isOver: false,
      before: null,
    }],
    gone: [],
    balance: null,
  };
  stored = talk([{ kind: "suggestedYear", ...suggestion }, { kind: "storedYear" }]);
  await show();
  const shown = within(screen.getByRole("region", { name: "Vorschlag für das Schuljahr 2026/27" }));
  expect(shown.getByRole("listitem").textContent).toMatch(/^Globus/);
  screen.getByText("Der Plan steht jetzt unter „Mein Schuljahr“, wie du ihn bestätigt hast.");
});

test("shows the steps while the agent works and then the answer", async () => {
  stored = talk([agent("Hallo.")]);
  await show();
  write(" Plane eine Stunde. ");
  await vi.waitFor(() =>
    expect(called("send_message")).toEqual([
      ["send_message", { chat: 4, choice: ASTRA, text: QUESTION.text, places: [], files: [] }],
    ])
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
  tell({ kind: "waiting", value: "reading" });
  await vi.waitFor(() =>
    expect(screen.getByRole("status").textContent).toMatch(
      /liest deine Dateien, um darin zu suchen/,
    )
  );
  tell({ kind: "waiting", value: null });
  await vi.waitFor(() =>
    expect(screen.getByRole("status").textContent).toBe("Der Agent arbeitet …")
  );
  tell({ kind: "item", value: saved });
  await screen.findByText(/Blatt erstellt. Gespeichert:/);
  // What the teacher is just writing stays.
  fireEvent.change(input(), { target: { value: "Und" } });
  const seen = called("see_chat").length;

  now(talk([QUESTION, saved, agent("Fertig.")]));
  await screen.findByText("Fertig.");
  expect(screen.queryByRole("status")).toBeNull();
  expect(called("see_chat").slice(seen)).toEqual([["see_chat", { chat: 4 }]]);
  expect(input().value).toBe("Und");
  fireEvent.click(button("Blatt.docx"));
  expect(events.onOpenFile).toHaveBeenCalledWith("Globus/Blatt.docx");
});

test("behind another window nobody has seen the end, until the teacher comes back", async () => {
  const inFront = vi.spyOn(document, "hasFocus").mockReturnValue(false);
  stored = working([QUESTION]);
  await show();
  now(talk([QUESTION, agent("Fertig.")]));
  await screen.findByText("Fertig.");
  expect(called("see_chat")).toEqual([]);
  inFront.mockReturnValue(true);
  fireEvent.focus(window);
  expect(called("see_chat")).toEqual([["see_chat", { chat: 4 }]]);
  // Another page shows nothing of the chat.
  cleanup();
  fireEvent.focus(window);
  expect(called("see_chat").length).toBe(1);
});

test("a chat that is opened in the middle of an answer goes on with it", async () => {
  stored = working([QUESTION], "Ich beg");
  await show();
  tell({ kind: "text", value: "inne" });
  await screen.findByText("Ich beginne");
  expect(button("Anhalten")).not.toBeNull();
});

const PLACE: MarkedPlace = {
  path: "Globus/a.pdf",
  version: "a",
  page: 1,
  area: { left: 0, top: 0, width: 9, height: 9 },
};
const NEXT: NextMessage = {
  text: "Noch etwas.",
  choice: ASTRA,
  places: [],
  files: [{ id: 5, name: "a.pdf", preview: null }],
  isReturned: false,
  problem: null,
};
const waiting = () => screen.queryByRole("group", { name: "Wartende Nachricht" });

test("a message can be sent while the agent works, and Enter sends it at once", async () => {
  stored = working([QUESTION], "Ich beginne");
  await show();
  // Nothing waits yet.
  fireEvent.keyDown(input(), { key: "Enter" });
  write("Noch etwas.");
  await vi.waitFor(() => expect(input().value).toBe(""));
  expect(called("send_message")[0][1]).toMatchObject({ chat: 4, text: "Noch etwas." });
  tell({ kind: "next", value: NEXT });
  await vi.waitFor(() => expect(waiting()?.textContent).toMatch(/Noch etwas.*a\.pdf.*Enter/));

  // The key is still held down from sending, and a text in the field is sent as usual.
  fireEvent.keyDown(input(), { key: "Enter", repeat: true });
  write("Und das.");
  await vi.waitFor(() => expect(called("send_message").length).toBe(2));
  await vi.waitFor(() => expect(input().value).toBe(""));
  expect(called("stop_chat")).toEqual([]);
  // Files without a text are not sent, and nothing else happens instead.
  act(() => attached.change("4", [{ id: 6, name: "b.pdf", preview: null }]));
  fireEvent.keyDown(input(), { key: "Enter" });
  expect(called("send_next_now")).toEqual([]);
  act(() => attached.change("4", []));
  marked.places = [PLACE];
  fireEvent.change(input(), { target: { value: " " } });
  fireEvent.keyDown(input(), { key: "Enter" });
  expect(called("send_next_now")).toEqual([]);
  marked.places = [];
  fireEvent.change(input(), { target: { value: "" } });
  fireEvent.keyDown(input(), { key: "Enter" });
  fireEvent.keyDown(input(), { key: "Enter" });
  await vi.waitFor(() => expect(called("send_next_now")).toEqual([["send_next_now", { chat: 4 }]]));
  expect(called("stop_chat")).toEqual([]);
  expect(button("Anhalten").disabled).toBe(true);
  expect(waiting()?.textContent).not.toMatch(/Enter/);

  now(working([QUESTION, { ...QUESTION, text: "Noch etwas." }]));
  await vi.waitFor(() => expect(waiting()).toBeNull());
  expect(button("Anhalten").disabled).toBe(false);
});

test("Escape stops the agent, but not from a dialog or another place", async () => {
  stored = working([QUESTION]);
  await show();
  const elsewhere = document.body.appendChild(document.createElement("input"));
  fireEvent.keyDown(elsewhere, { key: "Escape" });
  elsewhere.remove();
  const dialog = document.body.appendChild(document.createElement("dialog"));
  dialog.setAttribute("open", "");
  fireEvent.keyDown(document.body, { key: "Escape" });
  dialog.remove();
  // An open menu only closes.
  fireEvent.click(menu());
  fireEvent.keyDown(menu(), { key: "Escape" });
  expect(called("stop_chat")).toEqual([]);
  fireEvent.keyDown(input(), { key: "Escape" });
  await vi.waitFor(() => expect(called("stop_chat").length).toBe(1));
  // The key comes in the moment in which the window shows the end.
  const pressed = new Promise<void>((resolve) => {
    const observer = new MutationObserver(() => {
      if (!screen.queryByRole("button", { name: "Weiter" })) return;
      observer.disconnect();
      fireEvent.keyDown(input(), { key: "Escape" });
      resolve();
    });
    observer.observe(document.body, { childList: true, subtree: true });
  });
  now(talk([QUESTION], { kind: "stopped" }));
  await pressed;
  expect(called("stop_chat").length).toBe(1);
});

test("Escape does not stop the agent while the teacher speaks", async () => {
  stored = working([QUESTION]);
  speech = { ...SILENT, speaking: { place: "4", phase: "recording" } as Speech["speaking"] };
  await show();
  fireEvent.keyDown(document.body, { key: "Escape" });
  expect(called("stop_chat")).toEqual([]);
});

test("a message that is just being sent does not take one along that came back", async () => {
  stored = { ...working([QUESTION]), next: NEXT };
  taken = NEXT;
  noticed = ["chatGpt"];
  choices.set("4", HELIUM);
  await show(BOTH);
  write("Zwei.");
  // The teacher reads the notice of the other service first.
  await vi.waitFor(() => expect(input().closest("form")!.hidden).toBe(true));
  fireEvent.click(button("Bearbeiten (↑)"));
  await vi.waitFor(() => expect(input().value).toBe("Noch etwas.\n\nZwei."));
  // Chosen later than the one of the message.
  expect(choices.get("4")).toEqual(HELIUM);
  fireEvent.click(button("Verstanden"));
  await vi.waitFor(() => expect(called("send_message")[0][1]).toMatchObject({ text: "Zwei." }));
  await vi.waitFor(() => expect(input().value).toBe("Noch etwas."));
  expect(attached.get("4")).toEqual(NEXT.files);
});

test("a waiting message can be changed or removed", async () => {
  stored = { ...working([QUESTION]), next: { ...NEXT, choice: HELIUM, places: [PLACE] } };
  attached.set("4", [{ id: 6, name: "b.pdf", preview: null }]);
  taken = stored.next;
  await show(BOTH);
  // The next one goes to the same model.
  expect(menu().textContent).toMatch(/Gemini/);
  // It is no message yet to which the teacher could go back.
  expect(document.querySelectorAll(".teacher[data-item]").length).toBe(1);
  fireEvent.change(input(), { target: { value: "Neu." } });
  fireEvent.keyDown(input(), { key: "ArrowUp" });
  expect(called("take_next")).toEqual([]);
  fireEvent.click(button("Bearbeiten (↑)"));
  await vi.waitFor(() => expect(input().value).toBe("Noch etwas.\n\nNeu."));
  tell({ kind: "next", value: null });
  await vi.waitFor(() => expect(waiting()).toBeNull());
  screen.getByText("a.pdf");
  // It goes to the same model as before.
  expect(choices.get("4")).toEqual(HELIUM);
  expect(attached.get("4")?.map(({ id }) => id)).toEqual([5, 6]);
  expect(marked.onReturned).toHaveBeenCalledWith([PLACE]);
  expect(document.activeElement).toBe(input());
  expect(called("remove_files")).toEqual([]);

  fireEvent.change(input(), { target: { value: "" } });
  tell({ kind: "next", value: NEXT });
  await vi.waitFor(() => expect(waiting()).not.toBeNull());
  // Only just gone out.
  taken = null;
  fireEvent.keyDown(input(), { key: "ArrowUp" });
  await vi.waitFor(() => expect(called("take_next").length).toBe(2));
  expect(input().value).toBe("");
  taken = NEXT;
  fireEvent.click(within(waiting()!).getByRole("button", { name: "Entfernen" }));
  await vi.waitFor(() => expect(called("remove_files")[0][1]).toEqual({ files: [5] }));
  expect(input().value).toBe("");
  // Another message has joined it in the same moment, so nothing is thrown away.
  taken = { ...NEXT, text: "Noch etwas.\n\nZwei." };
  fireEvent.click(within(waiting()!).getByRole("button", { name: "Entfernen" }));
  await vi.waitFor(() => expect(input().value).toBe("Noch etwas.\n\nZwei."));
  expect(called("remove_files").length).toBe(1);
});

test("the agent can still be stopped when nothing waited any more", async () => {
  stored = { ...working([QUESTION]), next: NEXT };
  await show();
  isWaiting = false;
  fireEvent.click(button("Jetzt senden (Enter)"));
  await vi.waitFor(() => expect(called("send_next_now").length).toBe(1));
  await vi.waitFor(() => expect(button("Anhalten").disabled).toBe(false));
  tell({ kind: "next", value: null });
  await vi.waitFor(() => expect(waiting()).toBeNull());
  fireEvent.click(button("Anhalten"));
  await vi.waitFor(() => expect(called("stop_chat").length).toBe(1));
});

test("a message that did not go out is in the field again", async () => {
  stored = { ...working([QUESTION]), next: NEXT };
  taken = { ...NEXT, isReturned: true, problem: { kind: "chatFull" } };
  await show();
  now({ ...talk([QUESTION], { kind: "tooManySteps" }), next: taken });
  await vi.waitFor(() => expect(input().value).toBe("Noch etwas."));
  expect(called("take_next").length).toBe(1);
  await screen.findByText(/^Dieser Chat hat keinen Platz mehr dafür/);
  screen.getByText("a.pdf");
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
    expect(called("continue_chat")[index][1]).toEqual({ chat: 4, choice: ASTRA });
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
    const choice = service === "gemini" ? HELIUM : ASTRA;
    stored = { ...talk([QUESTION], { kind: "ai", problem: "limitReached" }), choice };
    await show(BOTH, free);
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
  await screen.findByText(/läuft mit ChatGPT, und das ist nicht mehr verbunden/);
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
    <WithUnsent>
      {(unsent) => (
        <Conversation
          reading={UNREAD}
          unsent={unsent}
          chat={4}
          {...talking(["chatGpt"], false)}
          positions={new Map()}
          onItems={events.onItems}
          classId={7}
          classNames={NAMES}
          onOpenFile={events.onOpenFile}
          feedback={events}
        />
      )}
    </WithUnsent>,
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

/** The groups of the open menu, each with its name and what can be chosen there. */
const groups = () =>
  screen.getAllByRole("group").filter((one) => one.tagName === "FIELDSET").map((group) => [
    group.querySelector("legend")!.textContent,
    ...within(group).getAllByRole("radio").map((one) => one.closest("label")!.textContent),
  ]);

test("one menu shows the model and offers what the teacher can use", async () => {
  await show(BOTH);
  expect(menu().textContent).toBe("GPT-6.3 Astra · Ausgewogen");
  expect(screen.queryByRole("radio")).toBeNull();
  fireEvent.click(menu());
  const levels = [
    "Gründlichkeit",
    "SchnellWeniger gründlich",
    "AusgewogenEmpfohlen",
    "GründlichDauert länger",
  ];
  const chatGpt = ["GPT-6.3 AstraEmpfohlen", "GPT-6.2 SolVerbraucht weniger von deinem Abo"];
  const gemini = ["Gemini HeliumEmpfohlen", "Gemini 4 NeonStärker, kostet aber mehr"];
  expect(groups()).toEqual([
    ["Modell", ...chatGpt, ...gemini],
    ["ChatGPT", ...chatGpt],
    ["Google Gemini", ...gemini],
    levels,
  ]);
  // Only one of all models can be chosen, whatever service it belongs to.
  const radioGroups = (names: RegExp[]) => new Set(names.map((name) => radio(name).name)).size;
  expect(radioGroups([/Astra/, /Sol/, /Helium/, /Neon/])).toBe(1);
  expect(radioGroups([/Astra/, /Ausgewogen/])).toBe(2);
  expect(radio(/Astra/).checked && radio(/Ausgewogen/).checked).toBe(true);
  fireEvent.click(radio(/Neon/));
  fireEvent.click(radio(/^Gründlich/));
  expect(menu().textContent).toBe("Gemini 4 Neon · Gründlich, dauert länger");
  expect(document.body.textContent).toContain("Dieser Chat nutzt dein Google-Konto");
  fireEvent.keyDown(radio(/Neon/), { key: "Escape" });
  expect(screen.queryByRole("radio")).toBeNull();
  expect(document.activeElement).toBe(menu());
  fireEvent.click(menu());
  fireEvent.pointerDown(input());
  expect(screen.queryByRole("radio")).toBeNull();
  write("Los.");
  await vi.waitFor(() =>
    expect(called("begin_chat")[0][1]).toMatchObject({
      choice: { model: "neon", effort: "thorough" },
    })
  );
  cleanup();
  // Google's free plan has only one model.
  await show(["gemini"], true);
  fireEvent.click(menu());
  const free = "Gemini HeliumKostenloser Zugang, ohne Suche im Internet";
  expect(groups()).toEqual([["Modell", free], ["Google Gemini", free], levels]);
});

test("offers Grok after the recommended services, its recommended model first", async () => {
  await show(["chatGpt", "grok"]);
  fireEvent.click(menu());
  const grok = ["Grok 4.6Empfohlen", "Grok 4.7Neuer, verbraucht meist mehr"];
  expect(groups()[2]).toEqual(["Grok", ...grok]);
  expect(radio(/Astra/).checked).toBe(true);
});

test("a new chat begins with the choice of the settings, if it can be used", async () => {
  const wanted: Choice = { model: "neon", effort: "fast" };
  await show(BOTH, false, wanted);
  expect(menu().textContent).toBe("Gemini 4 Neon · Schnell, weniger gründlich");
  cleanup();
  await show(["gemini"], true, wanted);
  expect(menu().textContent).toBe("Gemini Helium · Schnell, weniger gründlich");
  cleanup();
  await show(["chatGpt"], false, wanted);
  expect(menu().textContent).toBe("GPT-6.3 Astra · Schnell, weniger gründlich");
});

test("a change counts from the next message on and waits like an unsent text", async () => {
  stored = working([QUESTION]);
  await show(BOTH);
  fireEvent.click(menu());
  expect(document.body.textContent).toContain("gilt ab deiner nächsten Nachricht");
  fireEvent.click(radio(/Helium/));
  expect(document.body.textContent)
    .toContain("Ab deiner nächsten Nachricht nutzt dieser Chat dein Google-Konto");
  // The agent works on as before.
  expect(calls.map(([name]) => name)).toEqual(["watch_drops", "open_chat", "see_chat"]);
  cleanup();
  stored = talk([QUESTION, agent("Fertig.")]);
  await show(BOTH);
  expect(menu().textContent).toBe("Gemini Helium · Ausgewogen");
  write("Weiter.");
  await vi.waitFor(() =>
    expect(called("send_message")[0][1]).toEqual({
      chat: 4,
      choice: HELIUM,
      text: "Weiter.",
      places: [],
      files: [],
    })
  );
  tell({ kind: "item", value: { kind: "changed", ...HELIUM } });
  await screen.findByText("Weiter mit Google Gemini: Gemini Helium · Ausgewogen");
  await vi.waitFor(() => expect(choices.size).toBe(0));
  expect(menu().textContent).toBe("Gemini Helium · Ausgewogen");
  expect(document.body.textContent).toContain("Dieser Chat nutzt dein Google-Konto");
});

test("the notice comes before the first content for a service", async () => {
  noticed = ["chatGpt"];
  stored = talk([QUESTION], { kind: "ai", problem: "limitReached" });
  await show(BOTH, true);
  const heading = () => screen.queryByRole("heading", { name: /^Bevor es mit Google Gemini/ });
  // The offer after a limit, and an ordinary message.
  fireEvent.click(button("Mit Google Gemini weitermachen"));
  await vi.waitFor(() => expect(heading()).not.toBeNull());
  expect(document.body.textContent).toMatch(/geht an Google: deine Nachrichten/);
  expect(screen.queryByRole("textbox")).toBeNull();
  expect(button("Weiter").disabled).toBe(true);
  fireEvent.click(button("Abbrechen"));
  await vi.waitFor(() => expect(heading()).toBeNull());
  fireEvent.click(menu());
  fireEvent.click(radio(/Helium/));
  write("Und jetzt?");
  await vi.waitFor(() => expect(heading()).not.toBeNull());
  fireEvent.click(button("Abbrechen"));
  await vi.waitFor(() => expect(heading()).toBeNull());
  expect(input().value).toBe("Und jetzt?");
  await vi.waitFor(() => expect(button("Senden").disabled).toBe(false));
  expect(events.onRead).not.toHaveBeenCalled();
  expect(called("continue_chat").concat(called("send_message"))).toEqual([]);

  fireEvent.click(button("Senden"));
  await vi.waitFor(() => expect(heading()).not.toBeNull());
  fireEvent.click(button("Verstanden"));
  await vi.waitFor(() => expect(called("send_message").length).toBe(1));
  expect(events.onRead).toHaveBeenCalledExactlyOnceWith("gemini");
  expect(called("send_message")[0][1]).toMatchObject({ choice: HELIUM });
  await vi.waitFor(() => expect(input().value).toBe(""));
  cleanup();

  // A new chat as well.
  stored = null;
  noticed = [];
  await show();
  write("Los.");
  await screen.findByRole("heading", { name: "Bevor es mit ChatGPT losgeht" });
  expect(called("begin_chat")).toEqual([]);
  fireEvent.click(button("Verstanden"));
  await vi.waitFor(() => expect(called("begin_chat").length).toBe(1));
});

test("offers what works after a problem and does nothing by itself", async () => {
  const offers = async (
    problem: AiProblem,
    choice: Choice,
    connected: Service[],
    freeGemini = false,
  ) => {
    cleanup();
    calls = [];
    stored = { ...talk([QUESTION], { kind: "ai", problem }), choice };
    await show(connected, freeGemini);
    const buttons = within(screen.getByRole("alert")).getAllByRole("button");
    return buttons.map((one) => one.textContent).filter((name) => name !== "Verbrauch ansehen");
  };
  const NEON: Choice = { model: "neon", effort: "balanced" };
  const other = "Mit Google Gemini weitermachen";
  expect(await offers("limitReached", ASTRA, BOTH)).toEqual(["Weiter", other]);
  expect(await offers("rateLimited", HELIUM, BOTH)).toEqual(["Weiter", "Mit ChatGPT weitermachen"]);
  expect(await offers("limitReached", HELIUM, ["gemini"])).toEqual(["Weiter", "ChatGPT verbinden"]);
  fireEvent.click(button("ChatGPT verbinden"));
  expect(events.onConnect).toHaveBeenCalledOnce();
  expect(await offers("overloaded", ASTRA, ["chatGpt"])).toEqual(["Weiter"]);
  expect(await offers("tooLong", ASTRA, BOTH)).toEqual(["Weiter"]);
  expect(await offers("modelUnavailable", ASTRA, BOTH))
    .toEqual(["Weiter", "Mit GPT-6.2 Sol weitermachen", other]);
  expect(await offers("billingNeeded", NEON, ["gemini"], true))
    .toEqual(["Weiter", "Mit Gemini Helium weitermachen", "ChatGPT verbinden"]);
  // An own server can be switched off. Without the internet the others are not there either.
  const own: Choice = { model: "own", effort: "balanced" };
  for (const problem of ["unreachable", "noToolCalls", "contextTooSmall"] as const) {
    expect(await offers(problem, own, ["own", "gemini"]))
      .toEqual(["Weiter", other, "ChatGPT verbinden"]);
  }
  expect(await offers("unreachable", ASTRA, BOTH)).toEqual(["Weiter"]);
  expect(await offers("limitReached", ASTRA, ["chatGpt", "own"]))
    .toEqual(["Weiter", "Mit deinem eigenen Modell weitermachen", "Google Gemini verbinden"]);
  const fast = "Mit „Schnell, weniger gründlich“ weitermachen";
  const level = (effort: Choice["effort"]) =>
    offers("effortUnavailable", { ...ASTRA, effort }, BOTH);
  expect(await level("fast")).toEqual(["Weiter", "Mit „Ausgewogen“ weitermachen"]);
  expect(await level("balanced")).toEqual(["Weiter", fast]);
  expect(await level("thorough")).toEqual(["Weiter", "Mit „Ausgewogen“ weitermachen", fast]);
  expect(alert()).toMatch(/erlaubt diese Gründlichkeit mit diesem Modell nicht/);
  expect(called("continue_chat")).toEqual([]);
  fireEvent.click(button(fast));
  await vi.waitFor(() =>
    expect(called("continue_chat").map(([, input]) => input))
      .toEqual([{ chat: 4, choice: { model: "astra", effort: "fast" } }])
  );
});

test("a chat goes on with the other service when its own is not connected any more", async () => {
  stored = talk([QUESTION], { kind: "stopped" });
  await show(["gemini"]);
  await screen.findByText(/läuft mit ChatGPT, und das ist nicht mehr verbunden/);
  expect(input().disabled && button("Weiter").disabled).toBe(true);
  fireEvent.click(button("ChatGPT verbinden"));
  expect(events.onConnect).toHaveBeenCalledOnce();
  fireEvent.click(button("Mit Google Gemini weitermachen"));
  expect(input().disabled || button("Weiter").disabled).toBe(false);
  expect(called("continue_chat")).toEqual([]);
  fireEvent.click(button("Weiter"));
  await vi.waitFor(() =>
    expect(called("continue_chat").map(([, input]) => input)).toEqual([{ chat: 4, choice: HELIUM }])
  );
});

test("says in plain words what the agent did", async () => {
  stored = talk([
    QUESTION,
    { kind: "listed" },
    { kind: "opened", files: ["Globus/a.docx", "b.pdf"], added: [] },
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
    "Gelesen: a.docxb.pdf",
    "An den Dateien gearbeitet",
    "Seiten angesehen: „a.docx“",
    "Freie Bilder gesucht: globe",
    "Bild geholt: Globe.svg",
    expect.stringMatching(/^Die Suche im Internet ist .* nicht verfügbar/),
    "Kostenloser Zugang: ohne Suche im Internet",
    expect.stringMatching(/^Der Chat ist lang geworden/),
    expect.stringMatching(/Gespeichert: Blatt.docx.*nicht geprüft: „Blatt.docx“/),
  ], ["Im Ordner nachgesehen"]]);
  // What was read or saved can be shown. What the agent looked at may not be in a folder yet.
  for (const name of ["b.pdf", "Blatt.docx"]) fireEvent.click(button(name));
  expect(events.onOpenFile.mock.calls).toEqual([["b.pdf"], ["Globus/Blatt.docx"]]);
});

test("opens a file at once that the agent has saved", async () => {
  stored = talk([
    { kind: "opened", files: ["Globus/Quelle.pdf"], added: [] },
    { ...saved, files: ["Globus/Blatt.docx", "Globus/Daten.py"] },
  ]);
  await show();
  const names = screen.getAllByRole("button", { name: /Programm|Ordner/ }).map((one) =>
    one.ariaLabel
  );
  expect(names).toEqual(["In deinem Programm öffnen: Blatt.docx", "Im Ordner zeigen: Daten.py"]);
  fireEvent.click(button(names[0]!));
  expect(called("open_file")).toEqual([["open_file", { class: 7, path: "Globus/Blatt.docx" }]]);
  expect(events.onOpenFile).not.toHaveBeenCalled();
  refusals.open_file = { kind: "noProgram" };
  fireEvent.click(button(names[0]!));
  await vi.waitFor(() => expect(alert()).toMatch(/kein passendes Programm/));
  delete refusals.open_file;
  fireEvent.click(button(names[1]!));
  // Also when the answer is there.
  await act(() => new Promise((resolve) => setTimeout(resolve)));
  expect(alert()).toBeUndefined();
  expect(called("open_file").at(-1)).toEqual([
    "open_file",
    { class: 7, path: "Globus/Daten.py" },
  ]);
});

test("names saved files without a link when their class is gone", async () => {
  stored = talk([saved]);
  render(
    <WithUnsent>
      {(unsent) => (
        <Conversation
          reading={UNREAD}
          unsent={unsent}
          chat={4}
          {...talking(["chatGpt"], false)}
          positions={new Map()}
          onItems={events.onItems}
          classId={null}
          classNames={NAMES}
          onOpenFile={null}
          feedback={events}
        />
      )}
    </WithUnsent>,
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

test("offers a message to Felix as soon as the answer is finished", async () => {
  const suggested = {
    about: "bug",
    text: "Die Tabelle ist zu breit.",
    message: "Die Tabelle ist zu breit. Letzte Schritte: save",
    answer: "open",
  } as const;
  const items: Item[] = [QUESTION, { kind: "suggestedFeedback", ...suggested }];
  stored = working(items, "Hier ist");
  await show();
  expect(screen.queryByText("Soll ich das Felix melden?")).toBeNull();
  act(() => now(talk([...items, agent("Hier ist das Blatt.")])));
  fireEvent.click(button("Ändern"));
  expect(events.onEdit).toHaveBeenCalledWith(4, expect.objectContaining(suggested));
  await act(async () => void await fireEvent.click(button("An Felix senden")));
  expect(called("send_suggested_feedback")).toEqual([["send_suggested_feedback", { chat: 4 }]]);
});
