import {
  Brain,
  CalendarDays,
  CalendarRange,
  ChevronDown,
  CircleQuestionMark,
  Copy,
  GraduationCap,
  House,
  Info,
  type LucideIcon,
  MessageCircle,
  MessageSquare,
  MessageSquarePlus,
  Minus,
  PanelLeft,
  Plus,
  Power,
  Settings,
  Square,
  Undo2,
  X,
} from "lucide-react";
import {
  type KeyboardEvent,
  type PointerEvent as ReactPointerEvent,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
} from "react";
import icon from "../src-tauri/icons/128x128.png";
import { ActionMenu } from "./ActionMenu.tsx";
import {
  type ChatEntry_Serialize as ChatEntry,
  commands,
  type WindowChange,
  type WindowShape,
} from "./bindings.ts";
import { STATES } from "./ChatList.tsx";
import { ClassDot } from "./ClassDot.tsx";
import { IconButton } from "./IconButton.tsx";
import { ask, explain } from "./problems.ts";
import { ROUNDING } from "./readingPosition.ts";
import { START, type Tab, type View } from "./tabs.ts";
import { useReading } from "./useAction.ts";
import { isMac } from "./useTabs.ts";
import { useTip } from "./useTip.tsx";

/** The page of the open tab, for screen readers. */
export const PANEL = "page";
export const elementOf = (tab: number) => `tab-${tab}`;

/** The button that hides the bar and shows it again. */
export const BAR_BUTTON = "bar-button";

/** The mouse has to move so far, in pixels, until it takes the tab with it. Below that it is a click. */
const DRAG = 5;

/** How a tab looks. */
type Face = {
  icon: LucideIcon;
  name: string;
  /** Its class, if it has one. */
  classId?: number | null;
  /** The name of the class. */
  about?: string;
  /** What the chat in it is doing. */
  state?: string;
  className?: string;
};

function faceOf(view: View, chats: ChatEntry[], classNames: Map<number, string>): Face {
  const chat = view.kind === "chat" ? chats.find(({ id }) => id === view.chat) : undefined;
  const classId = chat ? chat.class : "classId" in view ? view.classId : null;
  const of = { classId, about: classId === null ? undefined : classNames.get(classId) };
  switch (view.kind) {
    case "start":
      return { icon: House, name: "Startseite" };
    case "calendar":
      return { icon: CalendarDays, name: "Kalender" };
    case "settings":
      return { icon: Settings, name: "Einstellungen" };
    case "help":
      return { icon: CircleQuestionMark, name: "So funktioniert's" };
    case "notes":
      return { icon: Brain, name: "Gedächtnis", ...of };
    case "curriculum":
      return { icon: GraduationCap, name: "Lehrplan", ...of };
    case "year":
      return { icon: CalendarRange, name: "Mein Schuljahr", ...of };
  }
  if (view.chat === null) return { icon: MessageSquarePlus, name: "Neuer Chat", ...of };
  // A chat that was just begun comes into the list a moment later.
  if (!chat) return { icon: MessageSquare, name: "Chat", ...of };
  const { icon, word } = STATES[chat.state];
  const isQuiet = chat.state === "finished" && !chat.isNew;
  return {
    icon: isQuiet ? MessageSquare : icon,
    name: chat.name,
    ...of,
    state: isQuiet ? undefined : chat.isNew ? `Neu: ${word}` : word,
    className: chat.isNew ? `${chat.state} new` : chat.state,
  };
}

/** Shows on macOS that the row begins beside the buttons of the system, and which button enlarges the window. */
function useWindowShape(): WindowShape {
  const { answer, renew } = useReading(commands.windowShape);
  useEffect(() => {
    void renew();
    globalThis.addEventListener("resize", renew);
    return () => globalThis.removeEventListener("resize", renew);
  }, [renew]);
  return answer ?? { maximized: false, fullscreen: false };
}

/** The row at the top of the window, which is also its title bar: the menu, the button for the bar, the tabs and the buttons of the window. */
export function TabRow({ tabs, open, chats, classNames, canReopen, bar, ...actions }: {
  tabs: Tab[];
  /** The number of the open one. */
  open: number;
  chats: ChatEntry[];
  classNames: Map<number, string>;
  /** There is a tab that was closed. */
  canReopen: boolean;
  /** Whether the bar on the left is hidden, and what the teacher does not see because of that. */
  bar: { isHidden: boolean; news: string[] };
  /** Hides the bar or shows it again. */
  onBar: () => void;
  onShow: (tab: number) => void;
  onClose: (tab: number) => void;
  /** `to` is its new place in the row. */
  onMove: (tab: number, to: number) => void;
  onNew: () => void;
  onReopen: () => void;
  onCalendar: () => void;
  onSettings: () => void;
  onHelp: () => void;
  onAbout: () => void;
  /** Opens the message to Felix over the page. */
  onFeedback: () => void;
  /** Why the window did not do what a button says. */
  onProblem: (message: string) => void;
}) {
  const { onShow, onClose, onMove, onNew, onReopen, onProblem } = actions;
  const mac = isMac();
  const { maximized, fullscreen } = useWindowShape();
  const list = useRef<HTMLDivElement>(null);
  /** Not all of them fit. */
  const [isFull, setIsFull] = useState(false);
  /** The tab that the mouse moves. */
  const [dragged, setDragged] = useState<number | null>(null);
  const wasDragged = useRef(false);
  const faces = tabs.map(({ id, view }) => ({ id, ...faceOf(view, chats, classNames) }));

  /** With another name, or with the dot of a class, a tab can need more room. */
  const contents = faces.map(({ name, about }) => [name, about]).join();

  const change = async (to: WindowChange) => {
    const result = await ask(commands.changeWindow(to), explain);
    if ("message" in result) onProblem(result.message);
  };

  useLayoutEffect(() => {
    const row = list.current;
    if (!row) return;
    const look = () => {
      setIsFull(row.scrollWidth > row.clientWidth + ROUNDING);
      document.getElementById(elementOf(open))?.scrollIntoView({
        block: "nearest",
        inline: "nearest",
      });
    };
    look();
    const observer = new ResizeObserver(look);
    observer.observe(row);
    return () => observer.disconnect();
  }, [open, contents]);

  // With a page that goes away, the keyboard loses its place. Not at the start, when it has not had one yet.
  const hadFocus = useRef(false);
  useEffect(() => {
    const note = () => hadFocus.current = true;
    document.addEventListener("focusin", note);
    return () => document.removeEventListener("focusin", note);
  }, []);
  useEffect(() => {
    if (!hadFocus.current || document.activeElement !== document.body) return;
    document.getElementById(elementOf(open))?.focus({ preventScroll: true });
  }, [open, tabs.length]);

  const onKeyDown = (event: KeyboardEvent, id: number) => {
    if (event.ctrlKey || event.metaKey || event.altKey) return;
    if (event.key === "Delete") {
      event.preventDefault();
      // The tab beside it is not focused by itself, because this one still has the keyboard.
      const index = tabs.findIndex((tab) => tab.id === id);
      const next = tabs[index + 1] ?? tabs[index - 1];
      if (id === START || !next) return;
      document.getElementById(elementOf(next.id))?.focus();
      return onClose(id);
    }
    const index = tabs.findIndex((tab) => tab.id === id);
    const to = {
      ArrowRight: Math.min(index + 1, tabs.length - 1),
      ArrowLeft: Math.max(index - 1, 0),
      Home: 0,
      End: tabs.length - 1,
    }[event.key];
    if (to === undefined) return;
    event.preventDefault();
    document.getElementById(elementOf(tabs[to].id))?.focus();
  };

  /** Follows the mouse until its button is let go, also outside the row. */
  const onPointerDown = (event: ReactPointerEvent, id: number) => {
    wasDragged.current = false;
    if (event.button !== 0 || id === START) return;
    const from = event.clientX;
    const move = ({ clientX }: PointerEvent) => {
      if (!wasDragged.current && Math.abs(clientX - from) < DRAG) return;
      wasDragged.current = true;
      setDragged(id);
      const others = [...list.current?.children ?? []].filter((one) => one.id !== `slot-${id}`);
      const before = others.filter((one) => {
        const { left, width } = one.getBoundingClientRect();
        return left + width / 2 < clientX;
      });
      onMove(id, before.length);
    };
    const end = () => {
      setDragged(null);
      // The click that comes with it is no click. When the mouse is somewhere else, none comes.
      setTimeout(() => wasDragged.current = false);
      globalThis.removeEventListener("pointermove", move);
      globalThis.removeEventListener("pointerup", end);
      globalThis.removeEventListener("pointercancel", end);
    };
    globalThis.addEventListener("pointermove", move);
    globalThis.addEventListener("pointerup", end);
    globalThis.addEventListener("pointercancel", end);
  };

  const key = (letter: string) => mac ? `⌘${letter}` : `Strg+${letter}`;
  const keyWithShift = (letter: string) => mac ? `⇧⌘${letter}` : `Strg+Umschalt+${letter}`;
  const barAction = bar.isHidden ? "Seitenleiste einblenden" : "Seitenleiste ausblenden";
  const news = bar.isHidden ? bar.news : [];
  return (
    <header
      className={`tab-row ${mac && !fullscreen ? "mac" : ""}`}
      data-tauri-drag-region
    >
      <ActionMenu
        label="Menü"
        className="app-menu"
        entries={[
          {
            key: "new",
            icon: MessageSquarePlus,
            name: "Neuer Chat",
            keys: key("T"),
            onChoose: onNew,
          },
          {
            key: "reopen",
            icon: Undo2,
            name: "Geschlossenen Tab wieder öffnen",
            keys: keyWithShift("T"),
            isDisabled: !canReopen,
            onChoose: onReopen,
          },
          {
            key: "calendar",
            icon: CalendarDays,
            name: "Kalender",
            isApart: true,
            onChoose: actions.onCalendar,
          },
          {
            key: "settings",
            icon: Settings,
            name: "Einstellungen",
            onChoose: actions.onSettings,
          },
          {
            key: "help",
            icon: CircleQuestionMark,
            name: "So funktioniert's",
            onChoose: actions.onHelp,
          },
          { key: "about", icon: Info, name: "Über die App", onChoose: actions.onAbout },
          {
            key: "quit",
            icon: Power,
            name: "Beenden",
            isApart: true,
            onChoose: () => void change("close"),
          },
        ]}
      >
        <img src={icon} alt="" />
        <ChevronDown />
      </ActionMenu>
      <div className="bar-switch">
        <IconButton
          id={BAR_BUTTON}
          icon={PanelLeft}
          name={[`${barAction} (${key("B")})`, ...news].join(" · ")}
          label={[barAction, ...news].join(", ")}
          aria-keyshortcuts={mac ? "Meta+B" : "Control+B"}
          onClick={actions.onBar}
        />
        {news.length > 0 && <span className="news-dot" />}
      </div>
      <div className="tabs" role="tablist" aria-label="Offene Tabs" ref={list}>
        {faces.map((face) => (
          <div
            role="presentation"
            key={face.id}
            id={`slot-${face.id}`}
            className={dragged === face.id ? "tab dragged" : "tab"}
          >
            <TabButton
              {...face}
              isOpen={face.id === open}
              onClick={() => {
                if (!wasDragged.current) onShow(face.id);
              }}
              onClose={() => onClose(face.id)}
              onKeyDown={(event) => onKeyDown(event, face.id)}
              onPointerDown={(event) => onPointerDown(event, face.id)}
            />
            {face.id !== START && (
              <IconButton
                icon={X}
                name="Tab schließen"
                label={`Tab schließen: ${face.name}`}
                tabIndex={-1}
                onClick={() => onClose(face.id)}
              />
            )}
          </div>
        ))}
      </div>
      <IconButton icon={Plus} name="Neuer Chat" label="Neuer Chat in neuem Tab" onClick={onNew} />
      {isFull && (
        <ActionMenu
          label="Alle Tabs"
          className="all-tabs"
          edge="right"
          entries={faces.map(({ id, icon, name, classId, about, className }) => ({
            key: id,
            icon,
            classId,
            name: about ? `${name} · ${about}` : name,
            className,
            isHere: id === open,
            onChoose: () => onShow(id),
          }))}
        >
          <ChevronDown />
        </ActionMenu>
      )}
      <div className="drag-room" data-tauri-drag-region />
      <button type="button" className="plain feedback-button" onClick={actions.onFeedback}>
        <MessageCircle />
        <span>Feedback</span>
      </button>
      {!mac && (
        <div className="window-buttons">
          <IconButton
            icon={Minus}
            name="Minimieren"
            onClick={() => void change("minimize")}
          />
          <IconButton
            icon={maximized ? Copy : Square}
            name={maximized ? "Verkleinern" : "Maximieren"}
            onClick={() => void change("maximize")}
          />
          <IconButton
            icon={X}
            name="Schließen"
            label="App schließen"
            onClick={() => void change("close")}
          />
        </div>
      )}
    </header>
  );
}

/** The tab itself. Its button for closing stands beside it. */
function TabButton(
  { id, icon: Icon, name, classId = null, about, state, className, isOpen, onClose, ...on }:
    & Face
    & {
      id: number;
      isOpen: boolean;
      onClick: () => void;
      onClose: () => void;
      onKeyDown: (event: KeyboardEvent) => void;
      onPointerDown: (event: ReactPointerEvent) => void;
    },
) {
  const facts = [name, about, state].filter(Boolean);
  const { tip, hide, reached } = useTip(facts.join(" · "));
  return (
    <button
      type="button"
      role="tab"
      id={elementOf(id)}
      className={`plain ${className ?? ""}`}
      aria-label={facts.join(", ")}
      aria-selected={isOpen}
      aria-controls={isOpen ? PANEL : undefined}
      aria-keyshortcuts={id === START ? undefined : "Delete"}
      tabIndex={isOpen ? 0 : -1}
      {...reached}
      {...on}
      onClick={() => {
        hide();
        on.onClick();
      }}
      onAuxClick={(event) => event.button === 1 && onClose()}
      // On Linux the middle button would paste what is selected somewhere.
      onMouseDown={(event) => event.button === 1 && event.preventDefault()}
    >
      <Icon />
      <ClassDot classId={classId} />
      <span>{name}</span>
      {tip}
    </button>
  );
}
