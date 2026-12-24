import type { Class_Serialize as Class } from "./bindings.ts";
import { compare } from "./Files.tsx";

/** All classes on the board. The first thing the teacher sees. */
export function Overview({ classes, problem, busy, onOpen, onCreate, onOpenLicences }: {
  /** Nothing until they are loaded. */
  classes: Class[] | null;
  problem: string | null;
  busy: boolean;
  onOpen: (chosen: Class) => void;
  onCreate: () => void;
  onOpenLicences: () => void;
}) {
  const sorted = [...classes ?? []].sort((a, b) => compare(a.name, b.name));
  return (
    <main className="board overview">
      {classes && <h1>{sorted.length > 0 ? "Deine Klassen" : "Deine erste Klasse"}</h1>}
      {problem && <p role="alert">{problem}</p>}
      {classes?.length === 0 && (
        <p>
          Wähle den Ordner, in dem dein Material für diese Klasse liegt. Du hast noch keinen? Dann
          lege gleich im nächsten Fenster einen neuen an. Der Agent arbeitet nur in diesem Ordner.
        </p>
      )}
      {sorted.length > 0 && (
        <ul className="classes">
          {sorted.map((one) => (
            <li key={one.id}>
              <button type="button" onClick={() => onOpen(one)} disabled={busy}>
                <strong>{one.name}</strong>
                <span>{one.folders.map((folder) => folder.name).join(", ")}</span>
              </button>
            </li>
          ))}
        </ul>
      )}
      {classes && (
        <button type="button" className="primary" onClick={onCreate} disabled={busy}>
          {sorted.length > 0 ? "Neue Klasse" : "Ordner auswählen"}
        </button>
      )}
      <button type="button" className="licences" onClick={onOpenLicences} disabled={busy}>
        Lizenzen
      </button>
    </main>
  );
}
