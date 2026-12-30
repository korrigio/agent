/**
 * Where the teacher is in a chat while its text changes. Based on `AiTranscriptFrame.test.tsx` of ChessRiddle Studio,
 * Copyright (C) 2026 Felix Beck, GPL-3.0. Changed on 2026-12-26: for the chat of this app, with a layout that follows from
 * its paragraphs, and with more tests about small movements.
 */

import type { Channel } from "@tauri-apps/api/core";
import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { AllAttached } from "./Attached.tsx";
import type {
  Conversation_Serialize as Talk,
  Item_Serialize as Item,
  Progress_Serialize as Progress,
} from "./bindings.ts";
import { Conversation } from "./Conversation.tsx";
import type { ReadingPosition } from "./readingPosition.ts";
import { agent, SILENT, talk, UNREAD } from "./testChat.ts";

// jsdom lays nothing out. Here every paragraph is a line of 40 px, and nothing else takes room.
const LINE = 40;
/** So much of the chat can be seen. */
let view: number;
let scrolled: number;
let resize: (() => void)[];
let positions: Map<number, ReadingPosition>;
let tell: (step: Progress) => void;
let stored: Talk;

const box = () => document.querySelector<HTMLElement>(".conversation")!;
const isBox = (element: Element) => element.classList.contains("conversation");
const lines = () => [...box().querySelectorAll("p")];
const height = () => lines().length * LINE;
/** The browser never shows a place behind the end. */
const top = () => scrolled = Math.max(0, Math.min(scrolled, height() - view));

function placeOf(element: Element): DOMRect {
  if (isBox(element)) return DOMRect.fromRect({ height: view, width: 100 });
  const all = lines();
  const isBefore = (line: Element) =>
    Boolean(line.compareDocumentPosition(element) & Node.DOCUMENT_POSITION_FOLLOWING) &&
    !element.contains(line) && !line.contains(element);
  return DOMRect.fromRect({
    y: all.filter(isBefore).length * LINE - top(),
    height: all.filter((line) => element.contains(line)).length * LINE,
    width: 100,
  });
}

const question = (text: string): Item => ({
  kind: "teacher",
  origin: null,
  text,
  places: [],
  files: [],
});
/** A text of so many paragraphs. */
const long = (count: number, name = "Zeile") =>
  Array.from({ length: count }, (_, index) => `${name} ${index}`).join("\n\n");
const writing = (text: string, before = [question("Frage")]): Talk => ({
  ...talk(before),
  live: { text, waiting: null },
});

beforeEach(() => {
  view = 200;
  scrolled = 0;
  resize = [];
  positions = new Map();
  vi.stubGlobal(
    "ResizeObserver",
    class {
      constructor(private changed: () => void) {
        resize.push(changed);
      }
      observe() {}
      disconnect() {
        resize = resize.filter((one) => one !== this.changed);
      }
    },
  );
  const inBox = (inside: () => number) => ({
    configurable: true,
    get(this: Element) {
      return isBox(this) ? inside() : 0;
    },
  });
  Object.defineProperties(HTMLElement.prototype, {
    clientHeight: inBox(() => view),
    scrollHeight: inBox(() => Math.max(height(), view)),
    scrollTop: {
      ...inBox(top),
      set(this: Element, value: number) {
        if (isBox(this)) scrolled = value;
        top();
      },
    },
  });
  vi.spyOn(Element.prototype, "getBoundingClientRect").mockImplementation(function (
    this: Element,
  ) {
    return placeOf(this);
  });
  Element.prototype.scrollIntoView = function () {
    const { top: from, height } = placeOf(this);
    scrolled = top() + from + height / 2 - view / 2;
    top();
    return Promise.resolve();
  };
  mockIPC((command, input) => {
    if (command !== "open_chat") return null;
    const { progress } = input as { progress: Channel<Progress> };
    tell = (step) => act(() => progress.onmessage(step));
    progress.onmessage({ kind: "now", value: stored });
    return null;
  });
});

afterEach(() => {
  cleanup();
  clearMocks();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
  for (const name of ["clientHeight", "scrollHeight", "scrollTop"]) {
    Reflect.deleteProperty(HTMLElement.prototype, name);
  }
});

const shownChat = (chat: number, place?: { item: number }) => (
  <Conversation
    key={chat}
    chat={chat}
    place={place}
    positions={positions}
    access={{ connected: ["chatGpt"], freeGemini: false, own: null }}
    drafts={new Map()}
    unsent={{ problems: new Map(), tell: vi.fn(), sending: new Set(), setSending: vi.fn() }}
    attached={new AllAttached()}
    speech={SILENT}
    reading={UNREAD}
    choices={new Map()}
    noticed={{ services: ["chatGpt"], onRead: vi.fn() }}
    onConnect={vi.fn()}
    onItems={vi.fn()}
    classId={7}
    classNames={new Map()}
    onOpenFile={vi.fn()}
    feedback={{ onEdit: vi.fn(), onAnswered: vi.fn() }}
  />
);

async function open(value: Talk, chat = 4, place?: { item: number }) {
  stored = value;
  const shown = render(shownChat(chat, place));
  await screen.findAllByText(/Frage/);
  return shown;
}

/** The teacher scrolls to this place, and the browser has reported it. */
function scrollTo(to: number) {
  scrolled = to;
  fireEvent.scroll(box());
}
const more = (text: string) => tell({ kind: "text", value: text });
/** Something changes its size, and the browser reports it. */
const resized = () => act(() => resize.forEach((changed) => changed()));
/** How far below the upper edge this line is. */
const at = (text: string) => placeOf(screen.getByText(text)).top;
const button = (name: string) => screen.queryByRole("button", { name });
const atEnd = () => top() === Math.max(0, height() - view);

test("whoever is at the end goes along", async () => {
  await open(writing(long(10)));
  expect(atEnd()).toBe(true);
  more("\n\nNoch eine");
  expect(atEnd()).toBe(true);
  tell({ kind: "item", value: agent(long(12)) });
  expect(atEnd()).toBe(true);
  view = 120;
  resized();
  expect(atEnd()).toBe(true);
  expect(button("Neueste")).toBeNull();
});

test.each([70, 30, 5, 1])("scrolling up by %i px is enough to stay", async (distance) => {
  await open(writing(long(10)));
  const place = top() - distance;
  scrollTo(place);
  expect(button("Neueste")).not.toBeNull();
  for (const text of ["\n\nNoch", " eine", "\n\nUnd noch eine"]) more(text);
  expect(top()).toBe(place);
  expect(button("Neueste")).not.toBeNull();
});

test("a slow movement between the pieces of an answer counts", async () => {
  await open(writing(long(10)));
  const end = top();
  for (let step = 1; step <= 40; step++) {
    scrollTo(top() - 3);
    more(step % 10 === 0 ? "\n\nNoch eine" : " mehr");
  }
  expect(top()).toBe(end - 40 * 3);
});

test("movements of less than a pixel add up", async () => {
  await open(writing(long(10)));
  const end = top();
  for (let step = 0; step < 8; step++) scrollTo(top() - 0.5);
  more("\n\nNoch eine");
  expect(top()).toBe(end - 4);
});

test("a piece that arrives before the browser has reported the scrolling moves nothing", async () => {
  await open(writing(long(10)));
  scrolled = 100;
  more("\n\nNoch eine");
  expect(top()).toBe(100);
});

test("the finished answer in place of the running one leaves the line where it is", async () => {
  await open(writing(long(20)));
  scrollTo(300);
  const line = at("Zeile 8");
  // Just before, the teacher has moved once more, and WebKit goes to the beginning while the text is replaced.
  scrolled = 290;
  const remove = Node.prototype.removeChild;
  vi.spyOn(Node.prototype, "removeChild").mockImplementation(function <T extends Node>(
    this: Node,
    child: T,
  ) {
    scrolled = 0;
    return remove.call(this, child) as T;
  });
  tell({ kind: "item", value: agent(long(20)) });
  expect(scrolled).toBe(290);
  expect(at("Zeile 8")).toBe(line + 10);
  tell({ kind: "item", value: { kind: "listed" } });
  tell({ kind: "waiting", value: "service" });
  expect(at("Zeile 8")).toBe(line + 10);
});

test("the line stays where it is when something above it changes", async () => {
  await open(writing(long(20)));
  scrollTo(300);
  const line = at("Zeile 8");
  const added = document.createElement("p");
  screen.getByText("Frage").before(added);
  resized();
  expect(at("Zeile 8")).toBe(line);
  view = 100;
  resized();
  expect(at("Zeile 8")).toBe(line);
});

test("a text that gets shorter for a moment is not taken for scrolling", async () => {
  await open(writing(long(10, "Neu"), [question("Frage"), agent(long(10))]));
  scrollTo(500);
  const line = at("Neu 3");
  tell({ kind: "textLost" });
  // The browser had to go up, and says so.
  fireEvent.scroll(box());
  more(long(10, "Neu"));
  expect(at("Neu 3")).toBe(line);
  more(`\n\n${long(5, "Mehr")}`);
  expect(at("Neu 3")).toBe(line);
});

test("the browser goes up when a text gets shorter by itself, and the teacher has not", async () => {
  await open(talk([question("Frage"), agent(long(20)), agent(long(3, "Neu"))]));
  scrollTo(500);
  const line = at("Zeile 13");
  const gone = lines().slice(-9);
  const places = gone.map((one) => one.parentElement!);
  gone.forEach((one) => one.remove());
  // It reports its own movement before the new size.
  fireEvent.scroll(box());
  expect(top()).toBeLessThan(500);
  resized();
  gone.forEach((one, index) => places[index].append(one));
  resized();
  expect(at("Zeile 13")).toBe(line);
  // The same at the end is no reason to stop going along.
  fireEvent.click(button("Neueste")!);
  gone.forEach((one) => one.remove());
  fireEvent.scroll(box());
  resized();
  gone.forEach((one, index) => places[index].append(one));
  resized();
  expect(atEnd()).toBe(true);
});

test("scrolling and another size at the same time both count", async () => {
  await open(writing(long(20)));
  scrollTo(300);
  const line = at("Zeile 8");
  screen.getByText("Frage").before(document.createElement("p"));
  scrollTo(280);
  resized();
  expect(at("Zeile 8")).toBe(line + 20);
});

test("coming back to the end turns the going along on again", async () => {
  await open(writing(long(10)));
  scrollTo(100);
  scrollTo(height() - view - 10);
  expect(button("Neueste")).toBeNull();
  more("\n\nNoch eine");
  expect(atEnd()).toBe(true);
  scrollTo(100);
  fireEvent.click(button("Neueste")!);
  expect(atEnd()).toBe(true);
  expect(button("Neueste")).toBeNull();
  more("\n\nUnd noch eine");
  expect(atEnd()).toBe(true);
});

test("a sent message leads to the end", async () => {
  await open(talk([question("Frage"), agent(long(10))]));
  scrollTo(100);
  const field = screen.getByLabelText("Nachricht");
  fireEvent.change(field, { target: { value: "Und dann?" } });
  await act(() => Promise.resolve(fireEvent.keyDown(field, { key: "Enter" })));
  tell({ kind: "item", value: question("Und dann?") });
  expect(atEnd()).toBe(true);
});

test("leads to the question of the answer that is shown", async () => {
  await open(
    talk([question("Frage 1"), agent(long(10)), question("Frage 2"), agent(long(10, "Neu"))]),
  );
  // Also at the end, where nothing else is left to scroll.
  expect(button("Neueste")).toBeNull();
  // There the button gets room of its own below the text.
  expect(screen.getByRole("log").className).toContain("has-way-back");
  fireEvent.click(button("Meine Frage")!);
  expect(at("Frage 2")).toBe(0);
  expect(button("Meine Frage")).toBeNull();
  expect(screen.getByRole("log").className).not.toContain("has-way-back");
  expect(button("Neueste")).not.toBeNull();
  tell({ kind: "item", value: { kind: "listed" } });
  tell({ kind: "item", value: agent(long(10, "Mehr")) });
  expect(at("Frage 2")).toBe(0);
  // Further up it is the question before.
  scrollTo(200);
  fireEvent.click(button("Meine Frage")!);
  expect(at("Frage 1")).toBe(0);
});

test("a message that still waits is not the question of an answer", async () => {
  const next = {
    text: "Noch etwas.",
    choice: { model: "astra" as const, effort: "balanced" as const },
    places: [],
    files: [],
    isReturned: false,
    problem: null,
  };
  await open({
    ...writing(long(10), [question("Frage 1"), agent("Ja."), question("Frage 2")]),
    next,
  });
  screen.getByText("Noch etwas.");
  fireEvent.click(button("Meine Frage")!);
  expect(at("Frage 2")).toBe(0);
});

test("a short chat needs no buttons", async () => {
  await open(talk([question("Frage"), agent("Antwort")]));
  expect(button("Meine Frage")).toBeNull();
  expect(button("Neueste")).toBeNull();
});

test("a place from the search stays in view", async () => {
  const items = [question("Frage"), agent(long(10)), agent("Gesucht"), agent(long(20, "Danach"))];
  await open(talk(items), 4, { item: 2 });
  const middle = (view - LINE) / 2;
  expect(at("Gesucht")).toBe(middle);
  tell({ kind: "item", value: agent(long(5, "Neu")) });
  expect(at("Gesucht")).toBe(middle);
  expect(button("Neueste")).not.toBeNull();
});

test("another chat begins at its end, and the first one is found where it was left", async () => {
  const first = talk([question("Frage"), agent(long(20))]);
  const chat = await open(first);
  scrollTo(300);
  const line = at("Zeile 8");
  chat.unmount();
  const second = await open(talk([question("Frage"), agent(long(30))]), 5);
  expect(atEnd()).toBe(true);
  second.unmount();
  scrolled = 0;
  await open({ ...first, items: [...first.items, agent(long(5, "Neu"))] });
  expect(at("Zeile 8")).toBe(line);
});

test("a chat without room for a moment finds the place again", async () => {
  await open(writing(long(20)));
  scrollTo(300);
  const line = at("Zeile 8");
  view = 0;
  // What happens to the place now is not the teacher, also before the new size is reported.
  scrollTo(0);
  resized();
  more("\n\nNoch eine");
  view = 200;
  resized();
  expect(at("Zeile 8")).toBe(line);
});
