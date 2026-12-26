import {
  ChevronRight,
  FolderClosed,
  FolderOpen,
  FolderSearch,
  History as HistoryIcon,
  RotateCcw,
  Undo2,
} from "lucide-react";
import { useMemo, useState } from "react";
import type {
  Entry_Serialize as Entry,
  LastChange,
  ListedFile_Serialize as ListedFile,
  Listing_Serialize as Listing,
} from "./bindings.ts";
import { FileIcon } from "./FileIcon.tsx";
import { IconButton } from "./IconButton.tsx";
import { SearchField } from "./SearchField.tsx";

export type History = { document: number; entries: Entry[] };

const { format } = new Intl.DateTimeFormat("de", { dateStyle: "medium", timeStyle: "short" });
export const time = (seconds: number) => format(seconds * 1000);

const ofToday = new Intl.DateTimeFormat("de", { timeStyle: "short" });
const ofBefore = new Intl.DateTimeFormat("de", { dateStyle: "medium" });
/** The time of today or an earlier day, where there is little room. */
export const shortTime = (seconds: number) => {
  const at = new Date(seconds * 1000);
  const isToday = at.toDateString() === new Date().toDateString();
  return (isToday ? ofToday : ofBefore).format(at);
};

export function Undo({ change, busy, onUndo }: {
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
        <Undo2 />Rückgängig machen
      </button>
    </section>
  );
}

type FileActions = {
  history: History | null;
  busy: boolean;
  onShow: (path: string) => void;
  onShowHistory: (document: number | null) => void;
  onRestore: (entry: number) => void;
};

/** So many files of the chat are shown at first. */
const OF_CHAT = 5;
/** More results than this help nobody. */
const MAX_FOUND = 200;

/** The files of a class: those of the chat first, then its folders, or what was searched for. */
export function FileList({ listing, ofChat, onFindFolder, ...actions }:
  & {
    listing: Listing;
    /** Paths that the chat has used, the newest first. Not all of them have to be there. */
    ofChat: string[];
    /** The teacher says where a folder is now. */
    onFindFolder: (name: string) => void;
  }
  & FileActions) {
  const { folders, files, missing, gone } = listing;
  const [words, setWords] = useState("");
  /** The folders that the teacher has opened. */
  const [open, setOpen] = useState<ReadonlySet<string>>(new Set());
  const onToggle = (folder: string) =>
    setOpen((known) => {
      const next = new Set(known);
      if (!next.delete(folder)) next.add(folder);
      return next;
    });
  const [showsAll, setShowsAll] = useState(false);
  const only = folders.length === 1 ? folders[0].name : null;
  /** Without the name of the folder that the teacher knows anyway. */
  const short = (folder: string) => only === null ? folder : folder.slice(only.length + 1);
  const roots = useMemo(
    () =>
      folders.filter(({ name }) => !missing.includes(name)).map(({ name }) => tree(name, files)),
    [folders, files, missing],
  );
  const search = useMemo(() => searchIn(files), [files]);
  const found = words.trim() === "" ? null : search(words);
  const used = ofChat.flatMap((path) => files.find((file) => pathOf(file) === path) ?? []);
  const row = (file: ListedFile) => (
    <FileRow key={pathOf(file)} file={file} place={short(file.folder)} {...actions} />
  );
  return (
    <>
      <SearchField
        label="Dateien suchen"
        placeholder="Datei suchen"
        words={words}
        onSearch={setWords}
      />
      <Incomplete listing={listing} />
      {missing.map((name) => (
        <div role="status" key={name}>
          <p>
            Der Ordner „{name}“ ist gerade nicht erreichbar. Schließe das Laufwerk an. Hast du ihn
            verschoben oder umbenannt? Dann wähle ihn neu aus.
          </p>
          <button type="button" disabled={actions.busy} onClick={() => onFindFolder(name)}>
            <FolderSearch />Ordner auswählen
          </button>
        </div>
      ))}
      {found
        ? (
          <section aria-label="Gefunden">
            {found.length === 0 && <p role="status">Keine Datei heißt so.</p>}
            <ul>{found.slice(0, MAX_FOUND).map(row)}</ul>
            {found.length > MAX_FOUND && (
              <p role="status">Es gibt noch mehr. Schreib ein weiteres Wort aus dem Namen.</p>
            )}
          </section>
        )
        : (
          <>
            {used.length > 0 && (
              <section aria-label="In diesem Chat">
                <h3>In diesem Chat</h3>
                <ul>{used.slice(0, showsAll ? undefined : OF_CHAT).map(row)}</ul>
                {used.length > OF_CHAT && !showsAll && (
                  <button
                    type="button"
                    className="plain more"
                    onClick={() => setShowsAll(true)}
                  >
                    Weitere {used.length - OF_CHAT} anzeigen
                  </button>
                )}
              </section>
            )}
            <section aria-label="Ordner der Klasse">
              {used.length > 0 && <h3>Ordner</h3>}
              {only === null
                ? (
                  <ul>
                    {roots.map((root) => (
                      <FolderRow
                        key={root.path}
                        folder={root}
                        {...{ open, onToggle }}
                        {...actions}
                      />
                    ))}
                  </ul>
                )
                : roots.map((root) => (
                  <Contents key={root.path} folder={root} {...{ open, onToggle }} {...actions} />
                ))}
            </section>
            {gone.length > 0 && (
              <section aria-label="Nicht mehr im Ordner">
                <h3>Nicht mehr im Ordner</h3>
                <ul>
                  {gone.map((file) => (
                    <FileRow
                      key={file.document}
                      file={file}
                      place={short(file.folder)}
                      isGone
                      {...actions}
                    />
                  ))}
                </ul>
              </section>
            )}
          </>
        )}
    </>
  );
}

/** Why files can be missing in the list. */
export function Incomplete({ listing }: { listing: Listing }) {
  return (
    <>
      {listing.truncated && (
        <p role="status">
          In dieser Klasse gibt es sehr viele Dateien. Du siehst nur einen Teil davon.
        </p>
      )}
      {listing.unreadable && (
        <p role="status">
          Einige Unterordner oder Dateien lassen sich nicht öffnen. Sie fehlen hier oder sind nicht
          auf dem neuesten Stand.
        </p>
      )}
    </>
  );
}

export const pathOf = ({ folder, name }: ListedFile) => `${folder}/${name}`;

/** The same for every way to write a name. macOS often stores "ü" as "u" and two dots. */
const comparable = (text: string) => text.normalize("NFC").toLocaleLowerCase("de");

/** Finds files whose path has all words, in the order in which teachers number. Without words these are all of them. */
export function searchIn(files: ListedFile[]) {
  const searched = files.map((file) => [comparable(pathOf(file)), file] as const);
  return (words: string) => {
    const wanted = comparable(words).split(/\s+/).filter((word) => word !== "");
    return searched
      .filter(([path]) => wanted.every((word) => path.includes(word)))
      .map(([, file]) => file)
      .sort((a, b) => compare(a.name, b.name));
  };
}

type Folder = {
  name: string;
  path: string;
  folders: Map<string, Folder>;
  files: ListedFile[];
  /** How many files are in it and everything below it. */
  count: number;
};

/** A linked folder with everything in it. */
function tree(name: string, files: ListedFile[]): Folder {
  const empty = (name: string, path: string): Folder => ({
    name,
    path,
    folders: new Map(),
    files: [],
    count: 0,
  });
  const root = empty(name, name);
  for (const file of files) {
    const [first, ...parts] = file.folder.split("/");
    if (first !== name) continue;
    let folder = root;
    folder.count += 1;
    for (const part of parts) {
      let next = folder.folders.get(part);
      if (!next) folder.folders.set(part, next = empty(part, `${folder.path}/${part}`));
      folder = next;
      folder.count += 1;
    }
    folder.files.push(file);
  }
  return root;
}

type FolderActions = {
  open: ReadonlySet<string>;
  onToggle: (folder: string) => void;
} & FileActions;

function Contents({ folder, open, onToggle, ...actions }: { folder: Folder } & FolderActions) {
  if (folder.count === 0) return <p>In diesem Ordner sind keine Dateien.</p>;
  const byName = (a: { name: string }, b: { name: string }) => compare(a.name, b.name);
  return (
    <ul>
      {[...folder.folders.values()].sort(byName).map((one) => (
        <FolderRow key={one.path} folder={one} {...{ open, onToggle }} {...actions} />
      ))}
      {[...folder.files].sort(byName).map((file) => (
        <FileRow key={file.name} file={file} {...actions} />
      ))}
    </ul>
  );
}

/** What is in a folder is only made when it is open, so that a class can have hundreds of files. */
function FolderRow({ folder, ...rest }: { folder: Folder } & FolderActions) {
  const isOpen = rest.open.has(folder.path);
  const Icon = isOpen ? FolderOpen : FolderClosed;
  return (
    <li className="folder">
      <button
        type="button"
        className="plain"
        aria-expanded={isOpen}
        onClick={() => rest.onToggle(folder.path)}
      >
        <ChevronRight />
        <Icon />
        <span>{folder.name}</span>
        <small>{folder.count}</small>
      </button>
      {isOpen && <Contents folder={folder} {...rest} />}
    </li>
  );
}

function FileRow({ file, place, isGone, history, busy, onShow, onShowHistory, onRestore }:
  & {
    file: ListedFile;
    /** The folder, where the list does not show it. */
    place?: string;
    /** It is not there any more and has only its history. */
    isGone?: boolean;
  }
  & FileActions) {
  const { document, name } = file;
  const open = history !== null && history.document === document;
  const label = (
    <>
      <FileIcon name={name} />
      <span>
        {name}
        {place && <small>{place}</small>}
      </span>
    </>
  );
  return (
    <li>
      <div className="file">
        {isGone
          ? <span>{label}</span>
          : (
            <button type="button" className="plain" onClick={() => onShow(pathOf(file))}>
              {label}
            </button>
          )}
        {document !== null && (
          <IconButton
            icon={HistoryIcon}
            name="Verlauf"
            label={`Verlauf von ${name}`}
            aria-expanded={open}
            onClick={() => onShowHistory(open ? null : document)}
          />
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
  removed: "Vom Agenten als überzählige Kopie entfernt",
  outside: "Außerhalb der App bearbeitet",
  kept: "Außerhalb der App bearbeitet",
  restored: "Wiederhergestellt",
  undone: "Rückgängig gemacht",
  converted: "Als PDF gespeichert",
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
          {!entry.current && !entry.removed && !entry.restorable && (
            <p>Diese Fassung ist nicht gespeichert.</p>
          )}
          {!entry.current && entry.restorable && (
            <button
              type="button"
              aria-label={`Fassung vom ${time(entry.at)} wiederherstellen`}
              onClick={() => onRestore(entry.id)}
              disabled={busy}
            >
              <RotateCcw />Wiederherstellen
            </button>
          )}
        </li>
      ))}
    </ol>
  );
}

// "1.10" comes after "1.9", and "10c" after "8b", as teachers number.
export const { compare } = new Intl.Collator("de", { numeric: true });

export const nameOf = (path: string) => path.slice(path.lastIndexOf("/") + 1);

/** Everything in groups by folder, all of it in the order in which teachers number. */
export function byFolder<T>(
  all: T[],
  folderOf: (one: T) => string,
  labelOf: (one: T) => string,
): [string, T[]][] {
  const groups = new Map<string, T[]>();
  for (const one of all) groups.set(folderOf(one), [...groups.get(folderOf(one)) ?? [], one]);
  return [...groups]
    .sort(([a], [b]) => compare(a, b))
    .map(([folder, group]) => [folder, group.sort((a, b) => compare(labelOf(a), labelOf(b)))]);
}
