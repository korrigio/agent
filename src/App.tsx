import { useState } from "react";
import { commands, type Folder, type ListedFile } from "./bindings.ts";

const UNREADABLE = "Dieser Ordner lässt sich nicht öffnen. Wähle einen anderen Ordner.";
const FAILED = "Der Ordner konnte nicht geladen werden. Versuche es noch einmal.";

export function App() {
  const [folder, setFolder] = useState<Folder | null>(null);
  const [choosing, setChoosing] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);

  async function chooseFolder() {
    setChoosing(true);
    setProblem(null);
    try {
      const result = await commands.chooseFolder();
      if (result.status === "error") {
        console.error(result.error);
        setProblem(result.error === "unreadable" ? UNREADABLE : FAILED);
      } else if (result.data) {
        setFolder(result.data);
      }
    } catch (error) {
      console.error(error);
      setProblem(FAILED);
    }
    setChoosing(false);
  }

  return (
    <div className="app">
      <aside className="board">
        <h1>{folder?.name ?? "Dein Ordner"}</h1>
        <button type="button" onClick={chooseFolder} disabled={choosing}>
          {folder ? "Anderen Ordner auswählen" : "Ordner auswählen"}
        </button>
        {problem && <p role="alert">{problem}</p>}
        {folder
          ? <FileList folder={folder} />
          : <p>Wähle den Ordner, in dem dein Unterrichtsmaterial liegt.</p>}
      </aside>
      <main className="chat">
        <div className="conversation">
          <h2>Was möchtest du vorbereiten?</h2>
          <p>
            Hier planst du mit dem Agenten deine Stunde: erst das Ziel und die Idee, dann die
            Dateien.
          </p>
        </div>
        <form className="composer">
          <textarea
            aria-label="Nachricht"
            aria-describedby="not-connected"
            placeholder="Nächste Woche beginne ich mit Kapitel 1.8. Was schlägst du vor?"
            rows={3}
            disabled
          />
          <p id="not-connected">
            Schreiben kannst du, sobald eine KI verbunden ist. Das ist in dieser Version noch nicht
            möglich.
          </p>
        </form>
      </main>
    </div>
  );
}

function FileList({ folder }: { folder: Folder }) {
  return (
    <>
      {folder.truncated && (
        <p role="status">Der Ordner ist sehr groß. Du siehst nur einen Teil der Dateien.</p>
      )}
      {folder.unreadable && (
        <p role="status">
          Einige Unterordner oder Dateien lassen sich nicht öffnen und fehlen hier.
        </p>
      )}
      {folder.files.length === 0 && <p>In diesem Ordner sind keine Dateien.</p>}
      <div className="files">
        {bySubfolder(folder.files).map(([subfolder, names]) => (
          <section key={subfolder}>
            {subfolder && <h2>{subfolder}</h2>}
            <ul>
              {names.map((name) => <li key={name}>{name}</li>)}
            </ul>
          </section>
        ))}
      </div>
    </>
  );
}

// "1.10" comes after "1.9", as teachers number their files.
const { compare } = new Intl.Collator("de", { numeric: true });

function bySubfolder(files: ListedFile[]): [string, string[]][] {
  const names = new Map<string, string[]>();
  for (const { folder, name } of files) names.set(folder, [...names.get(folder) ?? [], name]);
  return [...names]
    .sort(([a], [b]) => compare(a, b))
    .map(([folder, names]) => [folder, names.sort(compare)]);
}
