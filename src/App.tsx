import { useCallback, useEffect, useRef, useState } from "react";
import { Accounts, NAMES, Notice } from "./Accounts.tsx";
import {
  type Accounts_Serialize as AccountsOfTeacher,
  commands,
  type Entry_Serialize as Entry,
  type Folder_Serialize as Folder,
  type LastChange,
  type ListedFile_Serialize as ListedFile,
  type Service,
} from "./bindings.ts";
import { ask, explain, explainAi } from "./problems.ts";

type History = { document: number; entries: Entry[] };

export function App() {
  const [folder, setFolder] = useState<Folder | null>(null);
  const [history, setHistory] = useState<History | null>(null);
  const [busy, setBusy] = useState(false);
  /** Why the last click had no effect. */
  const [problem, setProblem] = useState<string | null>(null);
  /** Why the list may be out of date. */
  const [listProblem, setListProblem] = useState<string | null>(null);
  const working = useRef(false);
  const shown = useRef<number | null>(null);

  const showHistory = useCallback(async (document: number | null) => {
    shown.current = document;
    if (document === null) return setHistory(null);
    const result = await ask(commands.showHistory(document), explain);
    // Another history can have been opened or this one closed in the meantime.
    if (shown.current !== document) return;
    if ("data" in result) setHistory({ document, entries: result.data });
    else setProblem(result.message);
  }, []);

  const renew = useCallback(async () => {
    const result = await ask(commands.listFiles(), explain);
    if ("message" in result) return setListProblem(result.message);
    setListProblem(null);
    setFolder(result.data);
    if (shown.current !== null) await showHistory(shown.current);
  }, [showHistory]);

  /** Runs what the teacher clicked, one thing at a time. */
  const run = useCallback(async (action: () => Promise<string | null>) => {
    if (working.current) return;
    working.current = true;
    setBusy(true);
    setProblem(await action());
    working.current = false;
    setBusy(false);
  }, []);

  const change = (command: () => ReturnType<typeof commands.undoChange>) =>
    run(async () => {
      const result = await ask(command(), explain);
      await renew();
      return "message" in result ? result.message : null;
    });

  const chooseFolder = () =>
    run(async () => {
      const result = await ask(commands.chooseFolder(), explain);
      if ("message" in result) return result.message;
      if (result.data) {
        await showHistory(null);
        setListProblem(null);
        setFolder(result.data);
      }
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
  }, [renew]);

  const message = problem ?? listProblem;
  return (
    <div className="app">
      <aside className="board">
        <h1>{folder?.name ?? "Dein Ordner"}</h1>
        <button type="button" className="primary" onClick={chooseFolder} disabled={busy}>
          {folder ? "Anderen Ordner auswählen" : "Ordner auswählen"}
        </button>
        {message && <p role="alert">{message}</p>}
        {folder?.last_change && (
          <Undo
            change={folder.last_change}
            busy={busy}
            onUndo={(answer) => change(() => commands.undoChange(answer))}
          />
        )}
        {folder
          ? (
            <FileList
              folder={folder}
              history={history}
              busy={busy}
              onOpen={(path) => change(() => commands.openFile(path))}
              onShowHistory={showHistory}
              onRestore={(entry) => change(() => commands.restoreVersion(entry))}
            />
          )
          : <p>Wähle den Ordner, in dem dein Unterrichtsmaterial liegt.</p>}
      </aside>
      <Chat />
    </div>
  );
}

const SERVICES: Service[] = ["chatGpt", "gemini"];

/** The right side: the AI accounts first, then the conversation. */
function Chat() {
  const [accounts, setAccounts] = useState<AccountsOfTeacher | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const [managing, setManaging] = useState(false);
  const [notice, setNotice] = useState<Service | null>(null);

  const renew = useCallback(async () => {
    const result = await ask(commands.aiAccounts(), explainAi);
    if ("message" in result) return setProblem(result.message);
    setProblem(null);
    setAccounts(result.data);
  }, []);
  useEffect(() => void renew(), [renew]);

  if (!accounts) {
    return <main className="chat">{problem && <p role="alert">{problem}</p>}</main>;
  }
  if (notice) {
    return (
      <main className="chat">
        <Notice service={notice} onClose={() => setNotice(null)} />
      </main>
    );
  }
  const connected = SERVICES.filter((service) => accounts[service].state === "connected");
  if (managing || connected.length === 0) {
    return (
      <main className="chat">
        <div className="accounts">
          <h2>{connected.length > 0 ? "Deine KI-Zugänge" : "Verbinde eine KI"}</h2>
          {problem && <p role="alert">{problem}</p>}
          <p>Korrigio Agent arbeitet mit ChatGPT oder mit Google Gemini. Ein Zugang reicht.</p>
          <Accounts
            accounts={accounts}
            onChange={renew}
            onConnected={(service) => {
              setNotice(service);
              setManaging(false);
            }}
          />
          {connected.length > 0 && (
            <button type="button" onClick={() => setManaging(false)}>
              Zurück zum Chat
            </button>
          )}
        </div>
      </main>
    );
  }
  return (
    <main className="chat">
      <div className="conversation">
        <h2>Was möchtest du vorbereiten?</h2>
        <p>
          Hier planst du mit dem Agenten deine Stunde: erst das Ziel und die Idee, dann die Dateien.
        </p>
      </div>
      <form className="composer">
        {problem && <p role="alert">{problem}</p>}
        <textarea
          aria-label="Nachricht"
          aria-describedby="no-agent"
          placeholder="Nächste Woche beginne ich mit Kapitel 1.8. Was schlägst du vor?"
          rows={3}
          disabled
        />
        <div className="below">
          <p id="no-agent">Den Agenten gibt es in dieser Version noch nicht.</p>
          <button type="button" onClick={() => setManaging(true)}>
            Verbunden mit {connected.map((service) => NAMES[service]).join(" und ")}
          </button>
        </div>
      </form>
    </main>
  );
}

const { format } = new Intl.DateTimeFormat("de", { dateStyle: "medium", timeStyle: "short" });
const time = (seconds: number) => format(seconds * 1000);

function Undo({ change, busy, onUndo }: {
  change: LastChange;
  busy: boolean;
  onUndo: (answer: number) => void;
}) {
  return (
    <section className="last-change" aria-label="Letzte Änderung">
      <p>
        <time>Letzte Änderung: {time(change.at)}</time>
        {change.description}
      </p>
      <button type="button" onClick={() => onUndo(change.answer)} disabled={busy}>
        Rückgängig machen
      </button>
    </section>
  );
}

type FileActions = {
  history: History | null;
  busy: boolean;
  onOpen: (path: string) => void;
  onShowHistory: (document: number | null) => void;
  onRestore: (entry: number) => void;
};

function FileList({ folder, ...actions }: { folder: Folder } & FileActions) {
  return (
    <>
      {folder.truncated && (
        <p role="status">Der Ordner ist sehr groß. Du siehst nur einen Teil der Dateien.</p>
      )}
      {folder.unreadable && (
        <p role="status">
          Einige Unterordner oder Dateien lassen sich nicht öffnen. Sie fehlen hier oder sind nicht
          auf dem neuesten Stand.
        </p>
      )}
      {folder.files.length === 0 && <p>In diesem Ordner sind keine Dateien.</p>}
      <div className="files">
        {bySubfolder(folder.files).map(([subfolder, files]) => (
          <section key={subfolder}>
            {subfolder && <h2>{subfolder}</h2>}
            <ul>
              {files.map((file) => <FileRow key={file.name} file={file} {...actions} />)}
            </ul>
          </section>
        ))}
        {folder.gone.length > 0 && (
          <section>
            <h2>Nicht mehr im Ordner</h2>
            <ul>
              {folder.gone.map((file) => (
                <FileRow key={file.document} file={file} gone {...actions} />
              ))}
            </ul>
          </section>
        )}
      </div>
    </>
  );
}

function FileRow({ file, gone = false, history, busy, onOpen, onShowHistory, onRestore }:
  & { file: ListedFile; gone?: boolean }
  & FileActions) {
  const { document, folder, name } = file;
  const path = folder ? `${folder}/${name}` : name;
  const open = history !== null && history.document === document;
  return (
    <li>
      <div className="file">
        {gone
          ? <span>{path}</span>
          : (
            <button type="button" title="Öffnen" onClick={() => onOpen(path)} disabled={busy}>
              {name}
            </button>
          )}
        {document !== null && (
          <button
            type="button"
            className="history-button"
            aria-label={`Verlauf von ${name}`}
            aria-expanded={open}
            onClick={() => onShowHistory(open ? null : document)}
          >
            Verlauf
          </button>
        )}
      </div>
      {open && <Versions entries={history.entries} busy={busy} onRestore={onRestore} />}
    </li>
  );
}

const EVENTS: Record<Entry["event"], string> = {
  original: "Ursprüngliche Fassung",
  created: "Vom Agenten erstellt",
  edited: "Vom Agenten bearbeitet",
  moved: "Vom Agenten verschoben oder umbenannt",
  outside: "Außerhalb der App bearbeitet",
  restored: "Wiederhergestellt",
  undone: "Rückgängig gemacht",
};

function Versions({ entries, busy, onRestore }: {
  entries: Entry[];
  busy: boolean;
  onRestore: (entry: number) => void;
}) {
  return (
    <ol className="versions">
      {entries.map((entry) => (
        <li key={entry.id}>
          <p>
            {EVENTS[entry.event]}
            <time>{time(entry.at)}</time>
          </p>
          {entry.description && <p>{entry.description}</p>}
          {entry.removed && <p>Die Datei wurde dabei entfernt.</p>}
          {entry.current && <p>Das ist die aktuelle Fassung.</p>}
          {!entry.current && !entry.removed && (
            <button
              type="button"
              aria-label={`Fassung vom ${time(entry.at)} wiederherstellen`}
              onClick={() => onRestore(entry.id)}
              disabled={busy}
            >
              Wiederherstellen
            </button>
          )}
        </li>
      ))}
    </ol>
  );
}

// "1.10" comes after "1.9", as teachers number their files.
const { compare } = new Intl.Collator("de", { numeric: true });

function bySubfolder(files: ListedFile[]): [string, ListedFile[]][] {
  const groups = new Map<string, ListedFile[]>();
  for (const file of files) groups.set(file.folder, [...groups.get(file.folder) ?? [], file]);
  return [...groups]
    .sort(([a], [b]) => compare(a, b))
    .map(([folder, group]) => [folder, group.sort((a, b) => compare(a.name, b.name))]);
}
