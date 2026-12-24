import { History as HistoryIcon, RotateCcw, Undo2 } from "lucide-react";
import type {
  Entry_Serialize as Entry,
  LastChange,
  ListedFile_Serialize as ListedFile,
  Listing_Serialize as Listing,
} from "./bindings.ts";
import { FileIcon } from "./FileIcon.tsx";
import { IconButton } from "./IconButton.tsx";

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
  onOpen: (path: string) => void;
  onShowHistory: (document: number | null) => void;
  onRestore: (entry: number) => void;
};

/** The files of a class. With one folder its name is left out, otherwise the files are in sections by folder. */
export function FileList({ listing, ...actions }: { listing: Listing } & FileActions) {
  const { folders, files, missing, gone } = listing;
  const only = folders.length === 1 ? folders[0].name : null;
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
      {missing.map((name) => (
        <p role="status" key={name}>
          Der Ordner „{name}“ ist gerade nicht erreichbar. Schließe das Laufwerk an. Hast du ihn
          verschoben oder umbenannt? Dann füge ihn unter „Klasse bearbeiten“ neu hinzu.
        </p>
      ))}
      <div className="files">
        {folders.filter(({ name }) => !missing.includes(name)).map(({ name }) => (
          <section key={name} aria-label={name}>
            {only === null && <h2 className="linked">{name}</h2>}
            <Subfolders
              files={files.filter((file) =>
                isIn(file, name)
              )}
              root={name}
              {...actions}
            />
          </section>
        ))}
        {gone.length > 0 && (
          <section>
            <h2>Nicht mehr im Ordner</h2>
            <ul>
              {gone.map((file) => (
                <FileRow
                  key={file.document}
                  file={file}
                  gone={only === null ? pathOf(file) : pathOf(file).slice(only.length + 1)}
                  {...actions}
                />
              ))}
            </ul>
          </section>
        )}
      </div>
    </>
  );
}

const pathOf = ({ folder, name }: ListedFile) => `${folder}/${name}`;
const isIn = ({ folder }: ListedFile, root: string) => `${folder}/`.startsWith(`${root}/`);

function Subfolders({ files, root, ...actions }:
  & { files: ListedFile[]; root: string }
  & FileActions) {
  if (files.length === 0) return <p>In diesem Ordner sind keine Dateien.</p>;
  return byFolder(files, ({ folder }) => folder, ({ name }) => name).map(([folder, group]) => (
    <section key={folder}>
      {folder !== root && <h3>{folder.slice(root.length + 1)}</h3>}
      <ul>
        {group.map((file) => <FileRow key={file.name} file={file} {...actions} />)}
      </ul>
    </section>
  ));
}

function FileRow({ file, gone, history, busy, onOpen, onShowHistory, onRestore }:
  & {
    file: ListedFile;
    /** What the teacher reads about a file that is not there any more. */
    gone?: string;
  }
  & FileActions) {
  const { document, name } = file;
  const open = history !== null && history.document === document;
  return (
    <li>
      <div className="file">
        {gone !== undefined
          ? (
            <span>
              <FileIcon name={name} />
              <span>{gone}</span>
            </span>
          )
          : (
            <button
              type="button"
              className="plain"
              title="Öffnen"
              onClick={() => onOpen(pathOf(file))}
              disabled={busy}
            >
              <FileIcon name={name} />
              <span>{name}</span>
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
