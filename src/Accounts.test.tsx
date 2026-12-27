import type { Channel } from "@tauri-apps/api/core";
import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import type { Account_Serialize as Account, AiProblem } from "./bindings.ts";
import { App } from "./App.tsx";
import { explainAi } from "./problems.ts";

const NONE: Account = { state: "notConnected" };
const CHATGPT: Account = { state: "connected", email: "lehrkraft@example.org", free: false };
const GEMINI: Account = { state: "connected", email: null, free: false };
const FREE: Account = { ...GEMINI, free: true };

type Command = "ai_accounts" | "sign_in_chatgpt" | "connect_gemini" | "disconnect_ai" | "open_page";

let accounts: { chatGpt: Account; gemini: Account };
let calls: [string, unknown][];
let answers: Partial<Record<Command, () => unknown>>;
const fail = (problem: AiProblem) => () => Promise.reject(problem);

beforeEach(() => {
  accounts = { chatGpt: NONE, gemini: NONE };
  calls = [];
  answers = {};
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
          noticed: [],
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
  expect(notice).toMatch(/geht an Google: deine Nachrichten.*die Termine und Stunden der Klasse/);
  expect(notice).toContain("Suchanfragen im Internet");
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
      "die Termine und Stunden der Klasse",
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
  expect(called("cancel_sign_in")).toHaveLength(1);
  finish("cancelled");
  await screen.findByRole("button", { name: "Weiter mit ChatGPT" });
  expect(screen.queryByRole("alert")).toBeNull();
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
  accounts = { chatGpt: CHATGPT, gemini: GEMINI };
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
  accounts = { chatGpt: { state: "unreadable" }, gemini: NONE };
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
