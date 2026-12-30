import type { ClassKind, Place, SuggestedNote } from "./bindings.ts";
import { WORDS } from "./classKind.ts";
import { iconOf, keyOf, titleOf } from "./notePlaces.ts";

/** In the order of the page with the memory. */
const ORDER: Place["kind"][] = ["teacher", "subject", "class", "series"];

/** What the agent would like to remember after a talk, sorted by what it is about. */
export function SuggestedNotes({ notes, kind }: {
  notes: SuggestedNote[];
  /** What the chat belongs to. */
  kind: ClassKind;
}) {
  const sorted = ORDER.flatMap((about) => notes.filter(({ place }) => place.kind === about));
  const places = [...new Map(sorted.map(({ place }) => [keyOf(place), place]))];
  return (
    <section className="suggested-notes" aria-label="Vorschlag für das Gedächtnis">
      <h3>Das möchte ich mir merken</h3>
      {places.map(([key, place]) => {
        const Icon = iconOf(place, kind);
        return (
          <div key={key}>
            <h4>
              <Icon />
              {titleOf(place, WORDS[kind].this, kind)}
            </h4>
            <ul>
              {sorted.filter((note) => keyOf(note.place) === key).map((note, index) => {
                const old = note.replaces.map(({ text }) => `„${text}“`).join(", ");
                return (
                  <li key={index}>
                    {note.text ?? `Nicht mehr: ${old}`}
                    {note.text && old && <small>bisher {old}</small>}
                  </li>
                );
              })}
            </ul>
          </div>
        );
      })}
      <p>
        Gespeichert wird erst, wenn du zustimmst. Stimmt etwas nicht, dann schreib es einfach.
      </p>
    </section>
  );
}
