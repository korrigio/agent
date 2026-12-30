import { ArchiveRestore, CircleCheck, FolderOpen, FolderSearch, Save } from "lucide-react";
import { useEffect, useId, useState } from "react";
import type { Amount, FoundBackup_Serialize as FoundBackup } from "./bindings.ts";
import { time } from "./Files.tsx";
import type { Backup } from "./useBackup.ts";

const count = (number: number, one: string, many: string) =>
  `${number} ${number === 1 ? one : many}`;
const inWords = ({ classes, areas, chats, events }: Amount) =>
  new Intl.ListFormat("de").format([
    count(classes, "Klasse", "Klassen"),
    ...(areas > 0 ? [count(areas, "Bereich", "Bereiche")] : []),
    count(chats, "Chat", "Chats"),
    count(events, "Termin", "Termine"),
  ]);

/** Saves everything that the app knows into one file, and brings it back. */
export function BackupPoint({ backup, isShown }: {
  backup: Backup;
  /** The teacher sees this point of the settings. */
  isShown: boolean;
}) {
  const { size, look, task, saved, problem, save } = backup;
  const [withVersions, setWithVersions] = useState(true);
  useEffect(() => {
    if (isShown) void look();
  }, [isShown, look]);
  const versions = size ? size.whole - size.withoutVersions : 0;
  return (
    <>
      <p>
        Eine Sicherung ist eine einzige Datei mit allen Klassen, Bereichen, Chats, Terminen, Stunden
        und Schuljahresplänen, allem, was du zu erledigen hast, dem Gedächtnis, deinen Vorlagen und
        Lehrplänen, den früheren Fassungen deiner Dateien und deinen Einstellungen. Damit ziehst du
        auf einen neuen Computer um oder holst alles zurück, wenn etwas kaputtgeht.
      </p>
      <p>
        Bewahre die Datei an einem sicheren Ort auf, denn sie enthält alle deine Chats.
      </p>
      <p>
        Nicht darin sind die Dateien in deinen Ordnern: Sichere sie selbst. Deine KI-Zugänge, den
        Link zu deinem Stundenplan und die Spracherkennung richtest du auf einem neuen Computer neu
        ein.
      </p>
      {versions > 0 && (
        <div className="options">
          <label>
            <input
              type="checkbox"
              checked={withVersions}
              disabled={task !== null}
              onChange={() => setWithVersions(!withVersions)}
            />
            <span>
              Frühere Fassungen deiner Dateien mitnehmen<small>{versions} MB</small>
            </span>
          </label>
          {!withVersions && (
            <p>
              Nach dem Zurückholen kannst du ältere Änderungen des Agenten dann nicht mehr
              rückgängig machen.
            </p>
          )}
        </div>
      )}
      {size && (
        <p>
          Die Datei wird höchstens {withVersions ? size.whole : size.withoutVersions} MB groß.
        </p>
      )}
      <Working backup={backup} kind="save" text="Die Sicherung wird gespeichert und geprüft" />
      {problem?.kind === "save" && <p role="alert">{problem.text}</p>}
      {saved && (
        <div role="status">
          <p className="connected">
            <CircleCheck />
            <span>Gespeichert und geprüft: {saved.location} ({saved.megabytes} MB)</span>
          </p>
          {saved.leftOut > 0 && (
            <p>
              {saved.leftOut === 1
                ? "Eine frühere Fassung war schon vorher beschädigt und fehlt darin."
                : `${saved.leftOut} frühere Fassungen waren schon vorher beschädigt und fehlen darin.`}
            </p>
          )}
        </div>
      )}
      <div className="actions">
        <button
          type="button"
          className="primary"
          disabled={task !== null}
          onClick={() => void save(withVersions || versions === 0)}
        >
          <Save />Sicherung speichern
        </button>
      </div>
      <h3>Sicherung zurückholen</h3>
      <RestoreBackup backup={backup} />
    </>
  );
}

/** Lets the teacher choose a backup, shows what is in it, and brings it back when they agree. */
export function RestoreBackup({ backup }: { backup: Backup }) {
  const { task, found, problem, open, close, restore } = backup;
  const isBusy = task !== null;
  return (
    <>
      <Working backup={backup} kind="open" text="Die Sicherung wird geprüft" />
      {problem && problem.kind !== "save" && <p role="alert">{problem.text}</p>}
      {found
        ? (
          <section className="found-backup" aria-label="Gefundene Sicherung">
            <Found found={found} />
            <div className="actions">
              <button
                type="button"
                className="primary"
                disabled={isBusy}
                onClick={() => void restore()}
              >
                <ArchiveRestore />Alles zurückholen
              </button>
              <button type="button" disabled={isBusy} onClick={() => void close()}>
                Abbrechen
              </button>
            </div>
          </section>
        )
        : (
          <div className="actions">
            <button type="button" disabled={isBusy} onClick={() => void open()}>
              <FolderSearch />Sicherung auswählen
            </button>
          </div>
        )}
    </>
  );
}

function Found({ found: { made, holds, folders, replaces } }: { found: FoundBackup }) {
  const isEmpty = replaces && replaces.classes + replaces.chats + replaces.events === 0;
  return (
    <>
      <p>
        <strong>Sicherung vom {time(made)} Uhr</strong>
      </p>
      <p>Darin sind {inWords(holds)}.</p>
      {folders.length > 0 && (
        <>
          <p>In diesen Ordnern arbeitet der Agent danach:</p>
          <ul>
            {folders.map(({ className, location, isThere }) => (
              <li key={`${className} ${location}`}>
                <FolderOpen />
                <div>
                  {className}
                  <small>{location}</small>
                  {!isThere && (
                    <small>Nicht auf diesem Computer. Du wählst ihn danach neu aus.</small>
                  )}
                </div>
              </li>
            ))}
          </ul>
        </>
      )}
      {!isEmpty && (
        <p role="alert">
          {replaces
            ? `Das ersetzt alles, was jetzt in der App ist: ${
              inWords(replaces)
            }. Willst du etwas ` +
              "davon behalten, dann speichere es zuerst in einer eigenen Sicherung."
            : "Was jetzt in der App ist, lässt sich nicht lesen. Es wird ersetzt."}
        </p>
      )}
      <p>
        Deine Dateien in den Ordnern bleiben, wie sie sind. Die App startet danach neu. Öffnet sie
        sich nicht von selbst, dann öffne sie bitte.
      </p>
    </>
  );
}

function Working({ backup: { task }, kind, text }: {
  backup: Backup;
  kind: "save" | "open";
  text: string;
}) {
  const id = useId();
  if (task?.kind !== kind || task.done === null) return null;
  return (
    <div className="working">
      <p id={id}>{text}: {task.done} %</p>
      <progress aria-labelledby={id} value={task.done} max={100} />
    </div>
  );
}
