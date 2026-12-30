import { useCallback, useEffect, useRef, useState } from "react";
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
  type ShownFile,
  showTab,
  stepTab,
  type Tab,
  type Tabs,
  type View,
} from "./tabs.ts";

/**
 * The tabs of the window. `isEmpty` says of a new chat that nothing would be lost with it, `isUnfinished` of the page of a class
 * that something would be, and `filesOpen` whether the panel with the files is open in the next tab.
 */
export function useTabs({ isEmpty, isUnfinished, filesOpen }: {
  isEmpty: (view: View) => boolean;
  isUnfinished: (tab: Tab) => boolean;
  filesOpen: boolean;
}) {
  const [tabs, setTabs] = useState<Tabs>(ONLY_START);
  const latest = useRef({ isEmpty, isUnfinished, filesOpen });
  latest.current = { isEmpty, isUnfinished, filesOpen };
  /** How many new chats were begun whose class can be chosen. */
  const count = useRef(0);

  const open = useCallback((view: View, shown: ShownFile | null = null) => {
    const { isEmpty, isUnfinished, filesOpen } = latest.current;
    setTabs((now) => {
      const givesWay = isEmpty(openTab(now).view);
      return openView(now, view, { filesOpen, shown, givesWay, isUnfinished });
    });
  }, []);
  /** A new chat for this class, or for another one that the teacher then chooses. An empty one is there only once. */
  const openNew = useCallback((classId: number | null) => {
    const { isEmpty, filesOpen } = latest.current;
    const place = `new ${++count.current}`;
    setTabs((now) => {
      const empty = now.all.find(({ view }) => view.kind === "chat" && view.place && isEmpty(view));
      if (empty) return showTab(now, empty.id);
      const givesWay = isEmpty(openTab(now).view);
      return openView(now, { kind: "chat", classId, chat: null, place }, { filesOpen, givesWay });
    });
  }, []);
  const begin = useCallback(
    (id: number, begun: { classId: number | null; chat: number }) =>
      setTabs((now) => beginIn(now, id, begun, latest.current.filesOpen)),
    [],
  );
  const change = useCallback(
    (id: number, changed: (tab: Tab) => Partial<Tab>) =>
      setTabs((now) => changeTab(now, id, changed)),
    [],
  );
  const restore = useCallback(
    (stored: Parameters<typeof restoreTabs>[1], isThere: (view: View) => boolean) =>
      setTabs((now) => restoreTabs(now, stored, { filesOpen: latest.current.filesOpen, isThere })),
    [],
  );
  const drop = useCallback(
    (isGone: (view: View) => boolean) => setTabs((now) => dropTabs(now, isGone)),
    [],
  );

  // What a tab of the row does to all others needs nothing else, so these stay the same as well.
  const [ways] = useState(() => ({
    show: (id: number) => setTabs((now) => showTab(now, id)),
    close: (id: number) => setTabs((now) => closeTab(now, id)),
    reopen: () => setTabs(reopenTab),
    move: (id: number, to: number) => setTabs((now) => moveTab(now, id, to)),
    step: (by: 1 | -1) => setTabs((now) => stepTab(now, by)),
    dropClass: (classId: number) => setTabs((now) => dropClass(now, classId)),
  }));
  return { tabs, open, openNew, begin, change, restore, drop, ...ways };
}

/** On macOS the keys are pressed with Cmd. */
export const isMac = () => navigator.userAgent.includes("Mac");

/** The keys of a browser and the one for the bar, on every page. While a dialog is open they do nothing, because the page below it has to stay. */
export function useTabKeys(does: {
  onNew: () => void;
  onClose: () => void;
  onReopen: () => void;
  onStep: (by: 1 | -1) => void;
  /** Hides the bar or shows it again. */
  onBar: () => void;
}) {
  const latest = useRef(does);
  latest.current = does;
  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      const { ctrlKey, metaKey, shiftKey, altKey, repeat } = event;
      const key = event.key.toLowerCase();
      if (altKey || document.querySelector("dialog[open]")) return;
      const { onNew, onClose, onReopen, onStep, onBar } = latest.current;
      const action = () => {
        // Cmd+Tab belongs to macOS.
        if (key === "tab") return ctrlKey && !metaKey ? () => onStep(shiftKey ? -1 : 1) : null;
        if (!(isMac() ? metaKey && !ctrlKey : ctrlKey && !metaKey)) return null;
        if (key === "t") return shiftKey ? onReopen : onNew;
        if (shiftKey) return null;
        return key === "w" ? onClose : key === "b" ? onBar : null;
      };
      const wanted = action();
      if (!wanted) return;
      event.preventDefault();
      // Whoever holds a key too long does not want to close all tabs.
      if (!repeat || key === "tab") wanted();
    };
    globalThis.addEventListener("keydown", onKeyDown, true);
    return () => globalThis.removeEventListener("keydown", onKeyDown, true);
  }, []);
}
