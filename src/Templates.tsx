import { Check, FilePlus2, Pencil, Trash2 } from "lucide-react";
import { type FormEvent, useCallback, useEffect, useRef, useState } from "react";
import { commands, type Template_Serialize as Template, type TemplateProblem } from "./bindings.ts";
import { FileIcon } from "./FileIcon.tsx";
import { IconButton } from "./IconButton.tsx";
import { ask, explain, FAILED } from "./problems.ts";
import { useAction, useChanges, useLatest } from "./useAction.ts";

/** The app cuts off longer ones and takes no more of them, see `src-tauri/src/agent/templates.rs`. */
const MAX_NAME = 60;
const MAX_PURPOSE = 200;
const MAX_TEMPLATES = 15;

const FULL =
  `Mehr als ${MAX_TEMPLATES} Vorlagen passen nicht in die App. Lösche zuerst eine andere.`;

/** What the teacher reads when a file did not become a template. */
function explainRefusal(problem: TemplateProblem): string {
  switch (problem.kind) {
    case "wrongKind":
      return "Eine Vorlage ist eine Datei aus Word oder PowerPoint, ohne Makros. Eine ältere Datei " +
        "(.doc oder .ppt) speicherst du dort zuerst im neuen Format.";
    case "tooLarge":
      return "Diese Datei ist zu groß. Eine Vorlage darf höchstens 20 MB haben. Lösche große Bilder " +
        "daraus und versuche es noch einmal.";
    case "tooMany":
      return FULL;
    case "locked":
      return "Ein Passwort schützt diese Datei. Entferne es und füge sie noch einmal hinzu.";
    case "damaged":
      return "Der Agent kann mit dieser Datei nicht arbeiten. Öffne sie in Word oder PowerPoint, " +
        "speichere sie unter einem neuen Namen und füge die neue Datei hinzu.";
    case "unreadable":
      return "Der Computer gibt diese Datei nicht her. Speichere sie zuerst bei dir.";
    case "app":
      return explain(problem.detail);
    default:
      return FAILED;
  }
}

/** What the teacher is writing about a template. */
type Draft = { id: number; name: string; purpose: string };

/** Worksheets and presentations of the teacher that show how new ones shall look. */
export function Templates() {
  const [templates, setTemplates] = useState<Template[] | null>(null);
  const [draft, setDraft] = useState<Draft | null>(null);
  /** The one that the teacher may want to delete. */
  const [deleting, setDeleting] = useState<number | null>(null);
  const [isAdding, setIsAdding] = useState(false);
  const [listProblem, setListProblem] = useState<string | null>(null);
  const action = useAction();
  const { busy, problem } = action;

  const begin = useLatest();
  const renew = useCallback(async () => {
    const isLast = begin();
    const result = await ask(commands.readTemplates(), explain);
    if (!isLast()) return;
    if ("message" in result) return setListProblem(result.message);
    setListProblem(null);
    setTemplates(result.data);
  }, [begin]);
  const change = useChanges(action, renew, null);

  const add = async () => {
    setIsAdding(true);
    await action.run(async () => {
      const result = await ask(commands.addTemplate(), explainRefusal);
      if ("message" in result) return result.message;
      if (result.data === null) return null;
      const one = result.data;
      await renew();
      // Also when the list could not be read again: the fields of the new one are open then.
      setTemplates((known) =>
        known?.some(({ id }) => id === one.id) ? known : [...(known ?? []), one]
      );
      setDeleting(null);
      setDraft({ id: one.id, name: one.name, purpose: one.purpose });
      return null;
    });
    setIsAdding(false);
  };

  const message = problem ?? listProblem;
  const isFull = templates !== null && templates.length >= MAX_TEMPLATES;
  return (
    <div className="templates">
      <p>
        Füge ein Arbeitsblatt oder eine Präsentation von dir hinzu. Der Agent macht neue Dateien
        dann so, wie sie aussieht: Er übernimmt Seite, Kopf- und Fußzeile, Schriften, Farben und die
        Art, wie Aufgaben nummeriert sind, aber nicht den alten Inhalt. Ein fertiges Blatt genügt,
        du musst nichts daran vorbereiten.
      </p>
      <p>
        Die App behält eine Kopie. Jeder Chat kennt deine Vorlagen und zeigt dir, welche der Agent
        benutzt hat. Was du im Chat sagst, geht vor.
      </p>
      {message && <p role="alert">{message}</p>}
      {templates && templates.length > 0 && (
        <ul>
          {templates.map((template) => (
            <li key={template.id}>
              <FirstPage template={template} />
              {draft?.id === template.id
                ? (
                  <Form
                    draft={draft}
                    busy={busy}
                    onChange={setDraft}
                    onSave={() =>
                      change(
                        () => commands.changeTemplate(draft.id, draft.name, draft.purpose),
                        () => setDraft(null),
                      )}
                    onCancel={() => setDraft(null)}
                  />
                )
                : (
                  <div className="template-text">
                    <h3>
                      <FileIcon name={template.kind === "word" ? "a.docx" : "a.pptx"} />
                      <span>{template.name}</span>
                    </h3>
                    <p className={template.purpose ? undefined : "hint"}>
                      {template.purpose ||
                        "Schreib dazu, wofür die Vorlage ist. Dann weiß der Agent, wann sie passt."}
                    </p>
                    {deleting === template.id
                      ? (
                        <div role="alert">
                          <p>
                            Die App löscht ihre Kopie. Deine eigene Datei und alles, was der Agent
                            schon gemacht hat, bleiben.
                          </p>
                          <div className="actions">
                            <button
                              type="button"
                              className="danger"
                              disabled={busy}
                              onClick={() =>
                                change(
                                  () => commands.deleteTemplate(template.id),
                                  () => setDeleting(null),
                                )}
                            >
                              <Trash2 />Vorlage löschen
                            </button>
                            <button type="button" onClick={() => setDeleting(null)} autoFocus>
                              Behalten
                            </button>
                          </div>
                        </div>
                      )
                      : (
                        <div className="actions">
                          <IconButton
                            icon={Pencil}
                            name="Ändern"
                            label={`Ändern: ${template.name}`}
                            disabled={busy || draft !== null}
                            onClick={() => {
                              setDeleting(null);
                              const { id, name, purpose } = template;
                              setDraft({ id, name, purpose });
                            }}
                          />
                          <IconButton
                            icon={Trash2}
                            name="Löschen"
                            label={`Löschen: ${template.name}`}
                            disabled={busy}
                            onClick={() => setDeleting(template.id)}
                          />
                        </div>
                      )}
                  </div>
                )}
            </li>
          ))}
        </ul>
      )}
      {isAdding && <p role="status">Wähle eine Datei. Danach sieht die App sie sich kurz an …</p>}
      {isFull ? <p className="hint">{FULL}</p> : (
        <button
          type="button"
          disabled={busy || templates === null || draft !== null}
          onClick={() => void add()}
        >
          <FilePlus2 />Vorlage hinzufügen
        </button>
      )}
    </div>
  );
}

/** By it the teacher sees that it is the right file and that the app can read it. */
function FirstPage({ template: { name, picture } }: { template: Template }) {
  return picture ? <img src={picture} alt={`Erste Seite: ${name}`} /> : (
    <small className="no-page">
      Die App kann die erste Seite nicht zeigen. Der Agent kann die Vorlage trotzdem benutzen.
    </small>
  );
}

function Form({ draft, busy, onChange, onSave, onCancel }: {
  draft: Draft;
  busy: boolean;
  onChange: (draft: Draft) => void;
  onSave: () => void;
  onCancel: () => void;
}) {
  const save = (event: FormEvent) => {
    event.preventDefault();
    onSave();
  };
  // A new template is the last one, and its fields would open below the edge.
  const form = useRef<HTMLFormElement>(null);
  useEffect(() => void form.current?.scrollIntoView({ block: "nearest" }), []);
  return (
    <form className="template-text" ref={form} onSubmit={save}>
      <label>
        Name
        <input
          value={draft.name}
          maxLength={MAX_NAME}
          autoFocus
          onFocus={(event) => event.target.select()}
          onChange={(event) => onChange({ ...draft, name: event.target.value })}
        />
      </label>
      <label>
        Wofür ist sie?
        <textarea
          value={draft.purpose}
          maxLength={MAX_PURPOSE}
          rows={2}
          placeholder="Zum Beispiel: für alle Arbeitsblätter in der Unterstufe"
          onChange={(event) => onChange({ ...draft, purpose: event.target.value })}
        />
      </label>
      <div className="actions">
        <button type="submit" className="primary" disabled={busy || draft.name.trim() === ""}>
          <Check />Speichern
        </button>
        <button type="button" onClick={onCancel}>Abbrechen</button>
      </div>
    </form>
  );
}
