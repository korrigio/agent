import {
  ArrowLeft,
  ExternalLink,
  FileDiff,
  FileDown,
  FolderOpen,
  LoaderCircle,
  Printer,
  RefreshCw,
  SquareDashedMousePointer,
  X,
  ZoomIn,
  ZoomOut,
} from "lucide-react";
import { useEffect, useState } from "react";
import {
  type Area,
  commands,
  type Document_Serialize as Document,
  type LastChange,
  type MarkedPlace,
} from "./bindings.ts";
import { Comparison } from "./Comparison.tsx";
import { nameOf, opensInProgram } from "./Files.tsx";
import { IconButton } from "./IconButton.tsx";
import { type DocumentPlace, Pages } from "./Pages.tsx";
import { MAX_PLACES } from "./places.ts";
import { ask, explain, explainUnshown, openFile } from "./problems.ts";
import { ReplacePdf } from "./ReplacePdf.tsx";
import { changeAnd, useAction } from "./useAction.ts";
import { usePdf } from "./usePdf.ts";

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
  /** How often the teacher has changed the file here. */
  const [changes, setChanges] = useState(0);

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
  }, [classId, path, changes]);
  return { shown, problem, readAgain: () => setChanges((count) => count + 1) };
}

/** One file of the class with all its pages, over the list of the files. */
export function DocumentView(
  {
    classId,
    path,
    start,
    place,
    places,
    lastChange,
    onMark,
    onChanged,
    onRenamed,
    onBack,
    onClose,
  }: {
    classId: number;
    path: string;
    /** Goes to a page of it. */
    start?: { page?: number };
    /** Where the teacher was in it. */
    place: DocumentPlace;
    /** Everything that is marked for the next message, also in other documents. */
    places: MarkedPlace[];
    /** The only change in the class that can be undone at the moment. Undefined until the app has looked. */
    lastChange: LastChange | null | undefined;
    onMark: (place: MarkedPlace) => void;
    /** Something in the class can be different now, because the teacher has undone a change or saved a PDF here. */
    onChanged: () => Promise<void>;
    /** The file has this path again. */
    onRenamed: (path: string) => void;
    /** Goes to the list of the files. */
    onBack: () => void;
    onClose: () => void;
  },
) {
  const { shown, problem, readAgain } = useDocument(classId, path);
  const [zoom, setZoom] = useState(place.zoom);
  const zoomTo = (step: number) => setZoom(place.zoom = step);
  /** The page that the teacher sees, counted from 1. */
  const [page, setPage] = useState(place.page);
  /** The address of a picture that the window cannot show. */
  const [broken, setBroken] = useState<string | null>(null);
  const { busy, problem: actionProblem, run } = useAction();
  const [isMarking, setIsMarking] = useState(false);
  /** The change that the teacher compares. */
  const [compared, setCompared] = useState<number | null>(null);
  // The teacher wants to see a page and not the comparison.
  useEffect(() => {
    if (start?.page) setCompared(null);
  }, [start]);
  const name = nameOf(path);

  const open = (
    <button
      type="button"
      disabled={busy}
      onClick={() => run(() => openFile(classId, path))}
    >
      {opensInProgram(path)
        ? (
          <>
            <ExternalLink />Öffnen
          </>
        )
        : (
          <>
            <FolderOpen />Im Ordner zeigen
          </>
        )}
    </button>
  );
  const message = actionProblem ?? problem;
  const content = shown?.content;
  const isDamaged = content?.kind === "picture" && content.value === broken;
  const reason = isDamaged ? "damaged" : content?.kind === "nothing" ? content.value : null;
  const hasContent = content !== undefined && reason === null;

  const change = shown?.change ?? null;
  const isComparing = change !== null && change.answer === compared;
  const undo = () => {
    if (!change) return;
    const { answer, renamedFrom } = change;
    void changeAnd(run, onChanged)(() => commands.undoChange(classId, answer), () => {
      setCompared(null);
      if (renamedFrom === null) readAgain();
      else onRenamed(renamedFrom);
    });
  };

  const pdf = usePdf({
    classId,
    path,
    run,
    onTried: async () => {
      await onChanged();
      readAgain();
    },
  });
  const isPdf = path.toLowerCase().endsWith(".pdf");

  const isFull = places.length >= MAX_PLACES;
  const version = content?.kind === "pages" ? content.value.version : null;
  /** The number of a place is that at the message field. On another version it can be somewhere else. */
  const marks = places
    .map((place, index) => ({ ...place, number: index + 1 }))
    .filter((place) => place.path === path && place.version === version);
  const mark = (page: number, area: Area) => {
    if (version !== null) onMark({ path, version, page, area });
  };
  const markingHint = () => {
    if (isFull) return "Mehr Stellen passen nicht in eine Nachricht.";
    if (marks.length > 0) {
      return "Schreib im Chat, was sich dort ändern soll. Du kannst noch weitere Stellen markieren.";
    }
    return "Zieh mit der Maus einen Rahmen um die Stelle. Mit der Eingabetaste markierst du die " +
      "ganze Seite.";
  };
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
            {content.kind === "pages" && !isComparing && (
              <span>
                Seite {Math.min(page, content.value.sizes.length)} von {content.value.sizes.length}
              </span>
            )}
            <div>
              <IconButton
                icon={ZoomOut}
                name="Kleiner"
                disabled={zoom === 0}
                onClick={() => zoomTo(zoom - 1)}
              />
              <IconButton
                icon={ZoomIn}
                name="Größer"
                disabled={zoom === ZOOMS.length - 1}
                onClick={() => zoomTo(zoom + 1)}
              />
            </div>
          </>
        )}
      </div>
      {hasContent && content.kind === "pages" && (
        <div className="document-tools together">
          <button
            type="button"
            aria-pressed={isMarking && !isComparing}
            onClick={() => {
              setIsMarking(isComparing || !isMarking);
              setCompared(null);
            }}
          >
            <SquareDashedMousePointer />Stelle markieren
          </button>
          {change && (
            <button
              type="button"
              aria-pressed={isComparing}
              onClick={() => setCompared(isComparing ? null : change.answer)}
            >
              <FileDiff />Was hat sich geändert?
            </button>
          )}
          <div className="document-tools together">
            {!isPdf && (
              <button type="button" disabled={busy} onClick={() => pdf.save()}>
                <FileDown />Als PDF speichern
              </button>
            )}
            <button type="button" disabled={busy} onClick={pdf.print}>
              <Printer />Zum Drucken öffnen
            </button>
          </div>
        </div>
      )}
      {hasContent && shown?.hasOldPdf && (
        <div className="document-tools" role="status">
          Das PDF daneben zeigt noch eine frühere Fassung.
          <button type="button" disabled={busy} onClick={() => pdf.save()}>
            <RefreshCw />PDF erneuern
          </button>
        </div>
      )}
      {pdf.done && <p role="status">{pdf.done}</p>}
      {pdf.foreign && (
        <ReplacePdf
          foreign={pdf.foreign}
          onReplace={() => pdf.save(pdf.foreign?.version)}
          onKeep={pdf.keep}
        />
      )}
      {isMarking && !isComparing && version !== null && <p role="status">{markingHint()}</p>}
      {message && <p role="alert">{message}</p>}
      {reason && <p role="status">{explainUnshown(reason)}</p>}
      {!content && !problem && (
        <p role="status" className="status late">
          <LoaderCircle />Die Seiten werden vorbereitet …
        </p>
      )}
      {hasContent && isComparing && (
        <Comparison
          key={change.answer}
          classId={classId}
          path={path}
          name={name}
          change={change}
          canUndo={lastChange === undefined ? null : lastChange?.answer === change.answer}
          busy={busy}
          zoom={ZOOMS[zoom]}
          onUndo={undo}
        />
      )}
      {hasContent && content.kind === "pages" && !isComparing && (
        <Pages
          name={name}
          {...content.value}
          zoom={ZOOMS[zoom]}
          start={start}
          place={place}
          marks={marks}
          marking={isMarking && !isFull ? { onMark: mark, onEnd: () => setIsMarking(false) } : null}
          onPage={setPage}
        />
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
