import { ArrowRight, CopyPlus, LoaderCircle, Share2 } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { forget } from "./Attached.tsx";
import {
  type ChatEntry_Serialize as ChatEntry,
  type Class_Serialize as Class,
  commands,
  type Item_Serialize as Item,
  type Listing_Serialize as Listing,
  type Receiver,
  type Taken_Serialize as Taken,
} from "./bindings.ts";
import { ClassMenu } from "./ClassMenu.tsx";
import { Dialog, Wrong } from "./Dialog.tsx";
import { FileIcon } from "./FileIcon.tsx";
import { PassOn } from "./PassOn.tsx";
import { nameOf } from "./Files.tsx";
import { usedFiles } from "./FilesPanel.tsx";
import { IconButton } from "./IconButton.tsx";
import { ask, explain, explainRefused } from "./problems.ts";
import { useAction } from "./useAction.ts";
import { useClassFiles } from "./useClassFiles.ts";

/** What is needed to take something along into another class. */
type Taking = {
  /** Everything said and done in the chat. */
  items: Item[];
  /** The copies and the summary wait for the first message in this class. */
  onReady: (classId: number, taken: Taken) => void;
};

/** With all classes, also the one of the chat, but without the areas. */
export type HandOverProps = Taking & { classes: Class[] };

/** What the dialog says for each way. */
const WAYS: Record<Receiver, { title: string; about: string; next: string }> = {
  otherClass: {
    title: "Für eine andere Klasse verwenden",
    about:
      "In der anderen Klasse beginnt ein neuer Chat mit Kopien der gewählten Dateien. Ziel und " +
      "Konzept fasst deine KI dafür kurz zusammen, und du siehst alles, bevor du es abschickst. " +
      "Dieser Chat und seine Dateien bleiben, wie sie sind.",
    next: "Chat vorbereiten",
  },
  colleague: {
    title: "An Kollegen weitergeben",
    about:
      "Du bekommst eine ZIP-Datei mit Kopien der gewählten Dateien. Ziel und Konzept fasst deine " +
      "KI dafür kurz zusammen, und du siehst alles, bevor du speicherst. Dieser Chat und seine " +
      "Dateien bleiben, wie sie sind.",
    next: "Weiter",
  },
};

/** Opens the choice of what goes along into another class or to a colleague. `chat` belongs to a class. */
export function HandOver({ chat, classes, onReady, items }: { chat: ChatEntry } & HandOverProps) {
  const [open, setOpen] = useState<Receiver | null>(null);
  /** What waits to be saved for a colleague. */
  const [passed, setPassed] = useState<Taken | null>(null);
  const waiting = useRef<Taken | null>(null);
  const pass = (taken: Taken | null) => setPassed(waiting.current = taken);
  // Whichever way this page goes away, the app gets the copies back.
  useEffect(() => () => forget(waiting.current?.files ?? []), []);
  const others = classes.filter(({ id }) => id !== chat.class);
  const works = chat.state === "working"
    ? "Das geht wieder, sobald der Agent fertig ist."
    : undefined;
  const close = () => setOpen(null);
  return (
    <>
      <IconButton
        icon={CopyPlus}
        name={WAYS.otherClass.title}
        aria-expanded={open === "otherClass"}
        unavailable={works ??
          (others.length === 0 ? "Dafür brauchst du eine zweite Klasse." : undefined)}
        onClick={() => setOpen("otherClass")}
      />
      <IconButton
        icon={Share2}
        name={WAYS.colleague.title}
        aria-expanded={open === "colleague" || passed !== null}
        unavailable={works}
        onClick={() => setOpen("colleague")}
      />
      {open && (
        <Choice
          chat={chat}
          receiver={open}
          others={others}
          items={items}
          onReady={(classId, taken) => {
            if (classId !== null) return onReady(classId, taken);
            close();
            pass(taken);
          }}
          onClose={close}
        />
      )}
      {passed && (
        <PassOn
          taken={passed}
          onClose={() => {
            forget(passed.files);
            pass(null);
          }}
        />
      )}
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

function Choice({ chat, receiver, others, items, onReady, onClose }: {
  chat: ChatEntry;
  receiver: Receiver;
  /** The classes to choose from. */
  others: Class[];
  items: Item[];
  /** Without a class it is for a colleague. */
  onReady: (classId: number | null, taken: Taken) => void;
  onClose: () => void;
}) {
  const [classId, setClassId] = useState(others.length === 1 ? others[0].id : null);
  const { listing, problem: listProblem, renew } = useClassFiles(chat.class);
  /** What the teacher has ticked or not, where it differs from what is ticked at first. */
  const [ticked, setTicked] = useState<ReadonlyMap<string, boolean>>(new Map());
  const { busy, problem, setProblem, run } = useAction();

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

  const way = WAYS[receiver];
  const isForClass = receiver === "otherClass";
  const prepare = () =>
    run(async () => {
      setProblem(null);
      const paths = files.filter(isTicked).map(({ path }) => path);
      const result = await ask(commands.handOver(chat.id, paths, receiver), explain);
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
      onReady(isForClass ? classId : null, handed.value);
      return null;
    });

  const isListed = listing !== null || listProblem !== null;
  return (
    <Dialog title={way.title} onClose={onClose}>
      <div className="hand-over" aria-busy={busy}>
        <p>{way.about}</p>
        <fieldset disabled={busy}>
          {isForClass && (
            <ClassMenu
              label="Klasse:"
              classes={others}
              classId={classId}
              none="Klasse auswählen"
              onChoose={setClassId}
            />
          )}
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
            disabled={busy || !isListed || (isForClass && classId === null)}
            onClick={() => void prepare()}
          >
            <ArrowRight />
            {way.next}
          </button>
          <button type="button" onClick={onClose}>Abbrechen</button>
        </div>
      </div>
    </Dialog>
  );
}
