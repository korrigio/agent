import type { Channel } from "@tauri-apps/api/core";
import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import type {
  Account_Serialize as Account,
  Accounts_Serialize as Accounts,
  AiProblem,
  Service,
} from "./bindings.ts";
import { App } from "./App.tsx";
import { explainAi } from "./problems.ts";

const NONE: Account = { state: "notConnected" };
const CHATGPT: Account = { state: "connected", email: "lehrkraft@example.org", free: false };
const GROK: Account = { state: "connected", email: "abo@example.org", free: false };
const GEMINI: Account = { state: "connected", email: null, free: false };
const FREE: Account = { ...GEMINI, free: true };

type Command =
  | "ai_accounts"
  | "own_models"
  | "connect_own"
  | "sign_in_chatgpt"
  | "sign_in_grok"
  | "connect_gemini"
  | "disconnect_ai"
  | "open_page";

let accounts: Accounts;
let calls: [string, unknown][];
let answers: Partial<Record<Command, () => unknown>>;
let noticed: Service[];
const fail = (problem: AiProblem) => () => Promise.reject(problem);

beforeEach(() => {
  accounts = { chatGpt: NONE, gemini: NONE, grok: NONE, own: NONE, ownModel: null };
  calls = [];
  answers = {};
  noticed = [];
  mockIPC((command, input) => {
    calls.push([command, input]);
    if (command in answers) return answers[command as Command]?.();
    switch (command) {
      case "ai_accounts":
        return structuredClone(accounts);
      case "missing_folders":
        return [];
      case "list_classes":
        return [];
      case "read_settings":
        return {
          introduced: true,
          newChats: null,
          noticed,
          wording: "short",
          tabs: [],
          openTab: null,
        };
      case "watch_chats":
        return (input as { list: Channel<unknown[]> }).list.onmessage([]);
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

/** The start page, which needs an AI. */
const show = () => render(<App />);
async function showSettings() {
  show();
  fireEvent.click(await screen.findByRole("button", { name: "Einstellungen" }));
  await heading("Einstellungen");
}
const called = (command: string) => calls.filter(([name]) => name === command);
const click = (name: string) => fireEvent.click(screen.getByRole("button", { name }));
const toStart = () => fireEvent.click(screen.getByRole("tab", { name: "Startseite" }));
const card = (name: string) => within(screen.getByRole("region", { name }));
const heading = (name: string) => screen.findByRole("heading", { name });
const message = () => vi.waitFor(() => screen.getByRole("alert").textContent);

const key = () => screen.getByLabelText<HTMLInputElement>("Gemini-Schlüssel");
function enterKey(value: string) {
  fireEvent.change(key(), { target: { value } });
  click("Verbinden");
}

test("asks for an AI first and says once where the content goes", async () => {
  show();
  await heading("Verbinde eine KI");
  expect(screen.queryByRole("textbox", { name: "Nachricht" })).toBeNull();
  expect(screen.getByRole<HTMLButtonElement>("button", { name: "Verbinden" }).disabled).toBe(true);
  expect(key().type).toBe("password");

  answers.connect_gemini = () => {
    accounts.gemini = GEMINI;
    return GEMINI;
  };
  enterKey("new-key");
  await heading("Google Gemini ist verbunden");
  expect(called("connect_gemini")).toEqual([["connect_gemini", { key: "new-key" }]]);
  const notice = screen.getByRole("region", { name: "Hinweis" }).textContent;
  expect(notice).toMatch(
    /geht an Google: deine Nachrichten.*die Klasse oder den Bereich.*die Termine daraus, was du dafür zu erledigen hast, die Stunden der Klasse/,
  );
  expect(notice).toContain("Suchanfragen im Internet");
  expect(notice).toContain("Schuljahrespläne aller deiner Klassen und Bereiche");
  expect(notice).toContain("Google berechnet dir");

  click("Verstanden");
  await heading("Was möchtest du vorbereiten?");
  expect(screen.getByText(/^Dieser Chat nutzt dein Google-Konto mit Abrechnung/)).toBeDefined();
  click("Einstellungen");
  await heading("Einstellungen");
  expect(card("Google Gemini").getByText("Verbunden.")).toBeDefined();
  expect(card("Google Gemini").queryByText(/kostenlosen Zugang/)).toBeNull();
  toStart();
  await heading("Was möchtest du vorbereiten?");
});

test("says what the free plan of Google cannot do", async () => {
  show();
  await heading("Verbinde eine KI");
  answers.connect_gemini = () => {
    accounts.gemini = FREE;
    return FREE;
  };
  enterKey("free-key");
  await heading("Google Gemini ist verbunden");
  const notice = screen.getByRole("region", { name: "Hinweis" }).textContent;
  for (
    const part of [
      "die Termine daraus, was du dafür zu erledigen hast, die Stunden der Klasse",
      "In einem Chat ohne Klasse gehören dazu die Namen, Termine, Stunden",
      "nicht im Internet suchen",
      "Tageslimit",
      "ganze Unterrichtsstunde",
      "ChatGPT",
    ]
  ) {
    expect(notice).toContain(part);
  }
  expect(notice).not.toContain("Suchanfragen");
  expect(notice).not.toContain("berechnet");
  click("Verstanden");
  await heading("Was möchtest du vorbereiten?");
  expect(screen.getByText(/^Dieser Chat nutzt deinen kostenlosen Zugang/)).toBeDefined();
  click("Einstellungen");
  await heading("Einstellungen");
  expect(card("Google Gemini").getByText(/kostenlosen Zugang/)).toBeDefined();
});

test("explains why a key was refused and keeps it in the field", async () => {
  accounts.chatGpt = CHATGPT;
  await showSettings();
  answers.connect_gemini = fail("billingNeeded");
  enterKey("free-key");
  expect(await message()).toBe(explainAi("billingNeeded"));
  expect(key().value).toBe("free-key");

  answers.connect_gemini = () => {
    accounts.gemini = GEMINI;
    return GEMINI;
  };
  click("Verbinden");
  await heading("Google Gemini ist verbunden");
  click("Verstanden");
  await heading("Einstellungen");
  expect(card("ChatGPT").getByText(/^Verbunden als/)).toBeDefined();
  expect(card("Google Gemini").getByText("Verbunden.")).toBeDefined();
});

test("waits for the browser, shows the address and can be cancelled", async () => {
  let finish: (problem: AiProblem) => void = () => {};
  answers.sign_in_chatgpt = () => new Promise((_, reject) => finish = reject);
  show();
  await heading("Verbinde eine KI");
  click("Weiter mit ChatGPT");
  expect(screen.getByRole("status").textContent).toContain("Melde dich im Browser an");
  const { address } = called("sign_in_chatgpt")[0][1] as { address: { id: number } };
  // What Tauri does when Rust sends something through the channel.
  const { __TAURI_INTERNALS__: tauri } = globalThis as unknown as {
    __TAURI_INTERNALS__: { runCallback: (id: number, data: unknown) => void };
  };
  tauri.runCallback(address.id, { index: 0, message: "https://auth.openai.com/x" });
  const field = await screen.findByLabelText<HTMLInputElement>(/Kein Browser offen/);
  expect(field.value).toBe("https://auth.openai.com/x");

  click("Abbrechen");
  expect(called("cancel_connecting")).toHaveLength(1);
  finish("cancelled");
  await screen.findByRole("button", { name: "Weiter mit ChatGPT" });
  expect(screen.queryByRole("alert")).toBeNull();
});

test("signs in with Grok with a code and says what the provider may do with the content", async () => {
  let finish: (problem: AiProblem) => void = () => {};
  answers.sign_in_grok = () => new Promise((_, reject) => finish = reject);
  show();
  await heading("Verbinde eine KI");
  expect(card("Grok").getByText(/Das ist experimentell/)).toBeDefined();
  click("Weiter mit Grok");
  const { code } = called("sign_in_grok")[0][1] as { code: { id: number } };
  const { __TAURI_INTERNALS__: tauri } = globalThis as unknown as {
    __TAURI_INTERNALS__: { runCallback: (id: number, data: unknown) => void };
  };
  const address = "https://accounts.x.ai/oauth2/device?user_code=4FAN-GG6W";
  tauri.runCallback(code.id, { index: 0, message: { code: "4FAN-GG6W", address } });
  expect(await card("Grok").findByText("4FAN-GG6W")).toBeDefined();
  expect(card("Grok").getByLabelText<HTMLInputElement>(/Kein Browser offen/).value).toBe(address);
  // Only this service waits.
  expect(card("ChatGPT").getByRole("button", { name: "Weiter mit ChatGPT" })).toBeDefined();
  click("Abbrechen");
  expect(called("cancel_connecting")).toHaveLength(1);
  finish("cancelled");
  await screen.findByRole("button", { name: "Weiter mit Grok" });
  expect(screen.queryByRole("alert")).toBeNull();

  answers.sign_in_grok = () => {
    accounts.grok = GROK;
    return null;
  };
  click("Weiter mit Grok");
  await heading("Grok ist verbunden");
  const notice = screen.getByRole("region", { name: "Hinweis" }).textContent;
  expect(notice).toMatch(
    /geht an SpaceXSI, den Anbieter von Grok: deine Nachrichten.*Suchanfragen im Internet/,
  );
  expect(notice).toMatch(/trainieren, solange du das nicht ausschaltest.*„Improve the Model“/);
  click("grok.com öffnen");
  await vi.waitFor(() => expect(called("open_page").at(-1)?.[1]).toEqual({ page: "grok" }));
  click("Verstanden");
  await heading("Was möchtest du vorbereiten?");
  // A new teacher begins with the recommended model and its level.
  expect(screen.getByRole("button", { name: /^Modell und Gründlichkeit/ }).textContent).toBe(
    "Grok 4.6 · Ausgewogen",
  );
  expect(screen.getByText(/^Dieser Chat nutzt dein Grok-Abo/)).toBeDefined();
  expect(screen.queryByRole("button", { name: "Verbrauch ansehen" })).toBeNull();
});

test("says when the end of the sign-in with Grok was not confirmed, without the settings of ChatGPT", async () => {
  accounts = { chatGpt: CHATGPT, gemini: NONE, grok: GROK, own: NONE, ownModel: null };
  await showSettings();
  answers.disconnect_ai = () => {
    accounts.grok = NONE;
    return false;
  };
  fireEvent.click(card("Grok").getByRole("button", { name: "Trennen" }));
  expect(await message()).toContain(
    "Hier ist Grok getrennt, aber der Anbieter hat das nicht bestätigt",
  );
  expect(screen.queryByRole("button", { name: "Einstellungen öffnen" })).toBeNull();
});

test("explains why a sign-in failed", async () => {
  answers.sign_in_chatgpt = fail("notEligible");
  show();
  await heading("Verbinde eine KI");
  click("Weiter mit ChatGPT");
  expect(await message()).toBe(explainAi("notEligible"));
});

test("offers a new sign-in when the old one has expired, without the notice", async () => {
  accounts.chatGpt = { state: "expired", email: "lehrkraft@example.org" };
  show();
  await heading("Verbinde eine KI");
  expect(card("ChatGPT").getByText(/als lehrkraft@example.org ist abgelaufen/)).toBeDefined();
  expect(card("ChatGPT").getByRole("button", { name: "Trennen" })).toBeDefined();
  answers.sign_in_chatgpt = () => {
    accounts.chatGpt = CHATGPT;
    return null;
  };
  click("Weiter mit ChatGPT");
  await heading("Was möchtest du vorbereiten?");
});

test("disconnects and says when OpenAI did not confirm it", async () => {
  accounts = { chatGpt: CHATGPT, gemini: GEMINI, grok: NONE, own: NONE, ownModel: null };
  await showSettings();
  for (const name of ["ChatGPT", "Google Gemini"]) {
    fireEvent.click(card(name).getByRole("button", { name: "Verbrauch ansehen" }));
  }
  expect(called("open_page").map(([, input]) => input)).toEqual([
    { page: "chatGptUsage" },
    { page: "geminiUsage" },
  ]);
  answers.disconnect_ai = () => {
    accounts.chatGpt = NONE;
    return false;
  };
  fireEvent.click(card("ChatGPT").getByRole("button", { name: "Trennen" }));
  expect(await message()).toContain("OpenAI hat das nicht bestätigt");
  expect(called("disconnect_ai")).toEqual([["disconnect_ai", { service: "chatGpt" }]]);
  click("Einstellungen öffnen");
  expect(called("open_page")).toHaveLength(3);

  answers.disconnect_ai = () => {
    accounts.gemini = NONE;
    return true;
  };
  fireEvent.click(card("Google Gemini").getByRole("button", { name: "Trennen" }));
  await screen.findByLabelText("Gemini-Schlüssel");
  expect(screen.queryByRole("alert")).toBeNull();
  toStart();
  await heading("Verbinde eine KI");
});

test("never shows an unreadable key store as no account", async () => {
  accounts = {
    chatGpt: { state: "unreadable" },
    gemini: NONE,
    grok: NONE,
    own: NONE,
    ownModel: null,
  };
  show();
  await heading("Verbinde eine KI");
  expect(card("ChatGPT").getByText(/lässt sich nicht lesen/)).toBeDefined();
  expect(screen.queryByRole("button", { name: "Weiter mit ChatGPT" })).toBeNull();
  answers.disconnect_ai = fail("keyStore");
  click("Zugang entfernen");
  expect(await message()).toBe(explainAi("keyStore"));
  accounts.chatGpt = CHATGPT;
  click("Noch einmal versuchen");
  await heading("Was möchtest du vorbereiten?");
});

test("says when a page does not open and when the accounts cannot be read again", async () => {
  answers.open_page = fail("noBrowser");
  show();
  await heading("Verbinde eine KI");
  click("Schlüssel bei Google erstellen");
  expect(await message()).toBe(explainAi("noBrowser"));
  answers.connect_gemini = fail("keyRejected");
  answers.ai_accounts = fail("failed");
  enterKey("key");
  await screen.findByText(explainAi("failed"));
  await screen.findByText(explainAi("keyRejected"));
});

test("says in the settings that the accounts cannot be read again", async () => {
  accounts.chatGpt = CHATGPT;
  await showSettings();
  answers.connect_gemini = () => {
    answers.ai_accounts = fail("failed");
    return GEMINI;
  };
  enterKey("new-key");
  await heading("Google Gemini ist verbunden");
  click("Verstanden");
  await heading("Einstellungen");
  expect(await message()).toBe(explainAi("failed"));
});

/** The next reading of the accounts waits until the returned function is called. It gives what is known now. */
function holdAccounts() {
  const known = structuredClone(accounts);
  let finish = () => {};
  answers.ai_accounts = () => new Promise((resolve) => (finish = () => resolve(known)));
  return () => finish();
}

test("says what it waits for while the computer asks for a password", async () => {
  accounts.chatGpt = CHATGPT;
  const unlock = holdAccounts();
  show();
  await screen.findByText(/wartet auf den Passwortspeicher/);
  // Another page does not make it ask a second time.
  click("Einstellungen");
  await heading("Einstellungen");
  // Another point of the settings says it too, but only the open one is shown.
  expect(screen.getByRole("status").textContent).toMatch(/wartet auf den Passwortspeicher/);
  click("Modell und Gründlichkeit");
  expect(screen.getByRole("status").textContent).toMatch(/wartet auf den Passwortspeicher/);
  expect(screen.queryByText(/^Verbinde zuerst eine KI/)).toBeNull();
  toStart();
  expect(called("ai_accounts")).toHaveLength(1);
  unlock();
  await heading("Was möchtest du vorbereiten?");
  expect(screen.queryByRole("status")).toBeNull();
});

test("what was read before a change does not bring an account back", async () => {
  accounts.gemini = GEMINI;
  await showSettings();
  await vi.waitFor(() => expect(called("ai_accounts")).toHaveLength(2));
  const finishOld = holdAccounts();
  click("So funktioniert's");
  click("Einstellungen");
  await vi.waitFor(() => expect(called("ai_accounts")).toHaveLength(3));
  delete answers.ai_accounts;
  accounts.gemini = NONE;
  fireEvent.click(card("Google Gemini").getByRole("button", { name: "Trennen" }));
  await screen.findByLabelText("Gemini-Schlüssel");
  await act(() => Promise.resolve(finishOld()));
  expect(key()).toBeDefined();
});

test("says so when the accounts cannot be read at all", async () => {
  answers.ai_accounts = fail("failed");
  show();
  expect(await message()).toBe(explainAi("failed"));
});

test("shows where the content goes even when the teacher has left the page of the sign-in", async () => {
  let finish = () => {};
  answers.sign_in_chatgpt = () => new Promise<null>((resolve) => (finish = () => resolve(null)));
  show();
  await heading("Verbinde eine KI");
  click("Weiter mit ChatGPT");
  click("So funktioniert's");
  await heading("So funktioniert's");
  accounts.chatGpt = CHATGPT;
  finish();
  await heading("ChatGPT ist verbunden");
  click("Verstanden");
  await heading("So funktioniert's");
});

const OWN = {
  address: "http://localhost:11434/v1",
  model: "ministral-3:14b",
  context: 32_000,
  pictures: true,
};

/** Enters the address, searches the models and chooses one. */
async function chooseOwnModel(address: string) {
  fireEvent.click(await screen.findByText("Eigenes Modell einrichten"));
  fireEvent.change(screen.getByLabelText("Adresse des Servers"), { target: { value: address } });
  click("Modelle suchen");
  fireEvent.click(await screen.findByRole("combobox", { name: /Modell wählen$/ }));
  fireEvent.click(screen.getByRole("option", { name: OWN.model }));
}

test("connects an own model and says where the content goes", async () => {
  answers.own_models = () => [OWN.model, "qwen"];
  show();
  await heading("Verbinde eine KI");
  await chooseOwnModel("localhost:11434");
  const connect = () =>
    screen.getByRole<HTMLButtonElement>("button", { name: "Ausprobieren und verbinden" });
  const context = screen.getByLabelText("Kontextlänge in Token");
  fireEvent.change(context, { target: { value: "8000" } });
  expect(connect().disabled).toBe(true);
  fireEvent.change(context, { target: { value: "32000" } });

  answers.connect_own = fail("contextTooSmall");
  fireEvent.click(connect());
  expect(await message()).toBe(explainAi("contextTooSmall"));
  // What the teacher has entered is still there for the next try.
  answers.connect_own = () => {
    Object.assign(accounts, { own: GEMINI, ownModel: OWN });
    return null;
  };
  fireEvent.click(connect());
  await heading("Eigenes Modell ist verbunden");
  expect(called("connect_own")[1][1]).toEqual({
    server: { address: "localhost:11434", key: "" },
    model: OWN.model,
    context: 32_000,
  });
  const notice = screen.getByRole("region", { name: "Hinweis" }).textContent;
  expect(notice).toContain(`geht an ${OWN.address}: deine Nachrichten`);
  expect(notice).toContain("Diese Adresse gehört zu deinem Computer");
  expect(notice).not.toContain("Suchanfragen");

  click("Verstanden");
  await heading("Was möchtest du vorbereiten?");
  expect(screen.getByText(/^Dieser Chat nutzt dein eigenes Modell/)).toBeDefined();
  expect(screen.queryByRole("button", { name: "Verbrauch ansehen" })).toBeNull();
  click("Modell und Gründlichkeit: Eigenes Modell");
  expect(screen.getByText(OWN.model)).toBeDefined();
  // Its thoroughness is not set here.
  expect(screen.queryByRole("group", { name: "Gründlichkeit" })).toBeNull();
});

test("says about an own server what the teacher has to know, each time that one is connected", async () => {
  const address = "http://ki.schule.example/v1";
  Object.assign(accounts, {
    own: GEMINI,
    ownModel: { ...OWN, address, pictures: false },
  });
  noticed = ["own"];
  await showSettings();
  const own = card("Eigenes Modell");
  expect(own.getByText(/^Wer diesen Server betreibt/).textContent).toContain("nicht verschlüsselt");
  expect(own.getByText(/^Im Internet suchen/).textContent).toContain("sieht auch keine Bilder");

  answers.disconnect_ai = () => {
    Object.assign(accounts, { own: NONE, ownModel: null });
    return true;
  };
  fireEvent.click(own.getByRole("button", { name: "Trennen" }));
  answers.own_models = () => [OWN.model, "qwen"];
  await chooseOwnModel("https://anbieter.example");
  answers.connect_own = () => {
    Object.assign(accounts, { own: GEMINI, ownModel: OWN });
    return null;
  };
  click("Ausprobieren und verbinden");
  await heading("Eigenes Modell ist verbunden");
  // They have read about another server. Until they have read about this one, nothing goes there.
  toStart();
  fireEvent.change(await screen.findByLabelText("Nachricht"), { target: { value: "Idee" } });
  click("Senden");
  await heading("Bevor es mit deinem eigenen Modell losgeht");
  expect(screen.getByRole("region", { name: "Hinweis" }).textContent).toContain(OWN.address);
  expect(called("begin_chat")).toEqual([]);
  click("Verstanden");
  await vi.waitFor(() => expect(called("begin_chat")).toHaveLength(1));
});

test("an own server without a list of models, or without an answer", async () => {
  show();
  await heading("Verbinde eine KI");
  fireEvent.click(await screen.findByText("Eigenes Modell einrichten"));
  const address = screen.getByLabelText("Adresse des Servers");
  fireEvent.change(address, { target: { value: "localhost:1" } });
  answers.own_models = fail("addressInvalid");
  click("Modelle suchen");
  expect(await message()).toBe(explainAi("addressInvalid"));
  answers.own_models = () => [];
  click("Modelle suchen");
  const name = await screen.findByLabelText(/^Der Server nennt keine Modelle/);
  expect(screen.queryByRole("alert")).toBeNull();
  fireEvent.change(name, { target: { value: "mein-modell" } });
  let stop = (_problem: AiProblem) => {};
  answers.connect_own = () => new Promise((_, reject) => stop = reject);
  click("Ausprobieren und verbinden");
  expect(called("connect_own")[0][1]).toMatchObject({ model: "mein-modell" });
  click("Abbrechen");
  expect(called("cancel_connecting")).toHaveLength(1);
  act(() => stop("cancelled"));
  // Stopping needs no explanation, and another address needs another search.
  await vi.waitFor(() => expect(screen.queryByRole("button", { name: "Abbrechen" })).toBeNull());
  expect(screen.queryByRole("alert")).toBeNull();
  fireEvent.change(address, { target: { value: "localhost:2" } });
  expect(screen.getByRole("button", { name: "Modelle suchen" })).toBeDefined();
});
