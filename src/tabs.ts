import type { Occasion_Serialize as Occasion, TabPage } from "./bindings.ts";

/** A teaching sequence of the plan for the school year, or something that the teacher has to do. */
export type Topic = { kind: "sequence" | "todo"; name: string };

/** What the teacher looks at beside the bar. */
export type View =
  | { kind: "start" }
  | {
    kind: "chat";
    /** Nothing for a chat without a class. The list of the chats is stronger, as soon as it is there. */
    classId: number | null;
    /** Nothing for a chat that has not begun. */
    chat: number | null;
    /** Where the message of a new chat waits whose class the teacher can still choose. The others have that of their class. */
    place?: string;
    /** The place of a message that was searched for, among everything said and done in the chat. */
    item?: number | null;
    /** The lesson or the exam that a new chat prepares. */
    prepares?: Occasion;
    /** A colleague takes this lesson. */
    isSubstitution?: boolean;
    /** What else a new chat is about. */
    about?: Topic;
    /** The class was just made and has only the name of its folder. */
    isNew?: boolean;
  }
  /** What the agent remembers for one class. The settings have everything. */
  | { kind: "notes"; classId: number }
  /** What kind of class it is and which curriculum counts for it. */
  | { kind: "curriculum"; classId: number }
  /** The plan of a class for its school year. */
  | {
    kind: "year";
    classId: number;
    /** The first day of the school year that it shows. Nothing for the present one, and for whoever wants to go on where they were. */
    year?: string;
  }
  | { kind: "calendar" }
  | { kind: "settings" }
  | { kind: "help" };

/** A document in the panel with the files, and a page of it to go to. */
export type ShownFile = { classId: number; path: string; page?: number };

/** What is known of a tab, also while another one is open. Only the page of the open one is there. */
export type Tab = {
  /** Stays the same as long as the app runs. */
  id: number;
  view: View;
  /** The panel with the files is open beside it. */
  filesOpen: boolean;
  shown: ShownFile | null;
};

export type Tabs = {
  /** The start page is always the first one. */
  all: Tab[];
  /** The number of the open one. */
  open: number;
  /** Those that were closed, the last one at the end, and where they stood. */
  closed: { tab: Tab; index: number }[];
  /** The number of the next one. */
  next: number;
};

/** The number of the start page, which cannot be closed or moved. */
export const START = 0;

export const ONLY_START: Tabs = {
  all: [{ id: START, view: { kind: "start" }, filesOpen: false, shown: null }],
  open: START,
  closed: [],
  next: START + 1,
};

/** Where a message for a new chat in a class waits until it is sent. */
export const newIn = (classId: number | null) => `new in ${classId}`;

const insert = <T>(list: T[], index: number, item: T) => [
  ...list.slice(0, index),
  item,
  ...list.slice(index),
];

/** The same for two views that show the same thing. */
export function identityOf(view: View): string {
  if (view.kind === "chat") {
    return view.chat === null ? view.place ?? newIn(view.classId) : `chat ${view.chat}`;
  }
  return "classId" in view ? `${view.kind} ${view.classId}` : view.kind;
}

/** The pages of a class. They share one tab, whatever the class, because the bar leads back to each of them. */
export const isOfClass = ({ kind }: View) =>
  kind === "notes" || kind === "curriculum" || kind === "year";

const isSame = (one: View, other: View) => identityOf(one) === identityOf(other);

/** The page of a class for its school year shows another one than the view wants. */
const isOtherYear = (shown: View, wanted: View) =>
  shown.kind === "year" && wanted.kind === "year" && wanted.year !== undefined &&
  shown.year !== wanted.year;

/** Those that can still come back when these are open. */
const closedWithout = ({ closed }: Tabs, views: View[]) =>
  closed.filter(({ tab }) => !views.some((view) => isSame(tab.view, view)));

export const openTab = (tabs: Tabs): Tab => tabs.all.find(({ id }) => id === tabs.open)!;

export const changeTab = (tabs: Tabs, id: number, changed: (tab: Tab) => Partial<Tab>): Tabs => ({
  ...tabs,
  all: tabs.all.map((tab) => tab.id === id ? { ...tab, ...changed(tab) } : tab),
});

/** Whoever comes back is where they were, and not again at the message or the page to which something has led them. */
const left = ({ view, shown }: Tab): Partial<Tab> => ({
  view: view.kind === "chat" ? { ...view, item: undefined } : view,
  shown: shown && { ...shown, page: undefined },
});

export const showTab = (tabs: Tabs, id: number): Tabs =>
  id === tabs.open ? tabs : { ...changeTab(tabs, tabs.open, left), open: id };

/**
 * Shows the tab of this view, or a new one at the end. `givesWay` says that the open one is an empty new chat, whose place
 * the other one takes. A page of a class takes the place of the one before, except where `isUnfinished`: that one keeps its
 * tab until nothing would be lost with it.
 */
export function openView(
  before: Tabs,
  view: View,
  { filesOpen, shown = null, givesWay = false, isBehind = false, isUnfinished = () => false }: {
    /** Whether the panel with the files is open in a new tab. */
    filesOpen: boolean;
    /** A document to be shown beside it. */
    shown?: ShownFile | null;
    givesWay?: boolean;
    /** The teacher stays where they are. */
    isBehind?: boolean;
    /** Something of the page in this tab would be lost with it. */
    isUnfinished?: (tab: Tab) => boolean;
  },
): Tabs {
  const tabs = { ...before, closed: closedWithout(before, [view]) };
  const file = shown && { shown, filesOpen: true };
  const canReplace = (tab: Tab) => isOfClass(view) && isOfClass(tab.view) && !isUnfinished(tab);
  // If there are several, the open one, because the teacher is looking there.
  const known =
    tabs.all.find((tab) =>
      isSame(tab.view, view) && !(isOtherYear(tab.view, view) && isUnfinished(tab))
    ) ??
      [openTab(tabs), ...tabs.all].find(canReplace);
  // One that was unfinished can be finished by now, so there can be a second one that is not needed any more.
  const isKept = (tab: Tab) =>
    tab.id === known?.id ||
    !(canReplace(tab) || (givesWay && tab.id === tabs.open && tab.id !== START));
  if (known) {
    const goesOn = view.kind === "year" && view.year === undefined && isSame(known.view, view);
    const next = changeTab(showTab(tabs, known.id), known.id, () => ({
      view: goesOn ? known.view : view,
      ...file,
    }));
    return { ...next, all: next.all.filter(isKept) };
  }
  const tab: Tab = { id: tabs.next, view, filesOpen, shown: null, ...file };
  const all = tabs.all.flatMap((one) => isKept(one) ? [one] : [tab]);
  if (!all.includes(tab)) all.push(tab);
  const next = { ...tabs, all, next: tabs.next + 1 };
  return isBehind ? next : showTab(next, tab.id);
}

/**
 * A chat was begun in this tab. A new chat becomes this one, also when the teacher is somewhere else by now. From every other
 * page it gets a tab of its own. When the tab is gone, the chat is only in the lists.
 */
export function beginIn(
  tabs: Tabs,
  id: number,
  begun: { classId: number | null; chat: number },
  filesOpen: boolean,
): Tabs {
  const view: View = { kind: "chat", ...begun };
  const from = tabs.all.find((tab) => tab.id === id);
  if (!from) return tabs;
  if (from.view.kind === "chat") return changeTab(tabs, id, () => ({ view }));
  return openView(tabs, view, { filesOpen, isBehind: id !== tabs.open });
}

/** The tab beside this one that is shown when it goes away. */
function beside({ all }: Tabs, isGone: (tab: Tab) => boolean, id: number): number {
  const index = all.findIndex((tab) => tab.id === id);
  const next = all.slice(index).find((tab) => !isGone(tab)) ??
    all.slice(0, index).findLast((tab) => !isGone(tab));
  return next?.id ?? START;
}

/** Nothing ends or is deleted with a tab. */
export function closeTab(tabs: Tabs, id: number): Tabs {
  const index = tabs.all.findIndex((tab) => tab.id === id);
  if (index <= 0) return tabs;
  const isGone = (tab: Tab) => tab.id === id;
  const next = isGone(openTab(tabs)) ? showTab(tabs, beside(tabs, isGone, id)) : tabs;
  const tab = next.all[index];
  return {
    ...next,
    all: next.all.filter((tab) => !isGone(tab)),
    closed: [...tabs.closed, { tab, index }],
  };
}

export function reopenTab(tabs: Tabs): Tabs {
  const last = tabs.closed.at(-1);
  if (!last) return tabs;
  const next = { ...tabs, closed: tabs.closed.slice(0, -1) };
  return showTab({ ...next, all: insert(next.all, last.index, last.tab) }, last.tab.id);
}

/** What these tabs show does not exist any more, so they do not come back either. */
export function dropTabs(tabs: Tabs, isGone: (view: View) => boolean): Tabs {
  const isOut = ({ id, view }: Tab) => id !== START && isGone(view);
  const closed = tabs.closed.filter(({ tab }) => !isOut(tab));
  if (!tabs.all.some(isOut)) return closed.length < tabs.closed.length ? { ...tabs, closed } : tabs;
  const next = isOut(openTab(tabs)) ? showTab(tabs, beside(tabs, isOut, tabs.open)) : tabs;
  return { ...next, all: next.all.filter((tab) => !isOut(tab)), closed };
}

/** The class is gone: its pages too, and a new chat for which it was only chosen goes on without one. */
export function dropClass(tabs: Tabs, classId: number): Tabs {
  const loosen = (tab: Tab): Tab =>
    tab.view.kind === "chat" && tab.view.place && tab.view.classId === classId
      ? { ...tab, view: { ...tab.view, classId: null } }
      : tab;
  const next = {
    ...tabs,
    all: tabs.all.map(loosen),
    closed: tabs.closed.map(({ tab, index }) => ({ tab: loosen(tab), index })),
  };
  return dropTabs(
    next,
    (view) =>
      "classId" in view && view.classId === classId &&
      !(view.kind === "chat" && view.chat !== null),
  );
}

/** `to` is its new place in the row. */
export function moveTab(tabs: Tabs, id: number, to: number): Tabs {
  const from = tabs.all.findIndex((tab) => tab.id === id);
  const index = Math.min(Math.max(to, 1), tabs.all.length - 1);
  if (from <= 0 || from === index) return tabs;
  const others = tabs.all.filter((tab) => tab.id !== id);
  return { ...tabs, all: insert(others, index, tabs.all[from]) };
}

/** Goes on to the next tab, or back with -1. After the last one comes the first. */
export function stepTab(tabs: Tabs, by: 1 | -1): Tabs {
  const { all, open } = tabs;
  const index = all.findIndex(({ id }) => id === open);
  return showTab(tabs, all[(index + by + all.length) % all.length].id);
}

/** What the settings keep of a view. Nothing for the start page. */
function pageOf(view: View): TabPage | null {
  switch (view.kind) {
    case "start":
      return null;
    case "chat":
      return view.chat === null
        ? { kind: "newChat", class: view.classId }
        : { kind: "chat", chat: view.chat };
    case "notes":
    case "curriculum":
    case "year":
      return { kind: view.kind, class: view.classId };
    default:
      return { kind: view.kind };
  }
}

function viewOf(page: TabPage): View {
  switch (page.kind) {
    case "newChat":
      return { kind: "chat", classId: page.class ?? null, chat: null };
    case "chat":
      return { kind: "chat", classId: null, chat: page.chat };
    case "notes":
    case "curriculum":
    case "year":
      return { kind: page.kind, classId: page.class };
    default:
      return page;
  }
}

type StoredTabs = { tabs: TabPage[]; openTab: TabPage | null };

export const storedTabs = (tabs: Tabs): StoredTabs => ({
  tabs: tabs.all.flatMap(({ view }) => pageOf(view) ?? []),
  openTab: pageOf(openTab(tabs).view),
});

/** The tabs of the last time. What was opened since the start stays behind them, and stays open. */
export function restoreTabs(
  tabs: Tabs,
  { tabs: pages, openTab: last }: StoredTabs,
  { filesOpen, isThere }: { filesOpen: boolean; isThere: (view: View) => boolean },
): Tabs {
  const [start, ...since] = tabs.all;
  const views = new Map(pages.map(viewOf).map((view) => [identityOf(view), view]));
  const known = [...views.values()]
    .filter((view) => isThere(view) && !since.some((tab) => isSame(tab.view, view)));
  // An older version had a tab for each page of a class. The one that was open stays, or the last one, and
  // none if the teacher has opened one since.
  const ofClass = since.some(({ view }) => isOfClass(view))
    ? undefined
    : known.find((view) => isOfClass(view) && last && isSame(view, viewOf(last))) ??
      known.findLast(isOfClass);
  const wanted = known.filter((view) => !isOfClass(view) || view === ofClass);
  const before = wanted.map((view, index) => ({
    id: tabs.next + index,
    view,
    filesOpen,
    shown: null,
  }));
  const wasOpen = last && before.find((tab) => isSame(tab.view, viewOf(last)));
  return {
    ...tabs,
    all: [start, ...before, ...since],
    open: tabs.open === START && wasOpen ? wasOpen.id : tabs.open,
    closed: closedWithout(tabs, wanted),
    next: tabs.next + before.length,
  };
}
