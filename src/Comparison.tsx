import { LoaderCircle, Undo2 } from "lucide-react";
import { useCallback, useEffect, useReducer, useRef, useState } from "react";
import {
  commands,
  type Comparison_Serialize as Compared,
  type Difference_Serialize as Difference,
  type DrawnPage,
  type FileChange_Serialize as FileChange,
  type Side,
  type Unshown,
} from "./bindings.ts";
import { time } from "./Files.tsx";
import { Frame, PageOf } from "./PageOf.tsx";
import { ask, explain, explainUnshown } from "./problems.ts";

/** So many pictures are kept. Those that were drawn first go first, and are drawn again when the teacher comes back. */
const KEPT = 40;

const list = (pages: number[]) => new Intl.ListFormat("de").format(pages.map(String));

/** Draws the pages of both versions that the teacher sees, one after the other. */
function usePictures() {
  const box = useRef<HTMLDivElement>(null);
  const [pictures] = useState(() => new Map<string, DrawnPage | Unshown>());
  const [, redraw] = useReducer((count: number) => count + 1, 0);
  const visible = useRef(new Set<string>());
  const drawing = useRef(false);

  const draw = useCallback(async () => {
    if (drawing.current) return;
    drawing.current = true;
    const missing = () => [...visible.current].find((key) => !pictures.has(key));
    for (let key = missing(); key !== undefined; key = missing()) {
      const [version, page] = key.split(" ");
      const result = await ask(commands.drawPages(version, Number(page), Number(page)), explain);
      // The teacher has left the document.
      if ("data" in result && result.data === null) break;
      const done = "data" in result ? result.data : null;
      pictures.set(key, done?.kind === "pages" ? done.value[0] : done?.value ?? "appFault");
      for (const old of pictures.keys()) {
        if (pictures.size <= KEPT) break;
        if (!visible.current.has(old)) pictures.delete(old);
      }
      redraw();
    }
    drawing.current = false;
  }, [pictures]);

  useEffect(() => {
    const seen = visible.current;
    const observer = new IntersectionObserver((entries) => {
      for (const { target, isIntersecting } of entries) {
        const key = (target as HTMLElement).dataset.key ?? "";
        if (isIntersecting) seen.add(key);
        else seen.delete(key);
      }
      void draw();
    }, { root: box.current });
    for (const page of box.current?.querySelectorAll("[data-key]") ?? []) observer.observe(page);
    return () => {
      observer.disconnect();
      seen.clear();
    };
  }, [draw]);
  return { box, pictures };
}

function titleOf({ before, after }: Difference): string {
  if (!before) return `Seite ${after?.page} ist neu`;
  if (!after) return `Seite ${before.page} ist weg`;
  const was = before.page === after.page ? "" : ` (vorher Seite ${before.page})`;
  return `Seite ${after.page}${was} ist anders`;
}

function Pages({ before, after, differences, uncertain, zoom, name }:
  & Extract<Compared, { kind: "pages" }>["value"]
  & { zoom: number; name: string }) {
  const { box, pictures } = usePictures();
  const side = (label: string, version: string, one: Side | null, { area }: Difference) => {
    if (!one) return null;
    const [width, height] = one.size;
    const key = `${version} ${one.page}`;
    return (
      <figure>
        <figcaption>{label}</figcaption>
        <div className="paper" data-key={key} style={{ aspectRatio: `${width} / ${height}` }}>
          <PageOf page={one.page} drawn={pictures.get(key)}>
            {area && <Frame area={area} />}
          </PageOf>
        </div>
      </figure>
    );
  };
  return (
    <div
      className="pages comparison"
      ref={box}
      tabIndex={0}
      role="region"
      aria-label={`Vergleich von ${name}`}
    >
      <p role="status">
        {differences.length === 0
          ? "Auf den Seiten ist kein Unterschied zu sehen. Vielleicht hat der Agent etwas geändert, " +
            "das nur im Programm zu sehen ist, zum Beispiel Notizen zu den Folien."
          : "Alle anderen Seiten sind gleich geblieben."}
        {uncertain.length > 0 &&
          ` Auf Seite ${list(uncertain)} kann die App nicht alles zeigen. Ein Unterschied dort ` +
            "fällt hier vielleicht nicht auf."}
      </p>
      <ol style={{ width: `${zoom * 100}%` }}>
        {differences.map((one, index) => (
          <li key={index}>
            <h3>{titleOf(one)}</h3>
            <div className="sides">
              {side("Vorher", before, one.before, one)}
              {side("Nachher", after, one.after, one)}
            </div>
          </li>
        ))}
      </ol>
    </div>
  );
}

/** The pages that the agent has changed in a document, before and after it. */
export function Comparison({ classId, path, name, change, canUndo, busy, zoom, onUndo }: {
  classId: number;
  path: string;
  name: string;
  change: FileChange;
  /** It is the last change in the class. Otherwise undoing could take later ones back too. Null while that is not known. */
  canUndo: boolean | null;
  busy: boolean;
  /** The width of a page, as a part of the width of the panel. */
  zoom: number;
  onUndo: () => void;
}) {
  const [compared, setCompared] = useState<Compared | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const { answer } = change;

  useEffect(() => {
    let isHere = true;
    void ask(commands.compareChange(classId, path, answer), explain).then((result) => {
      if (!isHere) return;
      if ("message" in result) setProblem(result.message);
      else setCompared(result.data);
    });
    return () => {
      isHere = false;
    };
  }, [classId, path, answer]);

  return (
    <>
      <section className="last-change" aria-label="Änderung des Agenten">
        <p>
          <time>Vom Agenten geändert: {time(change.at)}</time>
          {change.description}
        </p>
        {change.isOutdated && (
          <p>Danach wurde die Datei noch einmal geändert. Das siehst du hier nicht.</p>
        )}
        {canUndo && (
          <button type="button" onClick={onUndo} disabled={busy}>
            <Undo2 />Rückgängig machen
          </button>
        )}
        {canUndo === false && (
          <p>
            Diese Änderung ist nicht die letzte in dieser Klasse. Die frühere Fassung der Datei
            findest du in der Liste der Dateien unter „Verlauf“.
          </p>
        )}
      </section>
      {problem && <p role="alert">{problem}</p>}
      {!compared && !problem && (
        <p role="status" className="status late">
          <LoaderCircle />Die Seiten werden verglichen …
        </p>
      )}
      {compared?.kind === "nothing" && (
        <p role="status">
          Die beiden Fassungen lassen sich nicht vergleichen. {explainUnshown(compared.value)}
        </p>
      )}
      {compared?.kind === "pages" && <Pages {...compared.value} zoom={zoom} name={name} />}
    </>
  );
}
