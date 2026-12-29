import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import type { FeedbackAnswer, Item_Serialize as Item } from "./bindings.ts";
import { FeedbackPanel, useFeedback } from "./Feedback.tsx";
import { Items } from "./Items.tsx";
import { agent } from "./testChat.ts";

const TEXT = "Die Tabelle läuft über den Rand.";
const MESSAGE = `Vom Agenten vorgeschlagen\n\n${TEXT}\n\nLetzte Schritte: run_python (ValueError)`;

const suggested = (answer: FeedbackAnswer = "open"): Item => ({
  kind: "suggestedFeedback",
  about: "bug",
  text: TEXT,
  message: MESSAGE,
  answer,
});
const asked = (text: string): Item => ({
  kind: "teacher",
  origin: null,
  text,
  places: [],
  files: [],
});
const ANSWERED = [asked("Mach ein Blatt."), suggested(), agent("Hier ist es.")];

let calls: [string, unknown][];
let refusals: Record<string, unknown>;

beforeEach(() => {
  calls = [];
  refusals = {};
  Element.prototype.scrollIntoView = () => Promise.resolve();
  vi.spyOn(console, "error").mockImplementation(() => {});
  mockIPC((command, input) => {
    calls.push([command, input]);
    return refusals[command] ? Promise.reject(refusals[command]) : null;
  });
});

afterEach(() => {
  cleanup();
  clearMocks();
  vi.restoreAllMocks();
});

function Shown({ items, isWorking }: { items: Item[]; isWorking?: boolean }) {
  const feedback = useFeedback();
  return (
    <>
      <Items
        items={items}
        isWorking={isWorking}
        feedback={{ chat: 4, onEdit: feedback.edit, onAnswered: feedback.forget }}
        onOpenFile={null}
        onOpenLink={() => {}}
      />
      <button type="button" onClick={feedback.open}>Feedback</button>
      {feedback.isOpen && <FeedbackPanel feedback={feedback} />}
    </>
  );
}

const sentCalls = () => calls.filter(([command]) => command !== "watch_drops");
const card = () => screen.queryByRole("region", { name: "Soll ich das Felix melden?" });
const press = (name: string) =>
  act(async () => void await fireEvent.click(screen.getByRole("button", { name })));
const message = () => screen.getByRole<HTMLTextAreaElement>("textbox", { name: "Nachricht" });

test("one click sends what the agent has suggested, and nothing else goes to the app", async () => {
  render(<Shown items={ANSWERED} />);
  await press("An Felix senden");
  expect(calls).toEqual([["send_suggested_feedback", { chat: 4 }]]);
  expect(screen.getByRole("status").textContent).toBe("Danke, deine Meldung ist bei Felix.");
  expect(card()).toBeNull();
});

test("stands below the finished answer, and before the next message", () => {
  const { rerender, container } = render(<Shown items={ANSWERED} isWorking />);
  expect(card()).toBeNull();
  const places = () =>
    [...container.querySelectorAll<HTMLElement>("[data-item]")].map((one) => one.dataset.item);
  rerender(<Shown items={ANSWERED} />);
  expect(places()).toEqual(["0", "2", "1"]);
  rerender(<Shown items={[...ANSWERED, asked("Danke.")]} isWorking />);
  expect(places()).toEqual(["0", "2", "1", "3"]);
});

test("shows everything that is sent", async () => {
  render(<Shown items={ANSWERED} />);
  expect(card()!.textContent).toContain(TEXT);
  expect(card()!.textContent).not.toContain("run_python");
  await press("Ansehen");
  expect(card()!.querySelector(".whole > p")!.textContent).toBe(MESSAGE);
  await press("Schließen");
  expect(card()!.textContent).not.toContain("run_python");
});

test("stays when it could not be sent", async () => {
  refusals.send_suggested_feedback = "offline";
  render(<Shown items={ANSWERED} />);
  await press("An Felix senden");
  expect(screen.getByRole("alert").textContent).toMatch(/Internet/);
  expect(card()).not.toBeNull();
});

test("goes away when the teacher does not want it", async () => {
  const { rerender } = render(<Shown items={ANSWERED} />);
  await press("Nein");
  expect(calls).toEqual([["answer_feedback", { chat: 4, answer: "declined" }]]);
  rerender(<Shown items={[suggested("declined")]} />);
  expect(card()).toBeNull();
  expect(screen.queryByRole("status")).toBeNull();
  rerender(<Shown items={[suggested("sent")]} />);
  expect(screen.getByRole("status").textContent).toMatch(/^Danke/);
});

test("can be changed in the panel, which tells the chat that it was sent", async () => {
  render(<Shown items={ANSWERED} />);
  await press("Ändern");
  expect(message().value).toBe(MESSAGE);
  expect(screen.getByRole<HTMLInputElement>("radio", { name: "Fehler" }).checked).toBe(true);

  // What the teacher has changed is still there when they come back.
  fireEvent.change(message(), { target: { value: `${MESSAGE} Immer.` } });
  await press("Schließen");
  await press("Ändern");
  expect(message().value).toBe(`${MESSAGE} Immer.`);

  await press("Absenden");
  const sent = { kind: "bug", message: `${MESSAGE} Immer.`, email: "", picture: null };
  expect(sentCalls()).toEqual([
    ["send_feedback", { feedback: sent }],
    ["answer_feedback", { chat: 4, answer: "sent" }],
  ]);
});

test("tells the chat nothing while the panel could not send it", async () => {
  refusals.send_feedback = "offline";
  render(<Shown items={ANSWERED} />);
  await press("Ändern");
  await press("Absenden");
  expect(sentCalls().map(([command]) => command)).toEqual(["send_feedback"]);
});

test("does not wait in the panel any more once it was answered in the chat", async () => {
  render(<Shown items={ANSWERED} />);
  await press("Feedback");
  fireEvent.change(message(), { target: { value: "Mein Text." } });
  await press("Schließen");
  await press("Ändern");
  expect(message().value).toBe(`Mein Text.\n\n${MESSAGE}`);
  await press("Schließen");
  await press("An Felix senden");
  await press("Feedback");
  expect(message().value).toBe("Mein Text.");
});

test("does not send in the panel what was declined in the chat", async () => {
  render(<Shown items={ANSWERED} />);
  await press("Ändern");
  await press("Schließen");
  await press("Nein");
  await press("Feedback");
  expect(message().value).toBe("");
  expect(screen.queryByRole("radio", { checked: true })).toBeNull();

  // What the teacher writes then has nothing to do with the chat.
  fireEvent.click(screen.getByRole("radio", { name: "Lob" }));
  fireEvent.change(message(), { target: { value: "Die App ist gut." } });
  await press("Absenden");
  expect(sentCalls().map(([command]) => command)).toEqual(["answer_feedback", "send_feedback"]);
});
