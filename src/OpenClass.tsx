import { Brain, MessageSquarePlus, SquarePen, Users } from "lucide-react";
import { useCallback, useEffect, useRef, useState } from "react";
import {
  type ChatEntry_Serialize as ChatEntry,
  type Class_Serialize as Class,
  commands,
  type Listing_Serialize as Listing,
} from "./bindings.ts";
import { BarLink, type View } from "./Bar.tsx";
import { ChatList } from "./ChatList.tsx";
import { EditClass } from "./EditClass.tsx";
import { FileList, type History, Undo } from "./Files.tsx";
import { IconButton } from "./IconButton.tsx";
import { ask, explain } from "./problems.ts";
import { useAction, useChanges } from "./useAction.ts";

/** What belongs to the open class or to the chats without one, in the bar. */
export type OpenProps = {
  /** All chats, the newest first. */
  chats: ChatEntry[];
  /** The open one. */
  chat: number | null;
  onGo: (view: View) => void;
  onOpenChat: (chat: ChatEntry) => void;
  /** The chat is gone. If it was open, a new one takes its place. */
  onDeleted: (chat: number) => void;
};

/** The open class with its chats and files. */
export function OpenClass({ known, isNew, showsNotes, onRenamed, onRemoved, ...props }: {
  /** The class as the list of all classes knows it. */
  known: Class;
  /** It was just made and has only the name of its folder. */
  isNew: boolean;
  /** What the agent remembers about it is open. */
  showsNotes: boolean;
  onRenamed: () => void;
  onRemoved: () => void;
} & OpenProps) {
  const { id } = known;
  const { chats, chat, onGo, onOpenChat, onDeleted } = props;
  const [listing, setListing] = useState<Listing | null>(null);
  const [history, setHistory] = useState<History | null>(null);
  const [editing, setEditing] = useState(isNew);
  const [naming, setNaming] = useState(isNew);
  /** Why the list may be out of date. */
  const [listProblem, setListProblem] = useState<string | null>(null);
  const action = useAction();
  const { busy, problem, setProblem, run } = action;
  const shown = useRef<number | null>(null);
  const title = useRef<HTMLDivElement>(null);

  // It can lie outside the visible part of the list when one of its chats was opened elsewhere.
  useEffect(() => {
    // Newer browsers return something here, which React would take for the end of the effect.
    title.current?.scrollIntoView({ block: "nearest" });
  }, []);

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
      onRemoved();
      return null;
    });

  const { name, folders } = listing ?? known;
  const message = problem ?? listProblem;
  const own = chats.filter((one) => one.class === id);
  const agentWorks = own.some((one) => one.state === "working");
  return (
    <div className="open-class" aria-busy={busy}>
      <div className="title" ref={title}>
        <Users />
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
      {editing
        ? (
          <EditClass
            name={name}
            folders={folders}
            naming={naming}
            busy={busy || agentWorks}
            onRename={(name) =>
              change(() => commands.renameClass(id, name), () => {
                setEditing(false);
                setNaming(false);
                onRenamed();
              })}
            onLink={() => change(() => commands.linkFolder(id))}
            onUnlink={(folder) => change(() => commands.unlinkFolder(id, folder))}
            onRemove={remove}
          />
        )
        : (
          <>
            <div className="bar-links">
              <BarLink
                icon={MessageSquarePlus}
                name="Neuer Chat"
                isHere={chat === null && !showsNotes}
                onClick={() => onGo({ kind: "chat", classId: id, chat: null })}
              />
              <BarLink
                icon={Brain}
                name="Gedächtnis"
                isHere={showsNotes}
                onClick={() => onGo({ kind: "notes", classId: id })}
              />
            </div>
            {own.length > 0 && (
              <section aria-label="Chats">
                <h2>Chats</h2>
                <ChatList chats={own} open={chat} onOpen={onOpenChat} onDeleted={onDeleted} />
              </section>
            )}
            {listing?.last_change && (
              <Undo
                change={listing.last_change}
                busy={busy}
                onUndo={(answer) => change(() => commands.undoChange(id, answer))}
              />
            )}
            {listing && (
              <section aria-label="Dateien">
                <h2>Dateien</h2>
                <FileList
                  listing={listing}
                  history={history}
                  busy={busy}
                  onOpen={(path) => change(() => commands.openFile(id, path))}
                  onShowHistory={showHistory}
                  onRestore={(entry) => change(() => commands.restoreVersion(id, entry))}
                />
              </section>
            )}
          </>
        )}
    </div>
  );
}
