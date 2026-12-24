import { ArrowLeft, ExternalLink, LoaderCircle, X, ZoomIn, ZoomOut } from "lucide-react";
import { useEffect, useState } from "react";
import { commands, type Document } from "./bindings.ts";
import { nameOf } from "./Files.tsx";
import { IconButton } from "./IconButton.tsx";
import { Pages } from "./Pages.tsx";
import { ask, explain, explainUnshown } from "./problems.ts";
import { useAction } from "./useAction.ts";

/** How often the app looks whether the file has changed, in milliseconds. */
const INTERVAL = 1000;

/** The width of a page, as a part of the width of the panel. */
const ZOOMS = [1, 1.5, 2, 3];

/**
 * Reads the file, and again after every change. It can be changed by the agent, by Word or by a synchronised folder, so
 * nobody tells the window about it.
 */
function useDocument(classId: number, path: string) {
  const [shown, setShown] = useState<Document | null>(null);
  /** Why the newest version is missing. */
  const [problem, setProblem] = useState<string | null>(null);

  useEffect(() => {
    let isHere = true;
    let timer: ReturnType<typeof setTimeout>;
    /** The stamp of the last reading, whatever came of it, so that nothing is read twice. */
    let read: string | null = null;
    /** The newest stamp. */
    let last: string | null = null;
    let message: string | null = null;
    let hasFailed = false;
    const tell = (next: string | null) => setProblem(message = next);

    const show = async () => {
      const result = await ask(commands.showDocument(classId, path), explain, message);
      if (!isHere) return;
      hasFailed = "message" in result;
      read = last;
      if ("message" in result) return tell(result.message);
      // Without a result the app has gone on to another document. The next look at the file reads it again.
      read = last = result.data?.stamp ?? null;
      if (!result.data) return;
      setShown(result.data);
      tell(null);
    };
    const look = async () => {
      const result = await ask(commands.fileStamp(classId, path), explain, message);
      if (!isHere) return;
      if ("message" in result) return tell(result.message);
      // As long as it differs each time, somebody is still writing.
      const isQuiet = result.data === last;
      last = result.data;
      if (last !== read) return isQuiet ? show() : undefined;
      if (!hasFailed) tell(null);
    };
    const goOn = () => {
      timer = setTimeout(async () => {
        if (globalThis.document.visibilityState === "visible") await look();
        if (isHere) goOn();
      }, INTERVAL);
    };
    void show().then(() => isHere && goOn());

    // A program that kept the file for itself may be closed now.
    const onFocus = () => {
      if (hasFailed) read = null;
    };
    globalThis.addEventListener("focus", onFocus);
    return () => {
      isHere = false;
      clearTimeout(timer);
      globalThis.removeEventListener("focus", onFocus);
    };
  }, [classId, path]);
  return { shown, problem };
}

/** One file of the class with all its pages, over the list of the files. */
export function DocumentView({ classId, path, onBack, onClose }: {
  classId: number;
  path: string;
  /** Goes to the list of the files. */
  onBack: () => void;
  onClose: () => void;
}) {
  const { shown, problem } = useDocument(classId, path);
  const [zoom, setZoom] = useState(0);
  /** The page that the teacher sees, counted from 1. */
  const [page, setPage] = useState(1);
  /** The address of a picture that the window cannot show. */
  const [broken, setBroken] = useState<string | null>(null);
  const { busy, problem: openProblem, run } = useAction();
  const name = nameOf(path);

  const open = (
    <button
      type="button"
      disabled={busy}
      onClick={() =>
        run(async () => {
          const result = await ask(commands.openFile(classId, path), explain);
          return "message" in result ? result.message : null;
        })}
    >
      <ExternalLink />Öffnen
    </button>
  );
  const message = openProblem ?? problem;
  const content = shown?.content;
  const isDamaged = content?.kind === "picture" && content.value === broken;
  const reason = isDamaged ? "damaged" : content?.kind === "nothing" ? content.value : null;
  const hasContent = content !== undefined && reason === null;
  return (
    <section className="document" aria-label={name} aria-busy={busy}>
      <header>
        <IconButton icon={ArrowLeft} name="Alle Dateien" onClick={onBack} />
        <h2 title={path}>{name}</h2>
        <IconButton icon={X} name="Schließen" label="Dateien schließen" onClick={onClose} />
      </header>
      <div className="document-tools">
        {open}
        {hasContent && (
          <>
            {content.kind === "pages" && (
              <span>
                Seite {Math.min(page, content.value.sizes.length)} von {content.value.sizes.length}
              </span>
            )}
            <div>
              <IconButton
                icon={ZoomOut}
                name="Kleiner"
                disabled={zoom === 0}
                onClick={() => setZoom(zoom - 1)}
              />
              <IconButton
                icon={ZoomIn}
                name="Größer"
                disabled={zoom === ZOOMS.length - 1}
                onClick={() => setZoom(zoom + 1)}
              />
            </div>
          </>
        )}
      </div>
      {message && <p role="alert">{message}</p>}
      {reason && <p role="status">{explainUnshown(reason)}</p>}
      {!content && !problem && (
        <p role="status" className="status late">
          <LoaderCircle />Die Seiten werden vorbereitet …
        </p>
      )}
      {hasContent && content.kind === "pages" && (
        <Pages name={name} {...content.value} zoom={ZOOMS[zoom]} onPage={setPage} />
      )}
      {hasContent && content.kind === "picture" && (
        <div className="pages" tabIndex={0} role="region" aria-label={`Bild ${name}`}>
          <img
            src={content.value}
            alt={name}
            style={{ width: `${ZOOMS[zoom] * 100}%` }}
            onError={() =>
              setBroken(content.value)}
          />
        </div>
      )}
    </section>
  );
}
