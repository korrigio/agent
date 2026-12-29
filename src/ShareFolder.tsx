import { FolderSymlink, Lightbulb } from "lucide-react";
import { useState } from "react";
import { BeginChat, type TalkProps } from "./BeginTalk.tsx";
import { type Class_Serialize as Class, commands } from "./bindings.ts";
import { ClassMenu } from "./ClassMenu.tsx";
import { Dialog, Wrong } from "./Dialog.tsx";
import { ask, explain } from "./problems.ts";
import { inWords, isWhollyShared } from "./Files.tsx";
import { useAction } from "./useAction.ts";

/** Stands for the folder that the app makes. No other choice is called like this. */
const NEW = "";

/** The teacher sees this as their own first message. How the agent goes on is in `src-tauri/src/agent/instructions.md`. */
const suggestMaterial = (folder: string, other: string) =>
  `Diese Klasse teilt jetzt den Ordner „${folder}“ mit ${other}. Schlag mir vor, welches Material aus den ` +
  "anderen Ordnern dieser Klasse dorthin gehört.";

/** The folders of one of the two classes that the other one does not reach yet. */
const foldersFor = (owner: Class, receiver: Class) =>
  owner.folders
    .filter(({ shared }) => !shared.some((one) => one.class === receiver.id))
    .map((folder) => ({ key: `${owner.id}/${folder.name}`, folder, owner, receiver }));

/** Two parallel classes use the same folder: a new one, or one that one of them has. No file is moved by it. */
export function ShareFolder({ known, others, talk, onChanged, onClose }: {
  known: Class;
  /** At least one. */
  others: Class[];
  /** Nothing without a connected service. */
  talk: TalkProps | null;
  /** Reads the list of the classes again. */
  onChanged: () => Promise<void>;
  onClose: () => void;
}) {
  const [otherId, setOtherId] = useState(others.length === 1 ? others[0].id : null);
  /** What the teacher has chosen for these two classes. */
  const [chosen, setChosen] = useState<string | null>(null);
  /** The new folder, as soon as it is there. */
  const [made, setMade] = useState<string | null>(null);
  const { busy, problem, setProblem, run } = useAction();

  const other = others.find(({ id }) => id === otherId);
  const folders = other ? [...foldersFor(known, other), ...foldersFor(other, known)] : [];
  // A third class belongs to those that share a whole folder already.
  const wanted = chosen ?? folders.find(({ folder }) => isWhollyShared(folder))?.key ?? NEW;

  const share = (other: Class) =>
    run(async () => {
      const existing = folders.find(({ key }) => key === wanted);
      const result = existing
        ? await ask(
          commands.shareFolder(existing.owner.id, existing.folder.name, existing.receiver.id),
          explain,
        )
        : await ask(commands.makeSharedFolder(known.id, other.id), explain);
      await onChanged();
      if ("message" in result) return result.message;
      if (existing) onClose();
      else setMade(result.data);
      return null;
    });

  const option = (key: string, name: string, about: string) => (
    <label className="option" key={key}>
      <input
        type="radio"
        name="shared-folder"
        checked={wanted === key}
        onChange={() => setChosen(key)}
      />
      <span>
        {name}
        <small>{about}</small>
      </span>
    </label>
  );

  return (
    <Dialog title="Mit Parallelklasse teilen" onClose={onClose}>
      {made !== null && other
        ? (
          <div className="question">
            <p role="status">
              {inWords([known.name, other.name])}{" "}
              haben jetzt den gemeinsamen Ordner „{made}“. Er ist noch leer.
            </p>
            {talk
              ? (
                <>
                  <p>
                    Der Agent kann dir vorschlagen, welches Material von {known.name}{" "}
                    hineingehört. Er verschiebt erst etwas, wenn du zustimmst. Für die Dateien von
                    {" "}
                    {other.name} kannst du ihn dort in einem Chat darum bitten.
                  </p>
                  <BeginChat
                    place={`shared folder of ${known.id}`}
                    classId={known.id}
                    icon={Lightbulb}
                    name="Material vorschlagen lassen"
                    text={suggestMaterial(made, other.name)}
                    onDecline={onClose}
                    {...talk}
                  />
                </>
              )
              : (
                <div className="actions">
                  <button type="button" className="primary" onClick={onClose}>Fertig</button>
                </div>
              )}
          </div>
        )
        : (
          <form
            className="share-folder"
            aria-busy={busy}
            onSubmit={(event) => {
              event.preventDefault();
              if (other) void share(other);
            }}
          >
            <p>
              Beide Klassen benutzen dann dieselben Dateien: Was du in der einen änderst, ändert
              sich auch in der anderen. Chats, Termine und Gedächtnis bleiben getrennt.
            </p>
            <ClassMenu
              label="Teilen mit:"
              classes={others}
              classId={otherId}
              none="Klasse auswählen"
              onChoose={(classId) => {
                setOtherId(classId);
                setChosen(null);
                setProblem(null);
              }}
            />
            {other && (
              <div className="options">
                <fieldset disabled={busy}>
                  <legend>Welchen Ordner sollen beide benutzen?</legend>
                  {option(
                    NEW,
                    "Einen neuen gemeinsamen Ordner",
                    "Die App legt ihn neben einem Ordner dieser Klasse an. Beide Klassen behalten ihre " +
                      "bisherigen Ordner, zum Beispiel für eigene Prüfungen.",
                  )}
                  {folders.map(({ key, folder, owner }) =>
                    option(
                      key,
                      folder.name,
                      `Ordner von ${owner.name}. Alles darin gehört dann zu beiden Klassen.`,
                    )
                  )}
                </fieldset>
              </div>
            )}
            <Wrong message={problem} />
            <div className="actions">
              <button type="submit" className="primary" disabled={busy || !other}>
                <FolderSymlink />Ordner teilen
              </button>
              <button type="button" onClick={onClose}>Abbrechen</button>
            </div>
          </form>
        )}
    </Dialog>
  );
}
