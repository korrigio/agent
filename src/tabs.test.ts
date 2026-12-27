import { expect, test } from "vitest";
import {
  beginIn,
  changeTab,
  closeTab,
  dropClass,
  dropTabs,
  moveTab,
  ONLY_START,
  openTab,
  openView,
  reopenTab,
  restoreTabs,
  showTab,
  START,
  stepTab,
  storedTabs,
  type Tabs,
  type View,
} from "./tabs.ts";

const chat = (id: number, classId: number | null = 7): View => ({
  kind: "chat",
  classId,
  chat: id,
});
const newChat = (classId: number | null, place?: string): View => ({
  kind: "chat",
  classId,
  chat: null,
  place,
});
const CLOSED = { filesOpen: false };
/** Opens them one after the other. The first one gets the number 1. */
const opened = (...views: View[]) =>
  views.reduce((tabs, view) => openView(tabs, view, CLOSED), ONLY_START);
const ids = ({ all }: Tabs) => all.map(({ id }) => id);

test("everything has one tab, and the start is always the first one", () => {
  const tabs = opened(
    chat(3),
    { kind: "calendar" },
    chat(4),
    { kind: "notes", classId: 7 },
    {
      kind: "notes",
      classId: 2,
    },
    newChat(7),
    newChat(null),
  );
  expect(ids(tabs)).toEqual([0, 1, 2, 3, 4, 5, 6, 7]);
  expect(tabs.open).toBe(7);
  const again = openView(tabs, { ...chat(3), item: 12 } as View, CLOSED);
  expect(ids(again)).toEqual(ids(tabs));
  expect(openTab(again)).toMatchObject({ id: 1, view: { chat: 3, item: 12 } });
  // Its class can have changed since then.
  expect(openView(tabs, chat(4, 2), CLOSED).open).toBe(3);
  expect(openView(tabs, { kind: "start" }, CLOSED).open).toBe(START);
});

test("an empty new chat gives its tab to what is opened next", () => {
  const giving = { ...CLOSED, givesWay: true };
  const tabs = opened(newChat(7), chat(3));
  const onEmpty = showTab(tabs, 1);
  const replaced = openView(onEmpty, newChat(2), giving);
  expect(ids(replaced)).toEqual([0, 3, 2]);
  expect(replaced.open).toBe(3);
  // What is open already is shown there.
  const known = openView(onEmpty, chat(3), giving);
  expect([ids(known), known.open]).toEqual([[0, 2], 2]);
  // The same again changes nothing, and the start never goes away.
  expect(ids(openView(onEmpty, newChat(7), giving))).toEqual([0, 1, 2]);
  expect(ids(openView(showTab(tabs, START), chat(4), giving))).toEqual([0, 1, 2, 3]);
});

test("whoever comes back is where they were, and not again where something has led them", () => {
  const shown = { classId: 7, path: "a/b.docx", page: 4 };
  const tabs = openView(ONLY_START, { ...chat(3), item: 12 } as View, { ...CLOSED, shown });
  expect(openTab(tabs)).toMatchObject({ filesOpen: true, shown });
  const back = showTab(showTab(tabs, START), 1);
  expect(openTab(back).view).toEqual({ ...chat(3), item: undefined });
  expect(openTab(back).shown).toEqual({ ...shown, page: undefined });
  // Also when the other tab is a new one.
  const next = openView(tabs, chat(4), CLOSED);
  expect(next.all[1]).toMatchObject({ view: { item: undefined }, shown: { page: undefined } });
  // But not when a chat begins behind them.
  const behind = beginIn(tabs, START, { classId: 7, chat: 9 }, false);
  expect(openTab(behind)).toBe(openTab(tabs));
});

test("a chat takes over the tab in which it was begun", () => {
  const begun = { classId: 7, chat: 9 };
  const tabs = opened(newChat(7), { kind: "notes", classId: 7 });
  const elsewhere = beginIn(tabs, 1, begun, false);
  expect([ids(elsewhere), elsewhere.open]).toEqual([[0, 1, 2], 2]);
  expect(elsewhere.all[1].view).toEqual(chat(9));
  // From another page it gets its own, which only comes to the front when the teacher is still there.
  const fromNotes = beginIn(tabs, 2, begun, true);
  expect([ids(fromNotes), fromNotes.open]).toEqual([[0, 1, 2, 3], 3]);
  expect(openTab(fromNotes).filesOpen).toBe(true);
  const fromStart = beginIn(tabs, START, begun, false);
  expect([ids(fromStart), fromStart.open]).toEqual([[0, 1, 2, 3], 2]);
  const closed = closeTab(tabs, 1);
  expect(beginIn(closed, 1, begun, false)).toBe(closed);
});

test("closing shows the tab on the right, or the one on the left", () => {
  const tabs = opened(chat(1), chat(2), chat(3));
  expect(closeTab(showTab(tabs, 2), 2).open).toBe(3);
  expect(closeTab(tabs, 3).open).toBe(2);
  expect(closeTab(tabs, 1).open).toBe(3);
  expect(closeTab(opened(chat(1)), 1).open).toBe(START);
  expect(closeTab(tabs, START)).toBe(tabs);
});

test("a closed tab comes back to its place as it was", () => {
  const tabs = changeTab(opened(chat(1), chat(2), chat(3)), 1, () => ({ filesOpen: true }));
  const closed = closeTab(closeTab(tabs, 1), 2);
  const once = reopenTab(closed);
  expect([ids(once), once.open]).toEqual([[0, 2, 3], 2]);
  const twice = reopenTab(once);
  expect([ids(twice), twice.open]).toEqual([[0, 1, 2, 3], 1]);
  expect(openTab(twice).filesOpen).toBe(true);
  expect(reopenTab(twice)).toBe(twice);
  // What was opened from the list meanwhile is not closed any more.
  const opens = openView(closed, chat(2), CLOSED);
  expect(ids(opens)).toEqual([0, 3, 4]);
  expect(ids(reopenTab(opens))).toEqual([0, 1, 3, 4]);
  const stored = { tabs: [{ kind: "chat" as const, chat: 2 }], openTab: null };
  const restored = restoreTabs(closed, stored, { filesOpen: false, isThere: () => true });
  expect(restored.closed.map(({ tab }) => tab.id)).toEqual([1]);
});

test("what does not exist any more does not come back", () => {
  const tabs = closeTab(opened(chat(1), chat(2), chat(3)), 1);
  const isGone = (view: View) => view.kind === "chat" && view.chat !== 2;
  const left = dropTabs(tabs, isGone);
  expect([ids(left), left.open, left.closed]).toEqual([[0, 2], 2, []]);
  expect(dropTabs(left, isGone)).toBe(left);
});

test("a removed class takes its pages along, but no chat", () => {
  const tabs = opened(
    newChat(7),
    newChat(2),
    { kind: "notes", classId: 7 },
    { kind: "curriculum", classId: 7 },
    { kind: "year", classId: 7 },
    chat(5, 7),
    newChat(7, "new 1"),
  );
  const left = dropClass(closeTab(tabs, 3), 7);
  expect(ids(left)).toEqual([0, 2, 6, 7]);
  expect(openTab(left).view).toEqual(newChat(null, "new 1"));
  expect(left.closed).toEqual([]);
});

test("a tab can be moved, but not before the start", () => {
  const tabs = opened(chat(1), chat(2), chat(3));
  expect(ids(moveTab(tabs, 1, 3))).toEqual([0, 2, 3, 1]);
  expect(ids(moveTab(tabs, 3, 0))).toEqual([0, 3, 1, 2]);
  expect(ids(moveTab(tabs, 2, 99))).toEqual([0, 1, 3, 2]);
  expect(moveTab(tabs, START, 2)).toBe(tabs);
  expect(moveTab(tabs, 2, 2)).toBe(tabs);
});

test("the keys go around", () => {
  const tabs = opened(chat(1), chat(2));
  expect(stepTab(tabs, 1).open).toBe(START);
  expect(stepTab(stepTab(tabs, 1), -1).open).toBe(2);
  expect(stepTab(tabs, -1).open).toBe(1);
});

test("the tabs come back after a restart", () => {
  const tabs = showTab(
    opened(
      chat(1),
      { kind: "settings" },
      { kind: "notes", classId: 7 },
      newChat(7, "new 1"),
      {
        kind: "help",
      },
      { kind: "curriculum", classId: 2 },
      { kind: "year", classId: 2 },
    ),
    3,
  );
  const stored = storedTabs(tabs);
  expect(stored.tabs).toEqual([
    { kind: "chat", chat: 1 },
    { kind: "settings" },
    { kind: "notes", class: 7 },
    { kind: "newChat", class: 7 },
    { kind: "help" },
    { kind: "curriculum", class: 2 },
    { kind: "year", class: 2 },
  ]);
  const all = { filesOpen: true, isThere: () => true };
  const back = restoreTabs(ONLY_START, stored, all);
  expect(storedTabs(back)).toEqual(stored);
  expect(back.all.slice(1).every(({ filesOpen }) => filesOpen)).toBe(true);
  expect(new Set(ids(openView(back, { kind: "calendar" }, CLOSED))).size).toBe(9);

  // The open one is gone, and two are the same.
  const isThere = (view: View) => view.kind !== "notes";
  const twice = { ...stored, tabs: [...stored.tabs, stored.tabs[0]] };
  const less = restoreTabs(ONLY_START, twice, { ...all, isThere });
  expect(storedTabs(less)).toEqual({
    tabs: stored.tabs.filter(({ kind }) => kind !== "notes"),
    openTab: null,
  });

  // The teacher has clicked a message of the computer meanwhile.
  const since = restoreTabs(opened(chat(4)), stored, all);
  expect(storedTabs(since)).toEqual({
    tabs: [...stored.tabs, { kind: "chat", chat: 4 }],
    openTab: { kind: "chat", chat: 4 },
  });
  expect(new Set(ids(since)).size).toBe(9);
});
