import type {
  SuggestedSequence_Serialize as SuggestedSequence,
  YearSuggestion_Serialize as YearSuggestion,
} from "./bindings.ts";
import { lessonsInWords, nameOfYear } from "./days.ts";

/** What would be different about a sequence. Nothing if it stays as it is. */
function changeOf({ before, details, isOver }: SuggestedSequence): string | null {
  const parts = [
    before === null && "neu",
    before !== null && before.lessons !== details.lessons && !isOver &&
    `bisher ${lessonsInWords(before.lessons)}`,
    before?.isMoved && "an anderer Stelle",
    isOver && "schon fertig",
  ];
  return parts.filter(Boolean).join(", ") || null;
}

/** The plan for a school year that the agent suggests, with what would be different from the present one. */
export function SuggestedYear({ suggestion }: { suggestion: YearSuggestion }) {
  const { year, replaces, sequences, gone, free, isEstimate } = suggestion;
  /** When no sequence was there before, "neu" would stand beside all of them. */
  const isFirst = replaces === null || sequences.every(({ before }) => before === null);
  return (
    <section className="suggested-year" aria-label="Vorschlag für das Schuljahr">
      <h3>
        {replaces === null ? "Vorschlag" : "Neuer Vorschlag"} für das Schuljahr {nameOfYear(year)}
      </h3>
      <ol>
        {sequences.map((one, index) => {
          const { title, lessons, section, note } = one.details;
          const change = isFirst ? one.isOver && "schon fertig" : changeOf(one);
          return (
            <li key={index}>
              <span>
                <strong>{title}</strong>
                {(section || note) && <small>{[section, note].filter(Boolean).join(" · ")}</small>}
              </span>
              <span className="amount">
                {lessonsInWords(lessons)}
                {change && <small>{change}</small>}
              </span>
            </li>
          );
        })}
      </ol>
      {gone.length > 0 && (
        <p>
          Nicht mehr dabei:{" "}
          {gone.map(({ title, lessons }) => `„${title}“ (${lessonsInWords(lessons)})`).join(", ")}
        </p>
      )}
      <p>
        {isEstimate ? "Ungefähr " : ""}
        {lessonsInWords(free)} {free === 1 ? "bleibt" : "bleiben"}{" "}
        frei für Wiederholung und was ausfällt. Gespeichert wird erst, wenn du zustimmst. Soll etwas
        anders sein, dann schreib es einfach.
      </p>
    </section>
  );
}
