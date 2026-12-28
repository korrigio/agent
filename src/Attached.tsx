import { LoaderCircle, X } from "lucide-react";
import { type ReactNode, useCallback, useEffect, useReducer } from "react";
import {
  type Added_Serialize as Added,
  commands,
  type FileSource,
  type Refused,
  type SentFile_Serialize as SentFile,
  type WaitingFile_Serialize as WaitingFile,
} from "./bindings.ts";
import { FileIcon } from "./FileIcon.tsx";
import { nameOf } from "./Files.tsx";
import { IconButton } from "./IconButton.tsx";
import { ask, explain, explainRefused } from "./problems.ts";
import { useDrops } from "./useDrops.ts";

/** What is known about adding files at a place, besides those that wait there. */
type Adding = {
  /** So many times something is just being read. */
  reading: number;
  refused: Refused[];
  problem: string | null;
};
const NOTHING: Adding = { reading: 0, refused: [], problem: null };

/**
 * The files that wait for a message, by its place like the texts. The app itself keeps their contents. They can still be read
 * while the teacher is in another tab, so everything about that is here and not in the message field.
 */
export class AllAttached extends Map<string, WaitingFile[]> {
  readonly #adding = new Map<string, Adding>();
  readonly #fields = new Set<() => void>();
  readonly #last = new Map<string, Promise<unknown>>();

  addingAt = (place: string) => this.#adding.get(place) ?? NOTHING;

  /** Changes both, and every field that can be seen shows it. */
  change(place: string, files: WaitingFile[], adding: Partial<Adding> = {}) {
    this.set(place, files);
    this.#adding.set(place, { ...this.addingAt(place), ...adding });
    this.#fields.forEach((redraw) => redraw());
  }

  /** Neither a file waits here nor anything that the teacher has to know about one. */
  isEmptyAt(place: string) {
    const { reading, refused, problem } = this.addingAt(place);
    return !this.get(place)?.length && reading === 0 && refused.length === 0 && problem === null;
  }

  override delete(place: string) {
    this.#adding.delete(place);
    return super.delete(place);
  }

  /** One after the other at each place, because each time the app has to know what waits there already. */
  inTurn(place: string, add: () => Promise<void>) {
    const adding = (this.#last.get(place) ?? Promise.resolve()).then(add);
    this.#last.set(place, adding);
    return adding;
  }

  watch(redraw: () => void) {
    this.#fields.add(redraw);
    return () => void this.#fields.delete(redraw);
  }
}

/** Photos and files for the message of this place, which the teacher chooses, pastes or drags into the window. */
export function useAttached(
  { place, all, takesDrops }: {
    place: string;
    all: AllAttached;
    /** The message field can be seen and used. */
    takesDrops: boolean;
  },
) {
  const [, redraw] = useReducer((count: number) => count + 1, 0);
  useEffect(() => all.watch(redraw), [all]);
  const files = all.get(place) ?? [];
  const { reading, refused, problem } = all.addingAt(place);

  const add = useCallback((source: FileSource) => {
    const waiting = () => all.get(place) ?? [];
    all.change(place, waiting(), { reading: all.addingAt(place).reading + 1 });
    return all.inTurn(place, async () => {
      if (!all.has(place)) return;
      const beside = waiting().map(({ id }) => id);
      const result = await ask(commands.addFiles(source, beside), explain);
      const added: Added = "message" in result ? { files: [], refused: [] } : result.data;
      // The chat was deleted meanwhile, or what the files belong to was discarded.
      if (!all.has(place)) return forget(added.files);
      all.change(place, [...waiting(), ...added.files], {
        reading: all.addingAt(place).reading - 1,
        refused: added.refused,
        problem: "message" in result ? result.message : null,
      });
    });
  }, [place, all]);

  const drops = useDrops(takesDrops, () => void add("drop"));

  return {
    files,
    isReading: reading > 0,
    refused,
    problem: problem ?? drops.problem,
    isOver: drops.isOver,
    add,
    onRemove: (file: WaitingFile) => {
      all.change(place, (all.get(place) ?? []).filter((one) => one !== file));
      forget([file]);
    },
    /** These are on their way to the agent. */
    onSent: (sent: WaitingFile[]) => {
      if (!all.has(place)) return;
      const left = (all.get(place) ?? []).filter((one) => !sent.includes(one));
      all.change(place, left, { refused: [] });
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
    files={files.map(({ path, preview }, index) => ({ key: index, name: nameOf(path), preview }))}
  />
);

/** Files with their names, and pictures with a small preview. */
export function FileChips({ files, label = "Hinzugefügte Dateien", children }: {
  label?: string;
  files: { key: string | number; name: string; preview: string | null }[];
  /** What stands behind the name of a file. */
  children?: (index: number) => ReactNode;
}) {
  if (files.length === 0) return null;
  return (
    <ul className="attached" aria-label={label}>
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
