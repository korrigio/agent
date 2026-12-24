import { Brain, House, MessageSquarePlus, SquarePen } from "lucide-react";
import { useCallback, useRef, useState } from "react";
import {
  type ChatEntry_Serialize as ChatEntry,
  type Class_Serialize as Class,
  commands,
  type Listing_Serialize as Listing,
} from "./bindings.ts";
import { Brand } from "./Brand.tsx";
import { Chat } from "./Chat.tsx";
import { ChatList, OtherChats } from "./ChatList.tsx";
import { EditClass } from "./EditClass.tsx";
import { FileList, type History, Undo } from "./Files.tsx";
import { IconButton } from "./IconButton.tsx";
import { Notes } from "./Notes.tsx";
import { ask, explain } from "./problems.ts";
import { useAction, useChanges } from "./useAction.ts";

/** What every page with a chat gets. */
export type ChatPage = {
  /** All chats, the newest first. */
  chats: ChatEntry[];
  /** The open one. Nothing if it has not begun. */
  chat: number | null;
  classNames: Map<number, string>;
  /** Messages that were not sent yet, by chat. */
  drafts: Map<string, string>;
  /** Nothing opens a new one. */
  onOpenChat: (chat: number | null) => void;
  /** The chat is gone. If it was open, a new one takes its place. */
  onDeleted: (chat: number) => void;
  onClose: () => void;
};

/** One class: its chats and files on the left, the open chat on the right. */
export function ClassPage({ known, isNew, ...page }: {
  /** The class as the overview knew it. */
  known: Class;
  /** It was just made and has only the name of its folder. */
  isNew: boolean;
} & ChatPage) {
  const { id } = known;
  const { chats, classNames, onClose } = page;
  /** The memory is shown in place of the chat. */
  const [showsNotes, setShowsNotes] = useState(false);
  const chat = showsNotes ? null : page.chat;
  const onOpenChat = (chat: number | null) => {
    setShowsNotes(false);
    page.onOpenChat(chat);
  };
  const [listing, setListing] = useState<Listing | null>(null);
  const [history, setHistory] = useState<History | null>(null);
  const [editing, setEditing] = useState(isNew);
  const [naming, setNaming] = useState(isNew);
  /** Why the list may be out of date. */
  const [listProblem, setListProblem] = useState<string | null>(null);
  const action = useAction();
  const { busy, problem, setProblem, run } = action;
  const shown = useRef<number | null>(null);

  const showHistory = useCallback(async (document: number | null) => {
    shown.current = document;
    if (document === null) return setHistory(null);
    const result = await ask(commands.showHistory(id, document), explain);
    // Another history can have been opened or this one closed in the meantime.
    if (shown.current !== document) return;
    if ("data" in result) setHistory({ document, entries: result.data });
    else setProblem(result.message);
  }, [id, setProblem]);

  const renew = useCallback(async () => {
    const result = await ask(commands.listFiles(id), explain);
    if ("message" in result) return setListProblem(result.message);
    setListProblem(null);
    setListing(result.data);
    if (shown.current !== null) await showHistory(shown.current);
  }, [id, showHistory]);

  // The teacher comes back from Word or the file manager, where files can have changed. A new list of chats can mean
  // that the agent has saved something, also in a chat that is not open.
  const change = useChanges(action, renew, chats);

  const remove = () =>
    run(async () => {
      const result = await ask(commands.removeClass(id), explain);
      if ("message" in result) return result.message;
      onClose();
      return null;
    });

  const openFile = (path: string) => change(() => commands.openFile(id, path));

  const { name, folders } = listing ?? known;
  const message = problem ?? listProblem;
  const own = chats.filter((one) => one.class === id);
  const agentWorks = own.some((one) => one.state === "working");
  const fixed = busy || agentWorks;
  return (
    <div className="app">
      <aside className="bar">
        <Brand />
        <nav>
          <button type="button" className="plain" onClick={onClose} disabled={busy}>
            <House />Startseite
          </button>
          <button
            type="button"
            className="plain"
            aria-pressed={showsNotes}
            onClick={() => setShowsNotes(!showsNotes)}
          >
            <Brain />Gedächtnis
          </button>
        </nav>
        <div className="title">
          <h1>{name}</h1>
          <IconButton
            icon={SquarePen}
            name="Klasse bearbeiten"
            aria-expanded={editing}
            onClick={() => {
              setEditing(!editing);
              setNaming(false);
            }}
            disabled={busy}
            unavailable={agentWorks ? "Das geht wieder, sobald der Agent fertig ist." : undefined}
          />
        </div>
        {message && <p role="alert">{message}</p>}
        {editing && (
          <EditClass
            name={name}
            folders={folders}
            naming={naming}
            busy={fixed}
            onRename={(name) =>
              change(() => commands.renameClass(id, name), () => {
                setEditing(false);
                setNaming(false);
              })}
            onLink={() => change(() => commands.linkFolder(id))}
            onUnlink={(folder) => change(() => commands.unlinkFolder(id, folder))}
            onRemove={remove}
          />
        )}
        {!editing && (
          <section aria-label="Chats">
            <div className="section-head">
              <h2>Chats</h2>
              <button type="button" onClick={() => onOpenChat(null)}>
                <MessageSquarePlus />Neuer Chat
              </button>
            </div>
            <ChatList
              chats={own}
              open={chat}
              onOpen={({ id }) => onOpenChat(id)}
              onDeleted={page.onDeleted}
            />
          </section>
        )}
        <OtherChats
          chats={chats.filter((one) => one.class !== id)}
          classNames={classNames}
          onOpen={({ id }) => onOpenChat(id)}
        />
        {!editing && listing?.last_change && (
          <Undo
            change={listing.last_change}
            busy={busy}
            onUndo={(answer) => change(() => commands.undoChange(id, answer))}
          />
        )}
        {!editing && listing && (
          <FileList
            listing={listing}
            history={history}
            busy={busy}
            onOpen={openFile}
            onShowHistory={showHistory}
            onRestore={(entry) => change(() => commands.restoreVersion(id, entry))}
          />
        )}
      </aside>
      {showsNotes
        ? (
          <main className="chat">
            <Notes classId={id} classNames={classNames} chats={chats} />
          </main>
        )
        : <Chat classId={id} page={page} onOpenFile={openFile} />}
    </div>
  );
}
