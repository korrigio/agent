import { Channel } from "@tauri-apps/api/core";
import { X } from "lucide-react";
import { type ReactNode, useCallback, useEffect, useMemo, useRef, useState } from "react";
import { Connect, NoAccountsYet, Notice, useAccounts } from "./Accounts.tsx";
import { type AllAttached, forget } from "./Attached.tsx";
import { Bar, type View } from "./Bar.tsx";
import { CalendarPage } from "./CalendarPage.tsx";
import {
  type CalendarSpan,
  type ChatEntry_Serialize as ChatEntry,
  type Choice,
  type Class_Serialize as Class,
  commands,
  type FilesPanel_Serialize as FilesSettings,
  type Item_Serialize as Item,
  type MarkedPlace,
  type Occasion_Serialize as Occasion,
  type RestoreEnd,
  type Service,
  type Settings_Serialize as Settings,
} from "./bindings.ts";
import { Chat } from "./Chat.tsx";
import { CurriculumPage, NewSchoolYear } from "./CurriculumPage.tsx";
import { IconButton } from "./IconButton.tsx";
import { LooseChats } from "./LooseChats.tsx";
import { MissingFolders } from "./MissingFolders.tsx";
import type { Access } from "./models.ts";
import { NewChat, newIn } from "./NewChat.tsx";
import { Notes } from "./Notes.tsx";
import { OpenClass } from "./OpenClass.tsx";
import { compare, time } from "./Files.tsx";
import { FeedbackPanel, useFeedback } from "./Feedback.tsx";
import { FilesButton, filesOf, FilesPanel } from "./FilesPanel.tsx";
import type { Ways } from "./Prepared.tsx";
import { ask, explain } from "./problems.ts";
import type { ReadingPosition } from "./readingPosition.ts";
import { type Point, SettingsPage } from "./SettingsPage.tsx";
import { useAction, useLatest } from "./useAction.ts";
import { useBackup } from "./useBackup.ts";
import { useHandovers } from "./useHandovers.ts";
import { useHolidays } from "./useHolidays.ts";
import { useSpeech } from "./useSpeech.ts";
import { Upcoming } from "./Upcoming.tsx";
import { useTimetable } from "./useTimetable.ts";
import { Help, Welcome } from "./Welcome.tsx";

const NO_CHATS: ChatEntry[] = [];
const NO_CLASSES: Class[] = [];
const NO_ITEMS: Item[] = [];
const NO_PLACES: MarkedPlace[] = [];
const SERVICES: Service[] = ["chatGpt", "gemini"];
/** The panel with the files as long as there are no settings, see `FilesPanel` in `src-tauri/src/settings.rs`. */
const CLOSED: FilesSettings = { open: false, width: 440 };

/** What the teacher reads once after the app has started with a backup. */
function Restored({ end, onRead }: { end: RestoreEnd; onRead: () => void }) {
  return (
    <div role="status" className="restored">
      <p>
        {end.kind === "restored"
          ? `Deine Sicherung vom ${time(end.made)} Uhr ist zurückgeholt.`
          : "Die Sicherung ließ sich nicht zurückholen. In der App ist alles wie vorher."}
      </p>
      <IconButton icon={X} name="Schließen" label="Hinweis schließen" onClick={onRead} />
    </div>
  );
}

/** The bar with all classes and chats, and beside it one page. */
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
  const [view, setView] = useState<View>({ kind: "start" });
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
  const [attached] = useState<AllAttached>(() => new Map());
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
  /** The document beside the chats of a class, and a page of it to go to. */
  const [shown, setShown] = useState<{ classId: number; path: string; page?: number } | null>(null);
  /** Marked places that were not sent yet, like `drafts`. */
  const [marks, setMarks] = useState<ReadonlyMap<string, MarkedPlace[]>>(new Map());
  /** Everything said and done in the chat that was opened last. */
  const [said, setSaid] = useState<{ chat: number; items: Item[] } | null>(null);
  const onItems = useCallback((chat: number, items: Item[]) => setSaid({ chat, items }), []);
  const handovers = useHandovers({
    drafts,
    attached,
    onGone: (place) => setMarks((known) => new Map(known).set(place, [])),
  });
  const { busy, problem, setProblem, run } = useAction();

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
  const change = useCallback((changed: (now: Settings) => Partial<Settings>) => {
    const done = changes.current.then(async () => {
      if (!stored.current) return null;
      const next = { ...stored.current, ...changed(stored.current) };
      const result = await ask(commands.writeSettings(next), explain);
      if ("message" in result) return result.message;
      setSettings(stored.current = next);
      return null;
    });
    changes.current = done;
    return done;
  }, []);

  const timetable = useTimetable();
  /** What the teacher has chosen since the app was started. It counts also when it cannot be stored. */
  const [span, setSpan] = useState<CalendarSpan | null>(null);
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

  const go = useCallback((next: View) => {
    setProblem(null);
    setNotice(null);
    setView(next);
  }, [setProblem]);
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

  /** Lets the teacher make a class with its folder. The page stays the same. */
  const createClass = async () => {
    const result = await ask(commands.createClass(), explain);
    if ("message" in result) return result;
    const created = result.data;
    // Read again and not added here, because a list that was asked for before or meanwhile can arrive as well.
    if (created) await renew();
    return { data: created?.id ?? null };
  };
  const create = () =>
    run(async () => {
      const result = await createClass();
      if ("message" in result) return result.message;
      if (result.data !== null) {
        go({ kind: "chat", classId: result.data, chat: null, isNew: true });
      }
      return null;
    });

  const openLicences = () =>
    run(async () => {
      const result = await ask(commands.openLicences(), explain);
      return "message" in result ? result.message : null;
    });

  const chat = view.kind === "chat" ? view.chat : null;
  const entry = chats?.find(({ id }) => id === chat);
  /** The class of this page. A chat can get one while it is open. Nothing on a page about all of them. */
  const known = "classId" in view &&
    classes?.find(({ id }) => id === (entry ? entry.class : view.classId));
  const openId = known ? known.id : null;

  /** The class whose files are beside the chat, also beside a new one. */
  const filed = view.kind === "chat" && known && notice === null && !isWelcome ? known : null;
  const files = arranged ?? settings?.files ?? CLOSED;
  const arrange = (changed: Partial<FilesSettings>) => {
    const next = { ...files, ...changed };
    setArranged(next);
    void change(() => ({ files: next }));
  };

  /** Shows a document of this class beside the chat. */
  const showFile = (classId: number, path: string, page?: number) => {
    setShown({ classId, path, page });
    if (!files.open) arrange({ open: true });
  };

  /** Where the start page and the calendar lead from a lesson or an exam. */
  const prepare = (prepares: Occasion, isSubstitution = false) =>
    go({ kind: "chat", classId: prepares.class, chat: null, prepares, isSubstitution });
  const ways: Ways = {
    onPrepare: (occasion) => prepare(occasion),
    onOpenChat: openChat,
    onOpenFile: (chat, path, occasion) => {
      if (chat) openChat(chat);
      else prepare(occasion);
      if (occasion.class !== null) showFile(occasion.class, path);
    },
  };

  const itemsOfChat = said !== null && said.chat === chat ? said.items : NO_ITEMS;
  /** What the teacher took along into this class for a new chat. */
  const taken = openId === null ? undefined : handovers.all.get(openId);
  /** With a lesson chosen, the new chat is about that one. The other waits until the class is opened without it. */
  const handover = view.kind === "chat" && view.prepares ? undefined : taken;
  /** The message that the marked places beside this chat go with. */
  const message = chat === null ? handover?.place ?? newIn(openId) : `${chat}`;
  const places = (filed && marks.get(message)) || NO_PLACES;
  const changePlaces = (changed: (places: MarkedPlace[]) => MarkedPlace[]) =>
    setMarks((known) => new Map(known).set(message, changed(known.get(message) ?? NO_PLACES)));
  const marked = {
    places,
    onRemove: (place: MarkedPlace) => changePlaces((all) => all.filter((one) => one !== place)),
    onSent: (sent: MarkedPlace[]) =>
      changePlaces((all) => all.filter((one) => !sent.includes(one))),
  };

  /** A chat is gone. If it is the open one, a new one takes its place; the teacher can have opened another one meanwhile. */
  const onDeleted = (deleted: number) => {
    forget(attached.get(`${deleted}`) ?? []);
    attached.delete(`${deleted}`);
    positions.delete(deleted);
    setView((now) =>
      now.kind === "chat" && now.chat === deleted
        ? { kind: "chat", classId: openId, chat: null }
        : now
    );
  };

  const openContents = () => {
    const props = { chats: chats ?? NO_CHATS, chat, onGo: go, onOpenChat: openChat, onDeleted };
    if (!known) return <LooseChats classes={classes ?? []} {...props} />;
    return (
      <OpenClass
        key={known.id}
        known={known}
        isNew={view.kind === "chat" && (view.isNew ?? false)}
        page={view.kind === "notes" || view.kind === "curriculum" ? view.kind : null}
        onChanged={renew}
        onRemoved={() => {
          void renew();
          // Its lessons have gone with it.
          void timetable.onChanged();
          handovers.discard(known.id);
          // The teacher can be somewhere else by now. A chat that got its class while it was open does not name it here.
          setView((now) =>
            now === view || ("classId" in now && now.classId === known.id) ? { kind: "start" } : now
          );
        }}
        {...props}
      />
    );
  };
  const hasOpen = view.kind === "chat" || Boolean(known);

  const accountsProps = accounts && {
    accounts,
    problem: accountsProblem,
    onChange: renewAccounts,
    onConnected: (service: Service, free: boolean) => setNotice({ service, free }),
  };

  const gemini = accounts?.gemini;
  const access: Access = {
    connected,
    freeGemini: gemini?.state === "connected" && gemini.free,
  };
  const onRead = (service: Service) => {
    setReadNow((known) => [...known, service]);
    void change(({ noticed }) => ({ noticed: [...new Set([...noticed, service])] }))
      .then((message) => message && setSettingsProblem(message));
  };

  const wanted = settings?.newChats;
  const noticed = { services: [...settings?.noticed ?? [], ...readNow], onRead };
  /** A talk to get to know the teacher, or the class of this page. */
  const talkIn = (classId: number | null) =>
    connected.length > 0 && (settings || settingsProblem)
      ? {
        wanted,
        access,
        noticed,
        onBegun: (chat: number) => go({ kind: "chat", classId, chat }),
      }
      : null;

  const notesOf = (classId: number | null) => (
    <Notes
      key={classId}
      classId={classId}
      classNames={classNames}
      chats={chats}
      talk={talkIn(classId)}
    />
  );

  const holidays = {
    state: settings?.state ?? null,
    isUnreadable: settings === null && settingsProblem !== null,
    onChoose: (state: Settings["state"]) => change(() => ({ state })),
    loading,
  };

  const openCalendarSettings = () => {
    setSettingsPoint("calendar");
    go({ kind: "settings" });
  };

  const page = (): ReactNode => {
    const noticeOfService = notice && (
      <Notice
        {...notice}
        onRead={() => {
          onRead(notice.service);
          setNotice(null);
        }}
      />
    );
    if (view.kind === "settings") {
      // They stay behind the notice, so that nothing gets lost that the teacher was just writing there.
      return (
        <>
          {noticeOfService}
          <SettingsPage
            hidden={notice !== null}
            point={settingsPoint}
            onPoint={setSettingsPoint}
            accounts={accountsProps}
            accountsProblem={accountsProblem}
            access={access}
            settings={settings}
            isUnreadable={settings === null && settingsProblem !== null}
            onChange={(changed) => change(() => changed)}
            speech={speech}
            notes={notesOf(null)}
            holidays={holidays}
            timetable={timetable}
            classes={classes ?? NO_CLASSES}
            onNewClass={createClass}
            backup={backup}
            busy={busy}
            onOpenLicences={openLicences}
          />
        </>
      );
    }
    // The settings are there all the same: a backup helps when the classes cannot be read.
    if (!classes) return listProblem && <p role="alert">{listProblem}</p>;
    if (notice) return noticeOfService;
    switch (view.kind) {
      case "help":
        return <Help />;
      case "notes":
        return notesOf(view.classId);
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
      case "calendar":
        return (
          <CalendarPage
            classes={classes}
            chats={chats}
            holidays={holidays}
            timetable={timetable}
            span={span ?? settings?.calendarSpan ?? null}
            onSpan={(calendarSpan) => {
              setSpan(calendarSpan);
              void change(() => ({ calendarSpan }));
            }}
            onNotes={(classId) => go({ kind: "notes", classId })}
            onSubstitute={(occasion) => prepare(occasion, true)}
            {...ways}
            onSettings={openCalendarSettings}
          />
        );
    }
    if (!accountsProps) return <NoAccountsYet problem={accountsProblem} />;
    // Until everything is known, the start page would only appear for a moment.
    if (!(settings || settingsProblem) || !(chats || chatsProblem)) return null;
    if (isWelcome) {
      return (
        <Welcome
          accounts={accountsProps}
          connected={connected}
          classes={classes}
          busy={busy}
          onChooseFolder={create}
          talk={talkIn(null)}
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
    };
    if (view.kind === "start") {
      const only = classes.length === 1 ? classes[0].id : null;
      const isThere = startClass === null || classes.some(({ id }) => id === startClass);
      const classId = startClass !== undefined && isThere ? startClass : only;
      return (
        <NewChat
          classId={classId}
          classChoice={{ classes, onChoose: setStartClass }}
          wanted={wanted}
          {...talking}
          onBegun={(chat) => {
            setStartClass(undefined);
            go({ kind: "chat", classId, chat });
          }}
        >
          <MissingFolders classes={classes} onFound={renew} />
          <Upcoming
            classNames={classNames}
            chats={chats ?? NO_CHATS}
            news={newsOfLessons}
            {...ways}
          />
        </NewChat>
      );
    }
    if (view.chat === null) {
      return (
        <NewChat
          key={message}
          classId={openId}
          from={openId === null || !handover ? undefined : {
            handover,
            onChange: (summary) => handovers.write(openId, summary),
            onDiscard: () => handovers.discard(openId),
          }}
          wanted={wanted}
          {...talking}
          marked={marked}
          prepares={view.prepares}
          isSubstitution={view.isSubstitution}
          onForget={() => go({ kind: "chat", classId: openId, chat: null })}
          onBegun={(chat) => {
            if (openId !== null && handover) handovers.onSent(openId);
            go({ kind: "chat", classId: openId, chat });
          }}
        >
          {openId !== null && (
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
        entry={entry}
        place={view}
        positions={positions}
        handOver={{
          classes,
          items: itemsOfChat,
          onReady: (classId, ready) => {
            handovers.add(classId, chat, ready);
            go({ kind: "chat", classId, chat: null });
          },
        }}
        {...talking}
        marked={marked}
        onConnect={() => {
          setSettingsPoint("ai");
          go({ kind: "settings" });
        }}
        onDeleted={() => onDeleted(chat)}
        onItems={onItems}
        onOpenFile={known ? (path, page) => showFile(known.id, path, page) : null}
      />
    );
  };

  return (
    <div className="app">
      <Bar
        view={view}
        classes={classes}
        chats={chats ?? NO_CHATS}
        open={hasOpen ? { classId: openId, contents: openContents() } : null}
        classNames={classNames}
        problem={problem ?? settingsProblem ?? (classes && listProblem)}
        chatsProblem={chatsProblem}
        busy={busy}
        onGo={go}
        onOpenChat={openChat}
        onDeleted={onDeleted}
        onCreate={create}
        onFeedback={feedback.open}
      />
      <main className="sheet">
        {filed && !files.open && <FilesButton onOpen={() => arrange({ open: true })} />}
        {restoreEnd && <Restored end={restoreEnd} onRead={() => setRestoreEnd(null)} />}
        {page()}
      </main>
      {filed && files.open && (
        <FilesPanel
          key={filed.id}
          known={filed}
          chats={chats ?? NO_CHATS}
          ofChat={filesOf(itemsOfChat)}
          shown={shown?.classId === filed.id ? shown : null}
          places={places}
          onMark={(place) => changePlaces((all) => [...all, place])}
          width={files.width}
          onShow={(path) => setShown(path === null ? null : { classId: filed.id, path })}
          onWidth={(width) => arrange({ width })}
          onClose={() => arrange({ open: false })}
          onChanged={renew}
        />
      )}
      {feedback.isOpen && <FeedbackPanel feedback={feedback} />}
    </div>
  );
}
