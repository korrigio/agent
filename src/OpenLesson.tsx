import { ArrowRight, FolderOpen, LoaderCircle, PackageOpen } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { FileChips, forget } from "./Attached.tsx";
import {
  type Class_Serialize as Class,
  commands,
  type Taken_Serialize as Taken,
} from "./bindings.ts";
import { ClassMenu } from "./ClassMenu.tsx";
import { Dialog, Wrong } from "./Dialog.tsx";
import { ask, explainLesson } from "./problems.ts";
import { useAction } from "./useAction.ts";
import { useDrops } from "./useDrops.ts";

type Opening = {
  classes: Class[];
  /** It waits for the first message in this class. */
  onReady: (classId: number, taken: Taken) => void;
};

/** Opens a lesson that a colleague has passed on as a file, see `PassOn`. */
export function OpenLesson(props: Opening) {
  const [isOpen, setIsOpen] = useState(false);
  return (
    <div className="open-lesson">
      <button type="button" aria-expanded={isOpen} onClick={() => setIsOpen(true)}>
        <PackageOpen />Material von Kollegen öffnen
      </button>
      {isOpen && <Open {...props} onClose={() => setIsOpen(false)} />}
    </div>
  );
}

function Open({ classes, onReady, onClose }: Opening & { onClose: () => void }) {
  const [taken, setTaken] = useState<Taken | null>(null);
  const [classId, setClassId] = useState(classes.length === 1 ? classes[0].id : null);
  const { busy, problem, run } = useAction();

  /** What waits here until it has a class. What arrives after the dialog was closed is not wanted any more. */
  const waiting = useRef<Taken | null>(null);
  const isWanted = useRef(true);
  useEffect(() => {
    isWanted.current = true;
    return () => {
      isWanted.current = false;
      forget(waiting.current?.files ?? []);
      waiting.current = null;
    };
  }, []);

  const open = (isDropped: boolean) =>
    run(async () => {
      const result = await ask(commands.openLesson(isDropped), explainLesson);
      if ("message" in result) return result.message;
      const { data } = result;
      if (data === null) return null;
      if (!isWanted.current) {
        forget(data.files);
        return null;
      }
      forget(waiting.current?.files ?? []);
      setTaken(waiting.current = data);
      return null;
    });
  const drops = useDrops(!busy, () => void open(true));

  return (
    <Dialog title="Material von Kollegen öffnen" onClose={onClose}>
      <div className="hand-over" aria-busy={busy}>
        {!taken && (
          <p>
            Wähle die ZIP-Datei aus, die dir jemand aus Korrigio Agent weitergegeben hat, oder zieh
            sie in dieses Fenster. Du siehst zuerst, was darin ist.
          </p>
        )}
        {taken && (
          <>
            <h3>{taken.origin.chat}</h3>
            {taken.origin.summary && <p className="summary">{taken.origin.summary}</p>}
            <FileChips
              label="Dateien darin"
              files={taken.files.map((file) => ({ key: file.id, ...file }))}
            />
            {classes.length > 0
              ? (
                <>
                  <p>
                    In der Klasse, die du auswählst, beginnt ein neuer Chat damit. Der Agent sagt
                    dir zuerst, was er für diese Klasse ändern würde.
                  </p>
                  <ClassMenu
                    label="Klasse:"
                    classes={classes}
                    classId={classId}
                    none="Klasse auswählen"
                    onChoose={setClassId}
                  />
                </>
              )
              : (
                <p>
                  Dafür brauchst du eine Klasse. Schließe dieses Fenster, klicke auf „Neue Klasse“
                  und öffne die Datei dann noch einmal.
                </p>
              )}
          </>
        )}
        <Wrong message={problem ?? drops.problem} />
        {busy && (
          <p role="status" className="status">
            <LoaderCircle />Die Datei wird gelesen …
          </p>
        )}
        <div className="actions">
          {taken && classes.length > 0 && (
            <button
              type="button"
              className="primary"
              disabled={busy || classId === null}
              onClick={() => {
                if (classId === null) return;
                waiting.current = null;
                onReady(classId, taken);
              }}
            >
              <ArrowRight />Chat vorbereiten
            </button>
          )}
          <button
            type="button"
            className={taken ? undefined : "primary"}
            disabled={busy}
            onClick={() => void open(false)}
          >
            <FolderOpen />
            {taken ? "Andere ZIP-Datei auswählen" : "ZIP-Datei auswählen"}
          </button>
          <button type="button" onClick={onClose}>Abbrechen</button>
        </div>
        {drops.isOver && <div className="drop-here">Loslassen, um die ZIP-Datei zu öffnen</div>}
      </div>
    </Dialog>
  );
}
