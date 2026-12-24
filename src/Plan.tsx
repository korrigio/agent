import type { Plan as TidyPlan } from "./bindings.ts";
import { byFolder, nameOf } from "./Files.tsx";

/** How the agent wants to tidy the folders of a class. It can be about several hundred files. */
export function Plan({ plan }: { plan: TidyPlan }) {
  const { moves, copies, newFolders, unsure } = plan;
  // With one linked folder, every path begins with its name, and saying it once is enough.
  const paths = [
    ...moves.flatMap(({ from, to }) => [from, to]),
    ...copies.flatMap(({ path, sameAs }) => [path, sameAs]),
  ];
  const root = `${paths[0]?.split("/")[0]}/`;
  const shared = paths.every((path) => path.startsWith(root)) ? root : "";
  const short = (path: string) => path.slice(shared.length);
  const renamed = moves.filter(({ from, to }) => nameOf(from) !== nameOf(to)).length;
  const moved = moves.filter(({ from, to }) => folderOf(from) !== folderOf(to)).length;
  const summary = [
    moved > 0 && `${files(moved)} in einen anderen Ordner`,
    renamed > 0 && `${files(renamed)} mit neuem Namen`,
    newFolders.length > 0 &&
    (newFolders.length === 1 ? "1 neuer Ordner" : `${newFolders.length} neue Ordner`),
    copies.length > 0 && removed(copies.length),
  ].filter((part) => part !== false);
  return (
    <section className="plan-to-tidy" aria-label="Vorschlag zum Aufräumen">
      <h3>Vorschlag zum Aufräumen</h3>
      <p>{summary.join(" · ")}</p>
      {unsure.length > 0 && (
        <>
          <h4>Hier bin ich unsicher</h4>
          <ul>{unsure.map((text, index) => <li key={index}>{text}</li>)}</ul>
        </>
      )}
      {byFolder(moves, ({ to }) => folderOf(to), ({ to }) => nameOf(to)).map(([folder, group]) => (
        <details key={folder}>
          <summary>
            {short(`${folder}/`).replace(/\/$/, "") || nameOf(folder)}
            {newFolders.includes(folder) && <strong>neu</strong>}
            <span>{files(group.length)}</span>
          </summary>
          <ul>
            {group.map(({ from, to }) => (
              <li key={from}>
                {nameOf(to)}
                <small>bisher {folderOf(from) === folder ? nameOf(from) : short(from)}</small>
              </li>
            ))}
          </ul>
        </details>
      ))}
      {copies.length > 0 && (
        <details>
          <summary>
            Überzählige Kopien <strong>werden entfernt</strong>
            <span>{files(copies.length)}</span>
          </summary>
          <ul>
            {copies.map(({ path, sameAs }) => (
              <li key={path}>
                {short(path)}
                <small>genau gleich wie {short(sameAs)}</small>
              </li>
            ))}
          </ul>
        </details>
      )}
      <p>
        Es ändert sich erst etwas, wenn du zustimmst. Ordner, die dabei leer werden, verschwinden.
        {copies.length > 0 && " Entfernte Kopien kannst du über ihren Verlauf zurückholen."}{" "}
        Danach kannst du alles mit einem Klick rückgängig machen.
      </p>
    </section>
  );
}

const files = (count: number) => (count === 1 ? "1 Datei" : `${count} Dateien`);
const removed = (count: number) =>
  count === 1 ? "1 überzählige Kopie wird entfernt" : `${count} überzählige Kopien werden entfernt`;

/** What was done, as part of a sentence. */
export function carriedOut({ moved, removed }: { moved: number; removed: number }): string {
  const parts = [
    moved > 0 && `${files(moved)} verschoben oder umbenannt`,
    removed > 0 &&
    (removed === 1 ? "1 überzählige Kopie entfernt" : `${removed} überzählige Kopien entfernt`),
  ];
  return parts.filter((part) => part !== false).join(", ");
}

const folderOf = (path: string) => path.slice(0, path.lastIndexOf("/"));
