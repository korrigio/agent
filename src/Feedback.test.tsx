import type { Channel } from "@tauri-apps/api/core";
import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import {
  act,
  cleanup,
  createEvent,
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { App } from "./App.tsx";
import type { Drag, FeedbackProblem } from "./bindings.ts";
import { explainFeedback } from "./problems.ts";

const PICTURE = "data:image/png;base64,AA";
const WORDS = "Das Arbeitsblatt hat einen Fehler.";

let calls: [string, Record<string, unknown>][];
/** What the app answers to these commands. An error is a refusal. */
let answers: Record<string, () => unknown>;
/** Everybody who asked for files over the window, the last one last. The app tells only this one. */
let drags: ((step: Drag) => void)[];

const refuse = (problem: FeedbackProblem) => () => Promise.reject(problem);
const callsOf = (name: string) => calls.filter(([command]) => command === name);

beforeEach(() => {
  calls = [];
  answers = {};
  drags = [];
  Element.prototype.scrollIntoView = () => Promise.resolve();
  vi.spyOn(console, "error").mockImplementation(() => {});
  mockIPC((command, input) => {
    const given = input as Record<string, unknown>;
    calls.push([command, given]);
    if (answers[command]) return answers[command]();
    switch (command) {
      case "list_classes":
      case "missing_folders":
        return [];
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
      case "watch_chats":
        return (given.list as Channel<unknown>).onmessage([]);
      case "read_upcoming":
        return { today: "2027-01-11", lessons: [], exams: [], dates: [], over: [] };
      case "speech_download":
        return { isReady: false, size: 1 };
      case "watch_drops":
        drags.push((step) => (given.drag as Channel<Drag>).onmessage(step));
        return null;
      case "window_shape":
        return { maximized: false, fullscreen: false };
      default:
        return null;
    }
  });
});

afterEach(() => {
  cleanup();
  clearMocks();
  vi.restoreAllMocks();
});

const press = (name: string) => fireEvent.click(screen.getByRole("button", { name }));
const panel = () => screen.getByRole("dialog", { name: "Nachricht an Felix" });
const field = (name: RegExp) => screen.getByRole<HTMLInputElement>("textbox", { name });
const write = (name: RegExp, value: string) => fireEvent.change(field(name), { target: { value } });
const settle = () => act(async () => void await new Promise((done) => setTimeout(done)));

/** Opens the panel on the start page. */
async function open() {
  render(<App />);
  await screen.findByRole("textbox", { name: "Nachricht" });
  press("Feedback");
  await settle();
}

function fillIn() {
  fireEvent.click(screen.getByRole("radio", { name: "Vorschlag" }));
  fireEvent.change(within(panel()).getByRole("textbox", { name: "Nachricht" }), {
    target: { value: WORDS },
  });
  write(/E-Mail/, "a@schule.de");
}
const written = () =>
  within(panel()).getByRole<HTMLTextAreaElement>("textbox", { name: "Nachricht" }).value;

test("sends what the teacher has written and nothing else, and then it is gone", async () => {
  await open();
  expect(panel().textContent).toContain("geht an den Server von Korrigio");
  const kinds = screen.getAllByRole("radio").map((one) => one.closest("label")!.textContent);
  expect(kinds).toEqual(["Fehler", "Vorschlag", "Lob", "Sonstiges"]);
  fillIn();
  press("Absenden");
  expect(await screen.findByText("Danke für deine Nachricht!")).toBeTruthy();
  expect(callsOf("send_feedback").map(([, { feedback }]) => feedback)).toEqual([
    { kind: "suggestion", message: WORDS, email: "a@schule.de", picture: null },
  ]);
  press("Schließen");
  press("Feedback");
  expect(written()).toBe("");
  expect(field(/E-Mail/).value).toBe("");
  expect(screen.getByRole<HTMLInputElement>("radio", { name: "Vorschlag" }).checked).toBe(false);
});

test("asks first what it is about", async () => {
  await open();
  press("Absenden");
  expect((await screen.findByRole("alert")).textContent).toBe(
    "Wähle bitte aus, worum es geht.",
  );
  expect(callsOf("send_feedback")).toEqual([]);
});

test("what was written stays after every refusal and when the panel is closed", async () => {
  await open();
  fillIn();
  const problems: FeedbackProblem[] = [
    "offline",
    "tooMany",
    "unavailable",
    "refused",
    "emailInvalid",
    "tooShort",
    "pictureTooLarge",
  ];
  for (const problem of problems) {
    answers.send_feedback = refuse(problem);
    press("Absenden");
    await waitFor(() =>
      expect(screen.getByRole("alert").textContent).toBe(explainFeedback(problem))
    );
    expect(written()).toBe(WORDS);
  }
  press("Schließen");
  expect(screen.queryByRole("dialog")).toBeNull();
  press("Feedback");
  expect(written()).toBe(WORDS);
  expect(field(/E-Mail/).value).toBe("a@schule.de");
  delete answers.send_feedback;
  press("Absenden");
  expect(await screen.findByText("Danke für deine Nachricht!")).toBeTruthy();
});

test("sends once, also when the panel is closed meanwhile", async () => {
  let arrive = () => {};
  answers.send_feedback = () => new Promise<null>((done) => arrive = () => done(null));
  await open();
  fillIn();
  press("Absenden");
  await screen.findByText("Deine Nachricht wird gesendet …");
  fireEvent.submit(panel().querySelector("form")!);
  press("Schließen");
  press("Feedback");
  expect(written()).toBe(WORDS);
  act(() => arrive());
  expect(await screen.findByText("Danke für deine Nachricht!")).toBeTruthy();
  expect(callsOf("send_feedback")).toHaveLength(1);
});

test("a screenshot is only made after a click, without the panel, and can be removed", async () => {
  let wasUnseen = false;
  answers.take_screenshot = () => {
    wasUnseen = panel().classList.contains("unseen");
    return PICTURE;
  };
  await open();
  expect(callsOf("take_screenshot")).toEqual([]);
  press("Screenshot");
  const shown = await screen.findByRole<HTMLImageElement>("img", { name: /Das Bild/ });
  expect(wasUnseen).toBe(true);
  expect(panel().classList.contains("unseen")).toBe(false);
  expect(shown.src).toBe(PICTURE);
  expect(panel().textContent).toContain("zum Beispiel Namen von Schülern");
  // The button that had the keyboard is gone, and the other one takes its place.
  expect(document.activeElement).toBe(screen.getByRole("button", { name: "Bild entfernen" }));
  fillIn();
  press("Bild entfernen");
  expect(screen.queryByRole("img", { name: /Das Bild/ })).toBeNull();
  expect(document.activeElement).toBe(screen.getByRole("button", { name: "Screenshot" }));
  press("Absenden");
  await screen.findByText("Danke für deine Nachricht!");
  expect(callsOf("send_feedback")[0][1]).toMatchObject({ feedback: { picture: null } });
});

test("the panel comes back when there is no screenshot", async () => {
  answers.take_screenshot = refuse("noScreenshot");
  await open();
  press("Screenshot");
  expect((await screen.findByRole("alert")).textContent).toBe(explainFeedback("noScreenshot"));
  expect(panel().classList.contains("unseen")).toBe(false);
});

test("takes a chosen and a pasted picture, and says what is wrong with it", async () => {
  answers.add_feedback_picture = refuse("notAPicture");
  await open();
  press("Bild auswählen");
  expect((await screen.findByRole("alert")).textContent).toBe(explainFeedback("notAPicture"));
  // The teacher has closed the dialog of the system.
  answers.add_feedback_picture = () => null;
  press("Bild auswählen");
  await waitFor(() => expect(screen.queryByRole("alert")).toBeNull());

  answers.add_feedback_picture = () => PICTURE;
  const paste = (types: string[]) => {
    const target = within(panel()).getByRole("textbox", { name: "Nachricht" });
    const event = createEvent.paste(target, { clipboardData: { types } });
    fireEvent(target, event);
    return event.defaultPrevented;
  };
  expect(paste(["text/plain"])).toBe(false);
  expect(paste(["Files"])).toBe(true);
  await screen.findByRole("img", { name: /Das Bild/ });
  expect(panel().textContent).not.toContain("Namen von Schülern");
  expect(callsOf("add_feedback_picture").map(([, { source }]) => source)).toEqual([
    "dialog",
    "dialog",
    "clipboard",
  ]);
  fillIn();
  press("Absenden");
  await screen.findByText("Danke für deine Nachricht!");
  expect(callsOf("send_feedback")[0][1]).toMatchObject({ feedback: { picture: PICTURE } });
});

test("takes a dropped picture, and afterwards files go to the message again", async () => {
  answers.add_feedback_picture = () => PICTURE;
  await open();
  const ofPanel = drags.length - 1;
  act(() => drags[ofPanel]("over"));
  expect(within(panel()).getByText("Loslassen, um das Bild hinzuzufügen")).toBeTruthy();
  act(() => drags[ofPanel]("dropped"));
  await screen.findByRole("img", { name: /Das Bild/ });
  expect(callsOf("add_feedback_picture")).toHaveLength(1);
  expect(callsOf("add_files")).toEqual([]);

  press("Schließen");
  await settle();
  expect(drags.length).toBe(ofPanel + 2);
  answers.add_files = () => ({ files: [], refused: [] });
  act(() => drags.at(-1)!("dropped"));
  await settle();
  expect(callsOf("add_files")).toHaveLength(1);
  expect(callsOf("add_feedback_picture")).toHaveLength(1);
});
