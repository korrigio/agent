import { CircleCheck, Save } from "lucide-react";
import { useState } from "react";
import { FileChips } from "./Attached.tsx";
import { commands, type Taken_Serialize as Taken } from "./bindings.ts";
import { Dialog, Wrong } from "./Dialog.tsx";
import { MAX_SUMMARY, NoSummary } from "./FromElsewhere.tsx";
import { ask, explain } from "./problems.ts";
import { useAction } from "./useAction.ts";

/** The app cuts off a longer title, see `MAX_NAME` in `src-tauri/src/agent/store.rs`. */
const MAX_TITLE = 60;

/** Everything that a colleague will get, before it is saved into one file. The app sends it to nobody. */
export function PassOn({ taken, onClose }: { taken: Taken; onClose: () => void }) {
  const { origin, files, problem: noSummary } = taken;
  const [title, setTitle] = useState(origin.chat);
  const [summary, setSummary] = useState(origin.summary);
  /** Where the file is that has exactly this. */
  const [saved, setSaved] = useState<string | null>(null);
  const { busy, problem, run } = useAction();

  const save = () =>
    run(async () => {
      const ids = files.map(({ id }) => id);
      const result = await ask(commands.saveLesson(title, summary, ids), explain);
      if ("message" in result) return result.message;
      if (result.data !== null) setSaved(result.data);
      return null;
    });
  const change = (set: (text: string) => void) => (text: string) => {
    set(text);
    setSaved(null);
  };
  return (
    <Dialog title="An Kollegen weitergeben" onClose={onClose}>
      <form
        className="hand-over"
        aria-busy={busy}
        onSubmit={(event) => {
          event.preventDefault();
          void save();
        }}
      >
        <p>Das alles geht mit, und sonst nichts. Lies es durch und ändere, was nicht passt.</p>
        {noSummary && <NoSummary problem={noSummary} />}
        <label>
          Titel
          <input
            value={title}
            maxLength={MAX_TITLE}
            placeholder="Zum Beispiel: Der Globus"
            disabled={busy}
            onChange={({ target }) => change(setTitle)(target.value)}
          />
        </label>
        <label>
          Ziel und Konzept
          <textarea
            rows={7}
            maxLength={MAX_SUMMARY}
            value={summary}
            disabled={busy}
            onChange={({ target }) => change(setSummary)(target.value)}
          />
        </label>
        <FileChips
          label="Dateien, die mitgehen"
          files={files.map((file) => ({ key: file.id, ...file }))}
        />
        <p>
          <strong>
            Gib nur Material weiter, das du weitergeben darfst, und keine Daten von Schülern.
          </strong>
        </p>
        <p className="hint">
          In den Eigenschaften der Kopien steht dein Name nicht mehr. Was in den Dateien selbst zu
          lesen ist, bleibt.
        </p>
        <Wrong message={problem} />
        {saved !== null && (
          <p role="status" className="status">
            <CircleCheck />
            <span>
              Gespeichert:{" "}
              {saved}. Gib die Datei selbst weiter, zum Beispiel per E-Mail, auf einem USB-Stick
              oder in der Cloud deiner Schule. Die App verschickt nichts.
            </span>
          </p>
        )}
        <div className="actions">
          <button
            type="submit"
            className={saved === null ? "primary" : undefined}
            disabled={busy || title.trim() === ""}
          >
            <Save />Als ZIP-Datei speichern
          </button>
          <button type="button" onClick={onClose}>
            {saved === null ? "Abbrechen" : "Fertig"}
          </button>
        </div>
      </form>
    </Dialog>
  );
}
