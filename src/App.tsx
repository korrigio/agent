import { Channel } from "@tauri-apps/api/core";
import { X } from "lucide-react";
import {
  Activity,
  memo,
  type ReactNode,
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import { Connect, NoAccountsYet, Notice, useAccounts } from "./Accounts.tsx";
import { AllAttached, forget } from "./Attached.tsx";
import { Bar, BarProblems, newsInBar } from "./Bar.tsx";
import { CalendarPage } from "./CalendarPage.tsx";
import {
  type CalendarSpan,
  type ChatEntry_Serialize as ChatEntry,
  type Choice,
  type Class_Serialize as Class,
  type ClassKind,
  commands,
  type FilesPanel_Serialize as FilesSettings,
  type Item_Serialize as Item,
  type MarkedPlace,
  type Occasion_Serialize as Occasion,
  type RestoreEnd,
  type Service,
  type Settings_Serialize as Settings,
  type Taken_Serialize as Taken,
} from "./bindings.ts";
import { Chat } from "./Chat.tsx";
import { ClassColours } from "./ClassDot.tsx";
import { isArea, ofKind } from "./classKind.ts";
import { CurriculumPage, NewSchoolYear } from "./CurriculumPage.tsx";
import { IconButton } from "./IconButton.tsx";
import { LooseChats } from "./LooseChats.tsx";
import { MissingFolders } from "./MissingFolders.tsx";
import type { Access } from "./models.ts";
import { NewChat, START_PLACE } from "./NewChat.tsx";
import { Notes } from "./Notes.tsx";
import { OpenClass } from "./OpenClass.tsx";
import { OpenLesson } from "./OpenLesson.tsx";
import { compare, time } from "./Files.tsx";
import { FeedbackPanel, useFeedback } from "./Feedback.tsx";
import { type FolderChoice, FolderDialog } from "./FolderAdvice.tsx";
import { FilesButton, filesOf, FilesPanel } from "./FilesPanel.tsx";
import type { DocumentPlace } from "./Pages.tsx";
import type { Ways } from "./Prepared.tsx";
import { ask, explain } from "./problems.ts";
import type { ReadingPosition } from "./readingPosition.ts";
import { type Point, SettingsPage } from "./SettingsPage.tsx";
import { BAR_BUTTON, elementOf, PANEL, TabRow } from "./TabRow.tsx";
import {
  isOfClass,
  newIn,
  openTab,
  type ShownFile,
  START,
  storedTabs,
  type Tab,
  type View,
} from "./tabs.ts";
import { useAction, useLatest } from "./useAction.ts";
import { useBackup } from "./useBackup.ts";
import { useHandovers } from "./useHandovers.ts";
import { useHolidays } from "./useHolidays.ts";
import { useReading } from "./useReading.ts";
import { useSpeech } from "./useSpeech.ts";
import { useTabKeys, useTabs } from "./useTabs.ts";
import { type OnAboutTodo, TodosOfStart } from "./Todos.tsx";
import { Upcoming } from "./Upcoming.tsx";
import { useTimetable } from "./useTimetable.ts";
import { Unfinished } from "./useUnfinished.ts";
import { useUnsent } from "./useUnsent.ts";
import { useUpdate } from "./useUpdate.ts";
import { Help, Welcome } from "./Welcome.tsx";
import type { Hidden } from "./WholeYear.tsx";
import { YearPage } from "./YearPage.tsx";

const NO_CHATS: ChatEntry[] = [];
const NO_CLASSES: Class[] = [];
const NO_ITEMS: Item[] = [];
const NO_PLACES: MarkedPlace[] = [];
const NOTHING_HIDDEN: Hidden = [];
const SERVICES: Service[] = ["chatGpt", "gemini", "grok", "own"];
/** The panel with the files as long as there are no settings, see `FilesPanel` in `src-tauri/src/settings.rs`. */
const CLOSED: FilesSettings = { open: false, width: 440 };

/** What the teacher reads once after the app has started with a backup. */
const aboutRestore = (end: RestoreEnd) =>
  end.kind === "restored"
    ? `Deine Sicherung vom ${time(end.made)} Uhr ist zurückgeholt.`
    : "Die Sicherung ließ sich nicht zurückholen. In der App ist alles wie vorher.";

/** What the teacher reads when they close the tab of a chat for the first time. */
const ABOUT_CLOSING =
  "Der Tab ist zu, aber es ist nichts verloren. Den Chat findest du in der Seitenleiste, und der " +
  "Agent arbeitet dort weiter. Im Menü am Logo öffnest du den Tab wieder.";

/** Says something once, above the page. */
function Hint({ onRead, children }: { onRead: () => void; children: string }) {
  return (
    <div role="status" className="hint-above">
      <p>{children}</p>
      <IconButton icon={X} name="Schließen" label="Hinweis schließen" onClick={onRead} />
    </div>
  );
}

/** Pages with a place and half-written things of their own, which stay while another tab is open. A chat keeps its own outside. */
const KEPT: View["kind"][] = ["settings", "calendar", "notes", "curriculum", "year"];

/** A page that is hidden has no effects and is only drawn again when something ends that was begun there. Before it was shown once, there is nothing of it. */
const Kept = memo(function Kept({ isShown, children }: { isShown: boolean; children: ReactNode }) {
  const [wasShown, setWasShown] = useState(isShown);
  if (isShown && !wasShown) setWasShown(true);
  if (!isShown && !wasShown) return null;
  return <Activity mode={isShown ? "visible" : "hidden"}>{children}</Activity>;
}, (before, after) => !before.isShown && !after.isShown);

/** The row with the tabs, below it the bar with all classes and chats, and beside it the page of the open tab. */
export function App() {
  const [listed, setListed] = useState<Class[] | null>(null);
  const classes = useMemo(
    () => listed && [...listed].sort((a, b) => compare(a.name, b.name)),
    [listed],
  );
  const [chats, setChats] = useState<ChatEntry[] | null>(null);
  const [settings, setSettings] = useState<Settings | null>(null);
  /** Why there are no settings. Then none are stored either, and the app works without them. */
  const [settingsProblem, setSettingsProblem] = useState<string | null>(null);
  const { accounts, problem: accountsProblem, renew: renewAccounts, look } = useAccounts();
  /** What the teacher has chosen on the start page for the next chat: a class, null for none, or nothing chosen yet. */
  const [startClass, setStartClass] = useState<number | null>();
  /** The part of the settings that was open last. */
  const [settingsPoint, setSettingsPoint] = useState<Point>("ai");
  /** A service was just connected, and the teacher reads where their content goes. */
  const [notice, setNotice] = useState<{ service: Service; free: boolean } | null>(null);
  /** Why the classes cannot be shown. */
  const [listProblem, setListProblem] = useState<string | null>(null);
  const [chatsProblem, setChatsProblem] = useState<string | null>(null);
  /** Messages that were not sent yet, by view. */
  const [drafts] = useState(() => new Map<string, string>());
  /** The files for them. */
  const [attached] = useState(() => new AllAttached());
  const speech = useSpeech(drafts);
  const backup = useBackup();
  const feedback = useFeedback();
  /** How a restore ended at this start, until the teacher has read it. */
  const [restoreEnd, setRestoreEnd] = useState<RestoreEnd | null>(null);
  const [choices] = useState(() => new Map<string, Choice>());
  /** Where the teacher was in each chat that they opened since the app was started. */
  const [positions] = useState(() => new Map<number, ReadingPosition>());
  /** The notices that were read since the app was started, also when that cannot be stored. */
  const [readNow, setReadNow] = useState<Service[]>([]);
  /** The first start is over, also when that cannot be stored. */
  const [isIntroduced, setIsIntroduced] = useState(false);
  /** How the teacher has arranged the panel with the files since the app was started. It counts also when it cannot be stored. */
  const [arranged, setArranged] = useState<FilesSettings | null>(null);
  /** Whether the bar is hidden, as the teacher has left it since the app was started. It counts also when it cannot be stored. */
  const [hiddenNow, setHiddenNow] = useState<boolean | null>(null);
  /** Where the teacher was in the documents beside the chats, by tab and path. */
  const [documentPlaces] = useState(() => new Map<string, DocumentPlace>());
  /** Marked places that were not sent yet, like `drafts`. */
  const [marks, setMarks] = useState<ReadonlyMap<string, MarkedPlace[]>>(new Map());
  /** Everything said and done in the chat that was opened last. */
  const [said, setSaid] = useState<{ chat: number; items: Item[] } | null>(null);
  const onItems = useCallback((chat: number, items: Item[]) => setSaid({ chat, items }), []);
  const unsent = useUnsent();
  const dropMarks = (place: string) => setMarks((known) => new Map(known).set(place, []));
  const handovers = useHandovers({
    drafts,
    attached,
    onGone: (place) => {
      dropMarks(place);
      unsent.tell(place, null);
    },
  });
  const { busy, problem, setProblem, run } = useAction();

  const files = arranged ?? settings?.files ?? CLOSED;
  const isBarHidden = hiddenNow ?? settings?.barHidden ?? false;
  const isEmpty = (view: View) => {
    if (view.kind !== "chat" || view.chat !== null || view.prepares || view.about) return false;
    const place = view.place ?? newIn(view.classId);
    const isWaiting = !view.place && view.classId !== null && handovers.all.has(view.classId);
    return !isWaiting && !drafts.get(place)?.trim() && attached.isEmptyAt(place) &&
      !marks.get(place)?.length &&
      !unsent.problems.has(place) && speech.speaking?.place !== place &&
      !speech.problems.has(place);
  };
  /** What is unfinished on the pages of classes, by tab. */
  const [unfinished] = useState(() => new Map<number, Set<string>>());
  const unfinishedIn = ({ id, view }: Tab) => {
    if (!isOfClass(view)) return null;
    const known = unfinished.get(id) ?? new Set();
    unfinished.set(id, known);
    return known;
  };
  const row = useTabs({
    isEmpty,
    isUnfinished: ({ id }) => (unfinished.get(id)?.size ?? 0) > 0,
    filesOpen: files.open,
  });
  const { tabs } = row;
  const tab = openTab(tabs);
  const { view } = tab;

  const begin = useLatest();
  const renew = useCallback(async () => {
    const isLast = begin();
    const result = await ask(commands.listClasses(), explain);
    if (!isLast()) return;
    if ("message" in result) return setListProblem(result.message);
    setListProblem(null);
    setListed(result.data);
  }, [begin]);

  // Also when the teacher comes back, for example after closing another window of the app, and on every other page: a class
  // can have got another name.
  useEffect(() => {
    void renew();
    const onFocus = () => void renew();
    globalThis.addEventListener("focus", onFocus);
    return () => globalThis.removeEventListener("focus", onFocus);
  }, [view, renew]);

  // A service can have ended the sign-in while the agent worked.
  useEffect(look, [view, look]);

  // The chats can only be opened with the classes. From then on the app tells every change.
  const canWatch = classes !== null;
  useEffect(() => {
    if (!canWatch) return;
    void ask(commands.watchChats(new Channel(setChats)), explain).then((result) =>
      setChatsProblem("message" in result ? result.message : null)
    );
  }, [canWatch]);

  useEffect(() => {
    void ask(commands.readSettings(), explain).then((result) => {
      if ("message" in result) setSettingsProblem(result.message);
      else setSettings(stored.current = result.data);
    });
  }, []);
  useEffect(() => {
    void ask(commands.restoreEnd(), explain).then((result) => {
      if ("data" in result) setRestoreEnd(result.data);
    });
  }, []);
  const stored = useRef<Settings | null>(null);
  const changes = useRef<Promise<unknown>>(Promise.resolve());
  /**
   * Changes the settings, one change after the other. They count as soon as they are stored. Returns why they are not. Without
   * settings there is nothing to change.
   */
  const change = useCallback((
    changed: (now: Settings) => Partial<Settings>,
    /** The problem that is known already, so that it is only logged once. */
    knownProblem: string | null = null,
  ) => {
    const done = changes.current.then(async () => {
      if (!stored.current) return null;
      const next = { ...stored.current, ...changed(stored.current) };
      const result = await ask(commands.writeSettings(next), explain, knownProblem);
      if ("message" in result) return result.message;
      setSettings(stored.current = next);
      return null;
    });
    changes.current = done;
    return done;
  }, []);

  const reading = useReading({
    settings: settings?.reading,
    onChange: (changed) => void change((now) => ({ reading: changed(now.reading) })),
  });
  const timetable = useTimetable();
  const update = useUpdate();
  /** What the teacher has chosen since the app was started. It counts also when it cannot be stored. */
  const [span, setSpan] = useState<CalendarSpan | null>(null);
  const [hidden, setHidden] = useState<Hidden | null>(null);
  const loading = useHolidays(settings?.state ?? null, view.kind === "calendar");
  /** Holidays take lessons out, so they are news about lessons too. */
  const newsOfLessons = useMemo(
    () => ({ holidays: loading.renewed, timetable: timetable.renewed }),
    [loading.renewed, timetable.renewed],
  );

  const connected = SERVICES.filter((service) => accounts?.[service].state === "connected");
  /** Whoever has a chat knows the app, also when it is older than the introduction. */
  const hasChat = (chats?.length ?? 0) > 0;
  useEffect(() => {
    // If it cannot be stored, the next start tries it again. The teacher has asked for nothing here.
    if (hasChat && settings && !settings.introduced) void change(() => ({ introduced: true }));
  }, [hasChat, settings, change]);
  const isFirstStart = settings !== null && !settings.introduced && !isIntroduced && !hasChat;
  /** The first start takes the place of every new chat. Beside it, the teacher can already give their class a name. */
  const isWelcome = isFirstStart &&
    (view.kind === "start" || (view.kind === "chat" && view.chat === null));

  const classNames = useMemo(
    () => new Map((classes ?? []).map(({ id, name }) => [id, name])),
    [classes],
  );

  const areas = useMemo(
    () => new Set((classes ?? []).filter(isArea).map(({ id }) => id)),
    [classes],
  );
  /** For everything that has to do with lessons. */
  const teaching = useMemo(() => ofKind("class", classes ?? []), [classes]);

  const colours = useMemo(
    () => new Map((classes ?? []).map(({ id, colour }) => [id, colour])),
    [classes],
  );

  const leaveNotices = useCallback(() => {
    setProblem(null);
    setNotice(null);
  }, [setProblem]);
  /** Shows a view in its tab, and beside a chat this document. */
  const { open: openInTab } = row;
  const go = useCallback((next: View, shown: ShownFile | null = null) => {
    leaveNotices();
    openInTab(next, shown);
  }, [leaveNotices, openInTab]);
  // The teacher has clicked a message of the computer. If it is about several chats, the bar has the list of them.
  useEffect(() => {
    const clicked = new Channel<number | null>((chat) =>
      go(chat === null ? { kind: "start" } : { kind: "chat", classId: null, chat })
    );
    // Without it, a click still brings the window to the front.
    void ask(commands.watchMessages(clicked), explain);
  }, [go]);
  const openChat = (chat: ChatEntry, item: number | null = null) =>
    go({ kind: "chat", classId: chat.class, chat: chat.id, item });

  // The tabs of the last time come back as soon as it is known what still exists. If that cannot be read, they stay stored.
  const [areTabsBack, setAreTabsBack] = useState(false);
  const isKnown = settings !== null && chats !== null && classes !== null;
  const { restore, drop } = row;
  useEffect(() => {
    if (areTabsBack || !isKnown) return;
    restore(settings, (view) => {
      if (view.kind === "chat" && view.chat !== null) {
        return chats.some(({ id }) => id === view.chat);
      }
      return !("classId" in view) || view.classId === null ||
        classes.some(({ id }) => id === view.classId);
    });
    setAreTabsBack(true);
  }, [areTabsBack, isKnown, settings, chats, classes, restore]);
  const wanted = JSON.stringify(storedTabs(tabs));
  const tabsProblem = useRef<string | null>(null);
  useEffect(() => {
    if (!areTabsBack || !stored.current) return;
    const { tabs: pages, openTab: last } = stored.current;
    if (JSON.stringify({ tabs: pages, openTab: last }) === wanted) return;
    void change(() => JSON.parse(wanted), tabsProblem.current).then((message) =>
      tabsProblem.current = message
    );
  }, [areTabsBack, wanted, change]);

  // A chat that was deleted has no tab. One that was just begun is not in the list yet.
  const listedChats = useRef<ReadonlySet<number> | null>(null);
  useEffect(() => {
    if (!chats) return;
    const now = new Set(chats.map(({ id }) => id));
    const before = listedChats.current;
    listedChats.current = now;
    drop((view) =>
      view.kind === "chat" && view.chat !== null && !now.has(view.chat) &&
      (before === null || before.has(view.chat))
    );
  }, [chats, drop]);

  const showTab = (id: number) => {
    if (id !== tabs.open) leaveNotices();
    row.show(id);
  };
  const [explainsClosing, setExplainsClosing] = useState(false);
  /** Also when that cannot be stored. */
  const wasExplained = useRef(false);
  const closeTab = (id: number) => {
    const closed = tabs.all.find((one) => one.id === id);
    if (!closed || id === START) return;
    if (id === tabs.open) leaveNotices();
    row.close(id);
    const isChat = closed.view.kind === "chat" && closed.view.chat !== null;
    if (!isChat || !settings || settings.tabsExplained || wasExplained.current) return;
    wasExplained.current = true;
    setExplainsClosing(true);
    void change(() => ({ tabsExplained: true }));
  };
  const reopenTab = () => {
    if (tabs.closed.length === 0) return;
    leaveNotices();
    row.reopen();
  };

  /** Takes the answer to the open question for the folder. Nothing while it is not open. */
  const [advice, setAdvice] = useState<
    { kind: ClassKind; onAnswer: (choice: FolderChoice | null) => void } | null
  >(null);
  /** Asks whether the teacher has a folder already or wants a new one. Returns nothing when they go back. */
  const advise = async (kind: ClassKind) => {
    const choice = await new Promise<FolderChoice | null>((onAnswer) =>
      setAdvice({ kind, onAnswer })
    );
    setAdvice(null);
    return choice;
  };
  /**
   * Lets the teacher make a class or an area with its folder. The page stays the same. Whoever calls this or `create` shows the advice
   * about the folder before: with `advise`, or on the page itself.
   */
  const createClass = async (kind: ClassKind, folder: FolderChoice) => {
    const result = folder === "existing"
      ? await ask(commands.createClass(kind), explain)
      : await ask(commands.createClassWithFolder(kind, folder.className), explain);
    if ("message" in result) return result;
    const created = result.data;
    // Read again and not added here, because a list that was asked for before or meanwhile can arrive as well.
    if (created) await renew();
    return { data: created?.id ?? null };
  };
  const create = (kind: ClassKind, folder: FolderChoice) =>
    run(async () => {
      const result = await createClass(kind, folder);
      if ("message" in result) return result.message;
      if (result.data !== null) {
        // Only a class with a folder that was there has the name of its folder and is asked for its own.
        go({ kind: "chat", classId: result.data, chat: null, isNew: folder === "existing" });
      }
      return null;
    });

  const chat = view.kind === "chat" ? view.chat : null;
  const inTabs = useMemo(
    () => new Set(tabs.all.flatMap(({ view }) => view.kind === "chat" ? view.chat ?? [] : [])),
    [tabs.all],
  );
  const entry = chats?.find(({ id }) => id === chat);
  /** The class of this page. A chat can get one while it is open. Nothing on a page about all of them. */
  const known = "classId" in view &&
    classes?.find(({ id }) => id === (entry ? entry.class : view.classId));
  const openId = known ? known.id : null;
  const kind = known ? known.kind : "class";

  /** The class whose files are beside the chat, also beside a new one. */
  const filed = view.kind === "chat" && known && notice === null && !isWelcome ? known : null;
  const newChat = () => {
    leaveNotices();
    const only = classes?.length === 1 ? classes[0].id : null;
    row.openNew(openId ?? only);
  };
  const switchBar = () => {
    const barHidden = !isBarHidden;
    // The keyboard would lose its place with the bar.
    if (document.querySelector(".bar")?.contains(document.activeElement)) {
      document.getElementById(BAR_BUTTON)?.focus();
    }
    setHiddenNow(barHidden);
    void change(() => ({ barHidden }));
  };
  useTabKeys({
    onNew: newChat,
    onClose: () => closeTab(tabs.open),
    onReopen: reopenTab,
    onStep: (by) => {
      if (tabs.all.length === 1) return;
      leaveNotices();
      row.step(by);
    },
    onBar: switchBar,
  });

  /** What the teacher does with the panel counts for this tab and for those that are opened from now on. */
  const arrange = (changed: Partial<FilesSettings>) => {
    const next = { ...files, ...changed };
    setArranged(next);
    if (changed.open !== undefined) row.change(tab.id, () => ({ filesOpen: next.open }));
    void change(() => ({ files: next }));
  };

  /** Shows a document of this class beside the chat. */
  const showFile = (classId: number, path: string, page?: number) => {
    row.change(tab.id, () => ({ shown: { classId, path, page } }));
    if (!tab.filesOpen) arrange({ open: true });
  };

  /** Where the start page and the calendar lead from a lesson or an exam. */
  const prepare = (prepares: Occasion, isSubstitution = false, shown: ShownFile | null = null) =>
    go({ kind: "chat", classId: prepares.class, chat: null, prepares, isSubstitution }, shown);
  const ways: Ways = {
    onPrepare: (occasion) => prepare(occasion),
    onOpenChat: openChat,
    onOpenFile: (chat, path, occasion) => {
      const shown = occasion.class === null ? null : { classId: occasion.class, path };
      if (chat) go({ kind: "chat", classId: chat.class, chat: chat.id }, shown);
      else prepare(occasion, false, shown);
    },
  };

  /** A new chat about something that the teacher has to do. */
  const aboutTodo: OnAboutTodo = ({ class: classId, text }) =>
    go({ kind: "chat", classId, chat: null, about: { kind: "todo", name: text } });

  const itemsOfChat = said !== null && said.chat === chat ? said.items : NO_ITEMS;
  /** What the teacher took into this class for a new chat. */
  const taken = openId === null ? undefined : handovers.all.get(openId);
  /** With a lesson or something else chosen, the new chat is about that one. The other waits until the class is opened without it. */
  const isChosen = view.kind === "chat" && (view.prepares || view.about || view.place);
  const handover = isChosen ? undefined : taken;
  /** The message that the marked places beside this chat go with. */
  const message = chat !== null
    ? `${chat}`
    : view.kind === "chat" && view.place
    ? view.place
    : handover?.place ?? newIn(openId);
  const places = (filed && marks.get(message)) || NO_PLACES;
  const changePlaces = (changed: (places: MarkedPlace[]) => MarkedPlace[]) =>
    setMarks((known) => new Map(known).set(message, changed(known.get(message) ?? NO_PLACES)));
  const marked = {
    places,
    onRemove: (place: MarkedPlace) => changePlaces((all) => all.filter((one) => one !== place)),
    onSent: (sent: MarkedPlace[]) =>
      changePlaces((all) => all.filter((one) => !sent.includes(one))),
    onReturned: (returned: MarkedPlace[]) => changePlaces((all) => [...returned, ...all]),
  };

  /** A new chat waits in this class with what was taken along or comes from a colleague. */
  const takeInto = (classId: number, taken: Taken) => {
    handovers.add(classId, taken);
    go({ kind: "chat", classId, chat: null });
  };

  /** A chat is gone, and its tab goes with it. */
  const onDeleted = (deleted: number) => {
    forget(attached.get(`${deleted}`) ?? []);
    attached.delete(`${deleted}`);
    positions.delete(deleted);
    row.drop((view) => view.kind === "chat" && view.chat === deleted);
  };

  const openContents = () => {
    const props = {
      chats: chats ?? NO_CHATS,
      chat,
      inTabs,
      onGo: go,
      onOpenChat: openChat,
      onDeleted,
    };
    if (!known) return <LooseChats classes={classes ?? []} {...props} />;
    return (
      <OpenClass
        key={known.id}
        known={known}
        others={teaching.filter(({ id }) => id !== known.id)}
        talk={talkIn(tab, known.id)}
        isNew={view.kind === "chat" && (view.isNew ?? false)}
        page={view.kind === "notes" || view.kind === "curriculum" || view.kind === "year"
          ? view.kind
          : null}
        onChanged={renew}
        onRemoved={() => {
          void renew();
          // Its lessons have gone with it.
          void timetable.onChanged();
          handovers.discard(known.id);
          // Their marked places are in its files.
          for (const { view } of [...tabs.all, ...tabs.closed.map(({ tab }) => tab)]) {
            if (view.kind === "chat" && view.place && view.classId === known.id) {
              dropMarks(view.place);
            }
          }
          row.dropClass(known.id);
        }}
        {...props}
      />
    );
  };
  const hasOpen = view.kind === "chat" || Boolean(known);

  /** The teacher has to read again where their content goes. */
  const forgetRead = (service: Service) => {
    const without = (services: Service[]) => services.filter((one) => one !== service);
    setReadNow(without);
    void change(({ noticed }) => ({ noticed: without(noticed) }))
      .then((message) => message && setSettingsProblem(message));
  };

  const accountsProps = accounts && {
    accounts,
    problem: accountsProblem,
    onChange: renewAccounts,
    onConnected: (service: Service, free: boolean) => {
      setNotice({ service, free });
      // It can be another server than the one of which they have read.
      if (service === "own") forgetRead(service);
    },
  };

  const gemini = accounts?.gemini;
  const access: Access = {
    connected,
    freeGemini: gemini?.state === "connected" && gemini.free,
    own: accounts?.ownModel ?? null,
  };
  const onRead = (service: Service) => {
    setReadNow((known) => [...known, service]);
    void change(({ noticed }) => ({ noticed: [...new Set([...noticed, service])] }))
      .then((message) => message && setSettingsProblem(message));
  };

  const newChats = settings?.newChats;
  const noticed = { services: [...settings?.noticed ?? [], ...readNow], onRead };
  /** A talk to get to know the teacher, or the class of this page. */
  const talkIn = (from: Tab, classId: number | null) =>
    connected.length > 0 && (settings || settingsProblem)
      ? {
        wanted: newChats,
        access,
        noticed,
        unsent,
        onBegun: (chat: number) => row.begin(from.id, { classId, chat }),
      }
      : null;

  const notesOf = (from: Tab, classId: number | null) => (
    <Notes
      key={classId}
      classId={classId}
      classNames={classNames}
      areas={areas}
      chats={chats}
      talk={talkIn(from, classId)}
    />
  );

  const holidays = {
    state: settings?.state ?? null,
    isUnreadable: settings === null && settingsProblem !== null,
    onChoose: (state: Settings["state"]) => change(() => ({ state })),
    loading,
  };

  const openSettings = (point: Point) => {
    setSettingsPoint(point);
    go({ kind: "settings" });
  };
  const openCalendarSettings = () => openSettings("calendar");

  const noticeOfService = notice && (
    <Notice
      {...notice}
      own={access.own}
      onRead={() => {
        onRead(notice.service);
        setNotice(null);
      }}
    />
  );
  /** A page that stays while another tab is open. */
  const keptPage = (from: Tab): ReactNode => {
    const { view } = from;
    switch (view.kind) {
      case "settings":
        return (
          <SettingsPage
            point={settingsPoint}
            onPoint={setSettingsPoint}
            accounts={accountsProps}
            accountsProblem={accountsProblem}
            access={access}
            settings={settings}
            isUnreadable={settings === null && settingsProblem !== null}
            onChange={(changed) => change(() => changed)}
            speech={speech}
            reading={reading}
            notes={notesOf(from, null)}
            holidays={holidays}
            timetable={timetable}
            classes={teaching}
            onNewClass={async () => {
              const folder = await advise("class");
              return folder ? createClass("class", folder) : { data: null };
            }}
            backup={backup}
            onFeedback={feedback.open}
          />
        );
      case "notes":
        return notesOf(from, view.classId);
      case "curriculum":
        return (
          <CurriculumPage
            key={view.classId}
            classId={view.classId}
            classNames={classNames}
            state={settings?.state ?? null}
            onSettings={openCalendarSettings}
          />
        );
      case "year": {
        const { classId, year } = view;
        return (
          <YearPage
            key={classId}
            classId={classId}
            year={year ?? null}
            onYear={(year) => row.change(from.id, () => ({ view: { ...view, year } }))}
            classNames={classNames}
            chats={chats}
            news={newsOfLessons}
            talk={talkIn(from, classId)}
            onPrepare={(occasion) => prepare(occasion)}
            onSequence={(name) =>
              go({ kind: "chat", classId, chat: null, about: { kind: "sequence", name } })}
            onSettings={openCalendarSettings}
          />
        );
      }
      case "calendar":
        return (
          <CalendarPage
            classes={classes ?? NO_CLASSES}
            chats={chats}
            holidays={holidays}
            timetable={timetable}
            span={span ?? settings?.calendarSpan ?? null}
            onSpan={(calendarSpan) => {
              setSpan(calendarSpan);
              void change(() => ({ calendarSpan }));
            }}
            hidden={hidden ?? settings?.hiddenInYear ?? NOTHING_HIDDEN}
            onHide={(hiddenInYear) => {
              setHidden(hiddenInYear);
              void change(() => ({ hiddenInYear }));
            }}
            onYear={(classId, year) => go({ kind: "year", classId, year })}
            onNotes={(classId) => go({ kind: "notes", classId })}
            onSubstitute={(occasion) => prepare(occasion, true)}
            {...ways}
            onAboutTodo={aboutTodo}
            onSettings={openCalendarSettings}
          />
        );
    }
    return null;
  };

  /** The page of the open tab if it is not one of those that stay. */
  const page = (): ReactNode => {
    // The settings are there all the same: a backup helps when the classes cannot be read.
    if (view.kind === "settings") return noticeOfService;
    if (!classes) return listProblem && <p role="alert">{listProblem}</p>;
    if (notice) return noticeOfService;
    if (KEPT.includes(view.kind)) return null;
    if (view.kind === "help") return <Help onAbout={() => openSettings("about")} />;
    if (!accountsProps) return <NoAccountsYet problem={accountsProblem} />;
    // Until everything is known, the start page would only appear for a moment.
    if (!(settings || settingsProblem) || !(chats || chatsProblem)) return null;
    if (isKnown && !areTabsBack) return null;
    if (isWelcome) {
      return (
        <Welcome
          accounts={accountsProps}
          connected={connected}
          classes={classes}
          busy={busy}
          onChooseFolder={(folder) => void create("class", folder)}
          talk={talkIn(tab, null)}
          backup={backup}
          onDone={() => {
            setIsIntroduced(true);
            void change(() => ({ introduced: true }))
              .then((message) => message && setSettingsProblem(message));
          }}
        />
      );
    }
    if (connected.length === 0) return <Connect {...accountsProps} />;
    const talking = {
      access,
      drafts,
      attached,
      speech,
      choices,
      noticed,
      unsent,
    };
    if (view.kind === "start") {
      const only = classes.length === 1 ? classes[0].id : null;
      const isThere = startClass === null || classes.some(({ id }) => id === startClass);
      const classId = startClass !== undefined && isThere ? startClass : only;
      return (
        <NewChat
          place={START_PLACE}
          classId={classId}
          kind={classes.find(({ id }) => id === classId)?.kind}
          classChoice={{ classes, onChoose: setStartClass }}
          wanted={newChats}
          {...talking}
          onBegun={(chat) => {
            setStartClass(undefined);
            row.begin(tab.id, { classId, chat });
          }}
        >
          <MissingFolders classes={classes} onFound={renew} />
          <Upcoming
            classNames={classNames}
            chats={chats ?? NO_CHATS}
            news={newsOfLessons}
            {...ways}
          />
          <TodosOfStart
            classes={classes}
            chats={chats}
            news={newsOfLessons}
            onAbout={aboutTodo}
          />
          <OpenLesson classes={teaching} onReady={takeInto} />
        </NewChat>
      );
    }
    if (view.kind !== "chat") return null;
    if (view.chat === null) {
      return (
        <NewChat
          key={message}
          place={message}
          classId={openId}
          kind={kind}
          classChoice={view.place === undefined ? undefined : {
            classes,
            onChoose: (classId) => {
              dropMarks(message);
              row.change(tab.id, () => ({ view: { ...view, classId }, shown: null }));
            },
          }}
          from={openId === null || !handover ? undefined : {
            handover,
            onChange: (summary) => handovers.write(openId, summary),
            onDiscard: () => handovers.discard(openId),
          }}
          wanted={newChats}
          {...talking}
          marked={marked}
          prepares={view.prepares}
          isSubstitution={view.isSubstitution}
          about={view.about}
          onForget={() => go({ kind: "chat", classId: openId, chat: null })}
          onBegun={(chat) => {
            // Of a chat that was discarded while it began, only the list says that it is there.
            if (openId !== null && handover && !handovers.onSent(openId, handover)) return;
            row.begin(tab.id, { classId: openId, chat });
          }}
        >
          {openId !== null && kind === "class" && (
            <NewSchoolYear
              key={openId}
              classId={openId}
              onLook={() => go({ kind: "curriculum", classId: openId })}
            />
          )}
        </NewChat>
      );
    }
    const { chat } = view;
    return (
      <Chat
        key={chat}
        chat={chat}
        reading={reading}
        entry={entry}
        classNames={classNames}
        place={view}
        positions={positions}
        handOver={{
          classes: teaching,
          items: itemsOfChat,
          onReady: takeInto,
        }}
        {...talking}
        marked={marked}
        onConnect={() => openSettings("ai")}
        onDeleted={() => onDeleted(chat)}
        onItems={onItems}
        classId={openId}
        kind={kind}
        onOpenFile={known ? (path, page) => showFile(known.id, path, page) : null}
        feedback={{ onEdit: feedback.edit, onAnswered: feedback.forget }}
      />
    );
  };

  const barProblems = {
    problem: problem ?? settingsProblem ?? (classes && listProblem),
    chatsProblem,
  };
  return (
    <ClassColours value={colours}>
      <div className={isBarHidden ? "app without-bar" : "app"}>
        <TabRow
          tabs={tabs.all}
          open={tabs.open}
          chats={chats ?? NO_CHATS}
          classNames={classNames}
          canReopen={tabs.closed.length > 0}
          bar={{
            isHidden: isBarHidden,
            news: newsInBar(chats ?? NO_CHATS, inTabs, update),
          }}
          onBar={switchBar}
          onShow={showTab}
          onClose={closeTab}
          onMove={row.move}
          onNew={newChat}
          onReopen={reopenTab}
          onCalendar={() => go({ kind: "calendar" })}
          onSettings={() => go({ kind: "settings" })}
          onHelp={() => go({ kind: "help" })}
          onAbout={() => openSettings("about")}
          onFeedback={feedback.open}
          onProblem={setProblem}
        />
        {/* Hidden, it keeps the words of the search and what is half written at a class. */}
        <Activity mode={isBarHidden ? "hidden" : "visible"}>
          <Bar
            view={view}
            classes={classes}
            chats={chats ?? NO_CHATS}
            inTabs={inTabs}
            open={hasOpen ? { classId: openId, contents: openContents() } : null}
            classNames={classNames}
            {...barProblems}
            busy={busy}
            update={update}
            onGo={go}
            onOpenChat={openChat}
            onDeleted={onDeleted}
            onCreate={async (kind) => {
              const folder = await advise(kind);
              if (folder) await create(kind, folder);
            }}
          />
        </Activity>
        <main className="sheet">
          <div role="tabpanel" id={PANEL} aria-labelledby={elementOf(tab.id)}>
            {filed && !tab.filesOpen && <FilesButton onOpen={() => arrange({ open: true })} />}
            {isBarHidden && <BarProblems {...barProblems} />}
            {restoreEnd && (
              <Hint onRead={() => setRestoreEnd(null)}>{aboutRestore(restoreEnd)}</Hint>
            )}
            {explainsClosing && (
              <Hint onRead={() => setExplainsClosing(false)}>{ABOUT_CLOSING}</Hint>
            )}
            {page()}
            {tabs.all.filter(({ view }) => KEPT.includes(view.kind)).map((one) => (
              // Behind a notice too, so that nothing gets lost that the teacher was just writing there.
              <Kept
                key={one.id}
                isShown={one === tab && notice === null &&
                  (classes !== null || one.view.kind === "settings")}
              >
                <Unfinished value={unfinishedIn(one)}>{keptPage(one)}</Unfinished>
              </Kept>
            ))}
          </div>
        </main>
        {filed && tab.filesOpen && (
          <FilesPanel
            key={filed.id}
            known={filed}
            tab={tab.id}
            chats={chats ?? NO_CHATS}
            ofChat={filesOf(itemsOfChat)}
            shown={tab.shown?.classId === filed.id ? tab.shown : null}
            placeIn={(path) => {
              const key = `${tab.id} ${path}`;
              const place = documentPlaces.get(key) ?? { page: 1, above: 0, zoom: 0 };
              documentPlaces.set(key, place);
              return place;
            }}
            places={places}
            onMark={(place) => changePlaces((all) => [...all, place])}
            width={files.width}
            onShow={(path) =>
              row.change(tab.id, () => ({
                shown: path === null ? null : { classId: filed.id, path },
              }))}
            onWidth={(width) => arrange({ width })}
            onClose={() => arrange({ open: false })}
            onChanged={renew}
          />
        )}
        {advice && (
          <FolderDialog
            kind={advice.kind}
            onChoose={advice.onAnswer}
            onClose={() => advice.onAnswer(null)}
          />
        )}
        {feedback.isOpen && <FeedbackPanel feedback={feedback} />}
      </div>
    </ClassColours>
  );
}
