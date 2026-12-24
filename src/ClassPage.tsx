import { useCallback, useEffect, useRef, useState } from "react";
import {
  type Class_Serialize as Class,
  commands,
  type Listing_Serialize as Listing,
  type Problem,
} from "./bindings.ts";
import { Chat } from "./Chat.tsx";
import { EditClass } from "./EditClass.tsx";
import { FileList, type History, Undo } from "./Files.tsx";
import { ask, explain } from "./problems.ts";
import { useAction } from "./useAction.ts";

type Change = Promise<{ status: "ok"; data: null } | { status: "error"; error: Problem }>;

/** One class: its files on the left, its chat on the right. */
export function ClassPage({ known, isNew, onClose }: {
  /** The class as the overview knew it. */
  known: Class;
  /** It was just made and has only the name of its folder. */
  isNew: boolean;
  onClose: () => void;
}) {
  const { id } = known;
  const [listing, setListing] = useState<Listing | null>(null);
  const [history, setHistory] = useState<History | null>(null);
  const [editing, setEditing] = useState(isNew);
  const [naming, setNaming] = useState(isNew);
  /** The agent works in this class, so it stays open and as it is. */
  const [agentWorks, setAgentWorks] = useState(false);
  /** Why the list may be out of date. */
  const [listProblem, setListProblem] = useState<string | null>(null);
  const { busy, problem, setProblem, run, working } = useAction();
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

  /** Changes something and shows what it is like then. `onDone` only follows when it worked. */
  const change = (command: () => Change, onDone = () => {}) =>
    run(async () => {
      const result = await ask(command(), explain);
      await renew();
      if ("message" in result) return result.message;
      onDone();
      return null;
    });

  const remove = () =>
    run(async () => {
      const result = await ask(commands.removeClass(id), explain);
      if ("message" in result) return result.message;
      onClose();
      return null;
    });

  // The teacher comes back from Word or the file manager, where files can have changed.
  useEffect(() => {
    const renewUnlessWorking = () => {
      if (!working.current) void renew();
    };
    renewUnlessWorking();
    globalThis.addEventListener("focus", renewUnlessWorking);
    return () => globalThis.removeEventListener("focus", renewUnlessWorking);
  }, [renew, working]);

  const openFile = (path: string) => change(() => commands.openFile(id, path));

  const { name, folders } = listing ?? known;
  const message = problem ?? listProblem;
  const fixed = busy || agentWorks;
  const why = agentWorks ? "Das geht wieder, sobald der Agent fertig ist." : undefined;
  return (
    <div className="app">
      <aside className="board">
        <nav>
          <button type="button" onClick={onClose} disabled={fixed} title={why}>
            Alle Klassen
          </button>
          <button
            type="button"
            aria-expanded={editing}
            onClick={() => {
              setEditing(!editing);
              setNaming(false);
            }}
            disabled={fixed}
            title={why}
          >
            Klasse bearbeiten
          </button>
        </nav>
        <h1>{name}</h1>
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
      <Chat classId={id} onWorking={setAgentWorks} onSaved={renew} onOpenFile={openFile} />
    </div>
  );
}
