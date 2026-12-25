import { ArrowRight, CopyPlus, LoaderCircle, X } from "lucide-react";
import { useCallback, useEffect, useRef, useState } from "react";
import { forget } from "./Attached.tsx";
import {
  type ChatEntry_Serialize as ChatEntry,
  type Class_Serialize as Class,
  commands,
  type HandedOver_Serialize as HandedOver,
  type Item_Serialize as Item,
  type Listing_Serialize as Listing,
} from "./bindings.ts";
import { ClassMenu } from "./ClassMenu.tsx";
import { Dialog, Wrong } from "./Dialog.tsx";
import { FileIcon } from "./FileIcon.tsx";
import { nameOf } from "./Files.tsx";
import { usedFiles } from "./FilesPanel.tsx";
import { IconButton } from "./IconButton.tsx";
import { ask, explain, explainAi, explainRefused } from "./problems.ts";
import { useAction, useLatest } from "./useAction.ts";
import type { Handover } from "./useHandovers.ts";

/** The app cuts off a longer one, see `MAX_SUMMARY` in `src-tauri/src/agent/handover.rs`. */
const MAX_SUMMARY = 6_000;

export type Ready = Extract<HandedOver, { kind: "ready" }>["value"];

/** What is needed to take something along into another class. */
type Taking = {
  /** Everything said and done in the chat. */
  items: Item[];
  /** The copies and the summary wait for the first message in this class. */
  onReady: (classId: number, ready: Ready) => void;
};

/** With all classes, also the one of the chat. */
export type HandOverProps = Taking & { classes: Class[] };

/** Opens the choice of the class and the files. `chat` belongs to a class. */
export function HandOver({ chat, classes, ...rest }: { chat: ChatEntry } & HandOverProps) {
  const [isOpen, setIsOpen] = useState(false);
  const others = classes.filter(({ id }) => id !== chat.class);
  const unavailable = () => {
    if (chat.state === "working") return "Das geht wieder, sobald der Agent fertig ist.";
    if (others.length === 0) return "Dafür brauchst du eine zweite Klasse.";
  };
  return (
    <>
      <IconButton
        icon={CopyPlus}
        name="Für eine andere Klasse verwenden"
        aria-expanded={isOpen}
        unavailable={unavailable()}
        onClick={() => setIsOpen(true)}
      />
      {isOpen && <Choice chat={chat} others={others} onClose={() => setIsOpen(false)} {...rest} />}
    </>
  );
}

type Takeable = {
  path: string;
  /** The chat has made or changed it. */
  isOwn: boolean;
};

/** The files of a chat that are still there: first what it made, then what it read, then what the teacher added to it. */
function filesToTake(items: Item[], listing: Listing | null): Takeable[] {
  const there = new Set(listing?.files.map(({ folder, name }) => `${folder}/${name}`));
  const used = [...usedFiles(items)].reverse().filter(([path]) => there.has(path));
  const ofClass = used.map(([path, isOwn]) => ({ path, isOwn }));
  const added = items.flatMap((item) => item.kind === "teacher" ? item.files : []);
  return [
    ...ofClass.filter(({ isOwn }) => isOwn),
    ...ofClass.filter(({ isOwn }) => !isOwn),
    ...added.map(({ path }) => ({ path, isOwn: false })),
  ];
}

function Choice({ chat, others, items, onReady, onClose }: {
  chat: ChatEntry;
  /** The classes to choose from. */
  others: Class[];
  onClose: () => void;
} & Taking) {
  const [classId, setClassId] = useState(others.length === 1 ? others[0].id : null);
  const [listing, setListing] = useState<Listing | null>(null);
  /** Why files of the class may be missing in the list. */
  const [listProblem, setListProblem] = useState<string | null>(null);
  /** What the teacher has ticked or not, where it differs from what is ticked at first. */
  const [ticked, setTicked] = useState<ReadonlyMap<string, boolean>>(new Map());
  const { busy, problem, setProblem, run } = useAction();

  const own = chat.class;
  const begin = useLatest();
  const renew = useCallback(async () => {
    if (own === null) return;
    const isLast = begin();
    const result = await ask(commands.listFiles(own), explain);
    if (!isLast()) return;
    if ("message" in result) return setListProblem(result.message);
    const { missing } = result.data;
    setListProblem(
      missing.length > 0 ? explain({ kind: "folderUnreadable", files: missing }) : null,
    );
    setListing(result.data);
  }, [own, begin]);
  useEffect(() => void renew(), [renew]);

  /** What arrives after the teacher has closed the dialog is not wanted any more. */
  const isWanted = useRef(true);
  useEffect(() => {
    isWanted.current = true;
    return () => {
      isWanted.current = false;
    };
  }, []);

  const files = filesToTake(items, listing);
  const isTicked = ({ path, isOwn }: Takeable) => ticked.get(path) ?? isOwn;
  const tick = (paths: string[], isTicked: boolean) =>
    setTicked((known) => new Map([...known, ...paths.map((path) => [path, isTicked] as const)]));

  const prepare = (target: number) =>
    run(async () => {
      setProblem(null);
      const paths = files.filter(isTicked).map(({ path }) => path);
      const result = await ask(commands.handOver(chat.id, paths), explain);
      if (!isWanted.current) {
        if ("data" in result && result.data.kind === "ready") forget(result.data.value.files);
        return null;
      }
      if ("message" in result) {
        // A file can be gone since the list was read.
        await renew();
        return result.message;
      }
      const handed = result.data;
      if (handed.kind === "refused") {
        tick(handed.value.map(({ name }) => name), false);
        const refused = handed.value.map((one) => ({ ...one, name: nameOf(one.name) }));
        return explainRefused(refused).join(" ");
      }
      onReady(target, handed.value);
      return null;
    });

  const isListed = listing !== null || listProblem !== null;
  return (
    <Dialog title="Für eine andere Klasse verwenden" onClose={onClose}>
      <div className="hand-over" aria-busy={busy}>
        <p>
          In der anderen Klasse beginnt ein neuer Chat mit Kopien der gewählten Dateien. Ziel und
          Konzept fasst deine KI dafür kurz zusammen, und du siehst alles, bevor du es abschickst.
          Dieser Chat und seine Dateien bleiben, wie sie sind.
        </p>
        <fieldset disabled={busy}>
          <ClassMenu
            label="Klasse:"
            classes={others}
            classId={classId}
            none="Klasse auswählen"
            onChoose={setClassId}
          />
          {isListed && files.length === 0 && (
            <p className="hint">Dieser Chat hat keine Dateien, die mitgehen können.</p>
          )}
          {files.length > 0 && (
            <ul aria-label="Dateien, die mitgehen">
              {files.map((file) => (
                <li key={file.path}>
                  <label>
                    <input
                      type="checkbox"
                      checked={isTicked(file)}
                      onChange={({ target }) => tick([file.path], target.checked)}
                    />
                    <FileIcon name={file.path} />
                    <span>
                      {nameOf(file.path)}
                      <small>{file.path.split("/").slice(0, -1).join(" / ")}</small>
                    </span>
                  </label>
                </li>
              ))}
            </ul>
          )}
        </fieldset>
        <Wrong message={problem ?? listProblem} />
        {busy && (
          <p role="status" className="status">
            <LoaderCircle />Deine KI fasst den Chat zusammen …
          </p>
        )}
        <div className="actions">
          <button
            type="button"
            className="primary"
            disabled={busy || !isListed || classId === null}
            onClick={() => classId !== null && prepare(classId)}
          >
            <ArrowRight />Chat vorbereiten
          </button>
          <button type="button" onClick={onClose}>Abbrechen</button>
        </div>
      </div>
    </Dialog>
  );
}

/** From where a new chat comes, with the summary that goes along with its first message. */
export function FromOtherClass({ handover, onChange, onDiscard }: {
  handover: Handover;
  onChange: (summary: string) => void;
  onDiscard: () => void;
}) {
  const { origin, problem } = handover;
  return (
    <section className="from-chat" aria-label="Aus einer anderen Klasse">
      <p className="for-lesson">
        <CopyPlus />
        <span>
          Aus dem Chat <strong>„{origin.chat}“</strong> der Klasse <strong>„{origin.class}“</strong>
        </span>
        <IconButton
          icon={X}
          name="Verwerfen"
          label="Was aus der anderen Klasse kommt, verwerfen"
          onClick={onDiscard}
        />
      </p>
      {problem && (
        <p role="alert">
          Deine KI hat den Chat nicht zusammengefasst. {explainAi(problem)}{" "}
          Du kannst hier auch selbst in ein paar Sätzen schreiben, worum es ging.
        </p>
      )}
      <label>
        Ziel und Konzept
        <textarea
          rows={6}
          maxLength={MAX_SUMMARY}
          value={origin.summary}
          onChange={(event) => onChange(event.target.value)}
        />
      </label>
      <p className="hint">
        {!problem && "Lies es durch und ändere, was hier nicht passt. "}Notizen und Termine der
        anderen Klasse sind nicht dabei. Gespeichert wird erst etwas, wenn du es dem Agenten sagst.
      </p>
    </section>
  );
}
