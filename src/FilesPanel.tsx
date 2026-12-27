import { FolderOpen, X } from "lucide-react";
import {
  type CSSProperties,
  type ReactNode,
  useCallback,
  useEffect,
  useRef,
  useState,
} from "react";
import {
  type ChatEntry_Serialize as ChatEntry,
  type Class_Serialize as Class,
  commands,
  type Item_Serialize as Item,
  type Listing_Serialize as Listing,
  type MarkedPlace,
} from "./bindings.ts";
import { DocumentView } from "./DocumentView.tsx";
import { FileList, type History, Undo } from "./Files.tsx";
import { IconButton } from "./IconButton.tsx";
import type { DocumentPlace } from "./Pages.tsx";
import { ask, explain, openFile } from "./problems.ts";
import { useAction, useChanges, useLatest } from "./useAction.ts";

/** In pixels. The chat keeps its own share of a small window, see `.files-panel` in `style.css`. */
const NARROWEST = 280;
const WIDEST = 1600;
/** For each press of an arrow key. */
const STEP = 24;

/**
 * The files that a chat opened or saved, the newest last, and whether it saved them. With them come the names that they got
 * when the folders were tidied. Some of them can be gone, or have their old name again.
 */
export function usedFiles(items: Item[]): Map<string, boolean> {
  const used = new Map<string, boolean>();
  const use = (path: string, isSaved = used.get(path) ?? false) => {
    used.delete(path);
    used.set(path, isSaved);
  };
  for (const item of items) {
    if (item.kind === "opened") item.files.forEach((path) => use(path));
    if (item.kind === "saved") item.files.forEach((path) => use(path, true));
    if (item.kind === "planned") {
      item.moves.filter(({ from }) => used.has(from))
        .forEach(({ from, to }) => use(to, used.get(from)));
    }
  }
  return used;
}

/** Their paths, the newest first. */
export const filesOf = (items: Item[]) => [...usedFiles(items).keys()].reverse();

/** The files of the class on the right of a chat, and one of them as a document. */
export function FilesPanel(
  {
    known,
    tab,
    chats,
    ofChat,
    shown,
    placeIn,
    places,
    width,
    onShow,
    onMark,
    onWidth,
    onClose,
    onChanged,
  }: {
    known: Class;
    /** The number of the open tab. Two tabs with the same document can be at different pages of it. */
    tab: number;
    /** A new list of them can mean that the agent has saved something. */
    chats: ChatEntry[];
    /** The files that the open chat has used, the newest first. */
    ofChat: string[];
    /** The document that is shown, and a page of it to go to. */
    shown: { path: string; page?: number } | null;
    /** Where the teacher was in this document of the tab. */
    placeIn: (path: string) => DocumentPlace;
    /** What is marked for the next message. */
    places: MarkedPlace[];
    onMark: (place: MarkedPlace) => void;
    width: number;
    onShow: (path: string | null) => void;
    onWidth: (width: number) => void;
    onClose: () => void;
    /** Reads the list of the classes again. */
    onChanged: () => Promise<void>;
  },
) {
  const path = shown?.path ?? null;
  const { id } = known;
  const [listing, setListing] = useState<Listing | null>(null);
  const [history, setHistory] = useState<History | null>(null);
  /** Why the list may be out of date. */
  const [listProblem, setListProblem] = useState<string | null>(null);
  /** Why the history that the teacher opened is missing or may be out of date. */
  const [historyProblem, setHistoryProblem] = useState<string | null>(null);
  const action = useAction();
  const { busy, problem } = action;
  const shownHistory = useRef<number | null>(null);

  const beginHistory = useLatest();
  const showHistory = useCallback(async (document: number | null) => {
    // Another history can be opened, or this one closed or read again, before the answer is there.
    const isLast = beginHistory();
    shownHistory.current = document;
    if (document === null) {
      setHistoryProblem(null);
      return setHistory(null);
    }
    const result = await ask(commands.showHistory(id, document), explain);
    if (!isLast()) return;
    if ("data" in result) setHistory({ document, entries: result.data });
    setHistoryProblem("message" in result ? result.message : null);
  }, [id, beginHistory]);

  const begin = useLatest();
  const renew = useCallback(async () => {
    const isLast = begin();
    const result = await ask(commands.listFiles(id), explain);
    if (!isLast()) return;
    if ("message" in result) return setListProblem(result.message);
    setListProblem(null);
    setListing(result.data);
    if (shownHistory.current !== null) await showHistory(shownHistory.current);
  }, [id, showHistory, begin]);

  // The teacher comes back from Word or the file manager, where files can have changed.
  const change = useChanges(action, renew, chats);

  // Not one thing at a time: a teacher opens several files one after the other.
  const open = async (path: string) => {
    action.setProblem(null);
    const reason = await openFile(id, path);
    // What works says nothing, because it can be ready after another file that did not open.
    if (reason) action.setProblem(reason);
  };

  // A folder was added to the class, taken out of it or found in another place.
  const folders = known.folders.map(({ name, location }) => `${name}/${location}`).join("//");
  const listedFolders = useRef(folders);
  useEffect(() => {
    if (listedFolders.current !== folders) void renew();
    listedFolders.current = folders;
  }, [folders, renew]);

  // Not when another document follows: it takes the place of the first one by itself.
  const hasDocument = path !== null;
  useEffect(() => {
    if (!hasDocument) return;
    return () => void ask(commands.leaveDocument(), explain);
  }, [hasDocument]);

  const message = problem ?? historyProblem ?? listProblem;
  return (
    <Resizable width={width} onWidth={onWidth} busy={busy}>
      <div className="files-list" inert={hasDocument}>
        <header>
          <h2>Dateien</h2>
          <IconButton icon={X} name="Schließen" label="Dateien schließen" onClick={onClose} />
        </header>
        {message && <p role="alert">{message}</p>}
        {listing?.last_change && (
          <Undo
            change={listing.last_change}
            busy={busy}
            onUndo={(answer) => change(() => commands.undoChange(id, answer))}
          />
        )}
        {listing && (
          <FileList
            listing={listing}
            ofChat={ofChat}
            history={history}
            busy={busy}
            onShow={onShow}
            onOpen={open}
            onShowHistory={showHistory}
            onRestore={(entry) => change(() => commands.restoreVersion(id, entry))}
            onFindFolder={(name) =>
              change(() => commands.findFolder(id, name), () => void onChanged())}
          />
        )}
      </div>
      {path !== null && (
        <DocumentView
          key={`${tab} ${path}`}
          place={placeIn(path)}
          classId={id}
          path={path}
          start={shown ?? undefined}
          places={places}
          lastChange={listing?.last_change}
          onMark={onMark}
          onChanged={renew}
          onRenamed={onShow}
          onBack={() => onShow(null)}
          onClose={onClose}
        />
      )}
    </Resizable>
  );
}

/** The panel with its left edge, which the mouse and the arrow keys move. */
function Resizable({ width, onWidth, busy, children }: {
  width: number;
  onWidth: (width: number) => void;
  busy: boolean;
  children: ReactNode;
}) {
  /** While the mouse holds the edge. */
  const [dragged, setDragged] = useState<number | null>(null);
  const panel = useRef<HTMLElement>(null);
  const within = (wanted: number) => Math.round(Math.min(Math.max(wanted, NARROWEST), WIDEST));
  const now = dragged ?? width;
  return (
    <aside
      className="files-panel"
      aria-label="Dateien"
      aria-busy={busy}
      ref={panel}
      style={{ "--width": `${now}px` } as CSSProperties}
    >
      <div
        className="edge"
        role="separator"
        aria-label="Breite der Dateien"
        aria-orientation="vertical"
        aria-valuenow={now}
        aria-valuemin={NARROWEST}
        aria-valuemax={WIDEST}
        tabIndex={0}
        onPointerDown={(event) => {
          event.preventDefault();
          event.currentTarget.setPointerCapture(event.pointerId);
          setDragged(now);
        }}
        onPointerMove={({ clientX }) => {
          if (dragged !== null) setDragged(within(globalThis.innerWidth - clientX));
        }}
        onLostPointerCapture={() => {
          if (dragged !== null) onWidth(dragged);
          setDragged(null);
        }}
        onKeyDown={({ key }) => {
          const step = { ArrowLeft: STEP, ArrowRight: -STEP }[key];
          // In a small window it is narrower than the teacher once wanted it.
          if (step) onWidth(within((panel.current?.offsetWidth || width) + step));
        }}
      />
      {children}
    </aside>
  );
}

/** Opens the panel. */
export function FilesButton({ onOpen }: { onOpen: () => void }) {
  return (
    <button type="button" className="show-files" onClick={onOpen}>
      <FolderOpen />Dateien
    </button>
  );
}
