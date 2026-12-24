import { LoaderCircle, X } from "lucide-react";
import { type ReactNode, useCallback, useEffect, useRef, useState } from "react";
import { Channel } from "@tauri-apps/api/core";
import {
  type Added_Serialize as Added,
  commands,
  type Drag,
  type FileSource,
  type Refused,
  type SentFile_Serialize as SentFile,
  type WaitingFile_Serialize as WaitingFile,
} from "./bindings.ts";
import { FileIcon } from "./FileIcon.tsx";
import { nameOf } from "./Files.tsx";
import { IconButton } from "./IconButton.tsx";
import { ask, explain, explainRefused } from "./problems.ts";

/** The files that wait for a message, by its place like the texts. The app itself keeps their contents. */
export type AllAttached = Map<string, WaitingFile[]>;

/** Photos and files for the message of this place, which the teacher chooses, pastes or drags into the window. */
export function useAttached(
  { place, all, takesDrops }: {
    place: string;
    all: AllAttached;
    /** The message field can be seen and used. */
    takesDrops: boolean;
  },
) {
  const [files, setFiles] = useState(all.get(place) ?? []);
  /** So many times something is just being read. */
  const [reading, setReading] = useState(0);
  const [refused, setRefused] = useState<Refused[]>([]);
  const [problem, setProblem] = useState<string | null>(null);
  const [isOver, setIsOver] = useState(false);
  const last = useRef<Promise<unknown>>(Promise.resolve());
  const mayDrop = useRef(takesDrops);
  useEffect(() => {
    mayDrop.current = takesDrops;
  }, [takesDrops]);

  const change = useCallback((changed: (files: WaitingFile[]) => WaitingFile[]) => {
    const next = changed(all.get(place) ?? []);
    all.set(place, next);
    setFiles(next);
  }, [place, all]);

  /** One after the other, because each time the app has to know what waits already. */
  const add = useCallback((source: FileSource) => {
    setReading((count) => count + 1);
    const adding = last.current.then(async () => {
      const beside = (all.get(place) ?? []).map(({ id }) => id);
      const result = await ask(commands.addFiles(source, beside), explain);
      const added: Added = "message" in result ? { files: [], refused: [] } : result.data;
      setProblem("message" in result ? result.message : null);
      setRefused(added.refused);
      change((files) => [...files, ...added.files]);
      setReading((count) => count - 1);
    });
    last.current = adding;
    return adding;
  }, [place, all, change]);

  useEffect(() => {
    let isShown = true;
    const drag = new Channel<Drag>((drag) => {
      if (!isShown) return;
      setIsOver(drag === "over");
      if (drag === "dropped" && mayDrop.current) void add("drop");
    });
    void ask(commands.watchDrops(drag), explain).then((result) => {
      if (isShown && "message" in result) setProblem(result.message);
    });
    return () => {
      isShown = false;
    };
  }, [add]);

  return {
    files,
    isReading: reading > 0,
    refused,
    problem,
    isOver: isOver && takesDrops,
    add,
    onRemove: (file: WaitingFile) => {
      change((files) => files.filter((one) => one !== file));
      forget([file]);
    },
    /** These are on their way to the agent. */
    onSent: (sent: WaitingFile[]) => {
      setRefused([]);
      change((files) => files.filter((one) => !sent.includes(one)));
    },
  };
}

/** The app does not need to keep these any more. If that does not work, they only take up memory until it is closed. */
export function forget(files: WaitingFile[]) {
  if (files.length > 0) void ask(commands.removeFiles(files.map(({ id }) => id)), explain);
}

/** Whether a paste means files. A text from Word comes with a picture of itself, and a copied file can come with its name. */
export function hasFiles({ types }: DataTransfer): boolean {
  if (!types.includes("text/plain")) return true;
  return types.includes("Files") && !types.includes("text/html");
}

/** What waits above the text, and what could not be added. */
export function FilesToSend(
  { files, isReading, refused, problem, isOver, onRemove }: ReturnType<typeof useAttached>,
) {
  return (
    <>
      {problem && <p role="alert">{problem}</p>}
      {refused.length > 0 && (
        <div role="alert">
          {explainRefused(refused).map((reason) => <p key={reason}>{reason}</p>)}
        </div>
      )}
      <FileChips files={files.map((file) => ({ key: file.id, ...file }))}>
        {(index) => (
          <IconButton
            icon={X}
            name="Entfernen"
            label={`„${files[index].name}“ entfernen`}
            onClick={() => onRemove(files[index])}
          />
        )}
      </FileChips>
      {isReading && (
        <p role="status" className="status">
          <LoaderCircle />Die Dateien werden gelesen …
        </p>
      )}
      {isOver && <div className="drop-here">Loslassen, um die Dateien hinzuzufügen</div>}
    </>
  );
}

/** The files that belong to a message of the teacher. */
export const FilesOfMessage = ({ files }: { files: SentFile[] }) => (
  <FileChips
    files={files.map(({ path, preview }) => ({ key: path, name: nameOf(path), preview }))}
  />
);

function FileChips({ files, children }: {
  files: { key: string | number; name: string; preview: string | null }[];
  /** What stands behind the name of a file. */
  children?: (index: number) => ReactNode;
}) {
  if (files.length === 0) return null;
  return (
    <ul className="attached" aria-label="Hinzugefügte Dateien">
      {files.map(({ key, name, preview }, index) => (
        <li key={key}>
          {preview ? <img src={preview} alt="" /> : <FileIcon name={name} />}
          <span title={name}>{name}</span>
          {children?.(index)}
        </li>
      ))}
    </ul>
  );
}
