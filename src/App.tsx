import { Channel } from "@tauri-apps/api/core";
import { House } from "lucide-react";
import { useCallback, useEffect, useMemo, useState } from "react";
import {
  type ChatEntry_Serialize as ChatEntry,
  type Class_Serialize as Class,
  commands,
} from "./bindings.ts";
import { Brand } from "./Brand.tsx";
import { ClassPage } from "./ClassPage.tsx";
import { LoosePage } from "./LoosePage.tsx";
import { Notes } from "./Notes.tsx";
import { Overview } from "./Overview.tsx";
import { ask, explain } from "./problems.ts";
import { useAction } from "./useAction.ts";

const NO_CHATS: ChatEntry[] = [];

/** What the teacher looks at beside the start page. */
type Open = {
  /** Nothing for a chat without a class. */
  classId: number | null;
  /** Nothing for a chat that has not begun. */
  chat: number | null;
  /** The class was just made and has only the name of its folder. */
  isNew?: boolean;
};

/** The start page with all classes and chats, or the page with one chat. */
export function App() {
  const [classes, setClasses] = useState<Class[] | null>(null);
  const [chats, setChats] = useState<ChatEntry[] | null>(null);
  const [open, setOpen] = useState<Open | null>(null);
  /** The teacher looks at everything that the agent remembers. */
  const [showsNotes, setShowsNotes] = useState(false);
  /** Why the classes cannot be shown. */
  const [listProblem, setListProblem] = useState<string | null>(null);
  const [chatsProblem, setChatsProblem] = useState<string | null>(null);
  /** Messages that were not sent yet, by chat. */
  const [drafts] = useState(() => new Map<string, string>());
  const { busy, problem, setProblem, run } = useAction();

  const renew = useCallback(async () => {
    const result = await ask(commands.listClasses(), explain);
    if ("message" in result) return setListProblem(result.message);
    setListProblem(null);
    setClasses(result.data);
  }, []);

  // Also when the teacher comes back, for example after closing another window of the app, and on every other page: a class
  // can have got another name.
  useEffect(() => {
    void renew();
    const onFocus = () => void renew();
    globalThis.addEventListener("focus", onFocus);
    return () => globalThis.removeEventListener("focus", onFocus);
  }, [open, renew]);

  // The chats can only be opened with the classes. From then on the app tells every change.
  const canWatch = classes !== null;
  useEffect(() => {
    if (!canWatch) return;
    void ask(commands.watchChats(new Channel(setChats)), explain).then((result) =>
      setChatsProblem("message" in result ? result.message : null)
    );
  }, [canWatch]);

  const create = () =>
    run(async () => {
      const result = await ask(commands.createClass(), explain);
      if ("message" in result) return result.message;
      const created = result.data;
      if (created) {
        setClasses((known) => [...known ?? [], created]);
        setOpen({ classId: created.id, chat: null, isNew: true });
      }
      return null;
    });

  const openLicences = () =>
    run(async () => {
      const result = await ask(commands.openLicences(), explain);
      return "message" in result ? result.message : null;
    });

  const classNames = useMemo(
    () => new Map((classes ?? []).map(({ id, name }) => [id, name])),
    [classes],
  );

  const show = (next: Open) => {
    setProblem(null);
    setOpen(next);
  };
  if (open) {
    // A chat can get a class while it is open.
    const entry = chats?.find(({ id }) => id === open.chat);
    const classId = entry ? entry.class : open.classId;
    const known = classes?.find(({ id }) => id === classId);
    const page = {
      chats: chats ?? NO_CHATS,
      chat: open.chat,
      classNames,
      drafts,
      onOpenChat: (chat: number | null) => {
        const next = chats?.find(({ id }) => id === chat);
        show({ classId: next ? next.class : classId, chat });
      },
      onDeleted: (chat: number) =>
        // The teacher can have opened another one in the meantime.
        setOpen((now) => (now?.chat === chat ? { classId, chat: null } : now)),
      onClose: () => setOpen(null),
    };
    return known
      ? <ClassPage key={known.id} known={known} isNew={open.isNew ?? false} {...page} />
      : <LoosePage classes={classes ?? []} {...page} />;
  }
  if (showsNotes) {
    return (
      <div className="app">
        <aside className="bar">
          <Brand />
          <nav>
            <button type="button" className="plain" onClick={() => setShowsNotes(false)}>
              <House />Startseite
            </button>
          </nav>
          <h1>Gedächtnis</h1>
        </aside>
        <main className="chat">
          <Notes classId={null} classNames={classNames} chats={chats} />
        </main>
      </div>
    );
  }
  return (
    <Overview
      classes={classes}
      chats={chats}
      problem={problem ?? listProblem}
      chatsProblem={chatsProblem}
      busy={busy}
      onOpen={(classId) => show({ classId, chat: null })}
      onOpenChat={(chat) => show({ classId: chat.class, chat: chat.id })}
      onCreate={create}
      onOpenNotes={() => setShowsNotes(true)}
      onOpenLicences={openLicences}
    />
  );
}
