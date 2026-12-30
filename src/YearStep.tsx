import type { ReactNode } from "react";
import type {
  Balance,
  ChangedSequence_Serialize as ChangedSequence,
  Item_Serialize as Item,
  YearDifference_Serialize as YearDifference,
} from "./bindings.ts";
import { commands } from "./bindings.ts";
import { lessonsInWords, lessonsPerWeek, nameOfYear } from "./days.ts";
import { forClass, Undoable, type UndoWays } from "./EventStep.tsx";
import type { NamesInChat } from "./Items.tsx";

/** What is different about a sequence. Nothing if it stays as it was. */
function changeOf({ before, details, isOver }: ChangedSequence): string | null {
  const parts = [
    before === null && "neu",
    before !== null && before.lessons !== details.lessons && !isOver &&
    `bisher ${lessonsInWords(before.lessons)}`,
    before?.isMoved && "an anderer Stelle",
    before?.hasNewWords && "mit anderen Angaben",
    isOver && "schon fertig",
  ];
  return parts.filter(Boolean).join(", ") || null;
}

/** The sequences of a plan with what is different about them. Nobody needs a mark that says "neu" beside all of them. */
function Sequences({ sequences, isFirst }: { sequences: ChangedSequence[]; isFirst: boolean }) {
  if (sequences.length === 0) return null;
  return (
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
  );
}

const Gone = ({ gone }: Pick<YearDifference, "gone">) =>
  gone.length > 0 && (
    <p>
      Nicht mehr dabei:{" "}
      {gone.map(({ title, lessons }) => `„${title}“ (${lessonsInWords(lessons)})`).join(", ")}
    </p>
  );

/** No sequence was there before. */
const isFirstPlan = ({ sequences, gone }: YearDifference) =>
  gone.length === 0 && sequences.every(({ before }) => before === null);

function Plan({ name, children }: { name: string; children: ReactNode }) {
  return (
    <section className="changed-year" aria-label={name}>
      <h3>{name}</h3>
      {children}
    </section>
  );
}

/** In a chat from before version 1.4: what the agent suggested then. */
export function SuggestedYear({ suggestion }: { suggestion: YearDifference }) {
  const { year, sequences, gone } = suggestion;
  return (
    <Plan name={`Vorschlag für das Schuljahr ${nameOfYear(year)}`}>
      <Sequences sequences={sequences} isFirst={sequences.every(({ before }) => before === null)} />
      <Gone gone={gone} />
    </Plan>
  );
}

function inWords({ coming, needed, isEstimate }: Balance): string {
  const free = coming - needed;
  const count = `${isEstimate ? "Ungefähr " : ""}${lessonsInWords(Math.abs(free))}`;
  if (free < 0) return `${count} ${free === -1 ? "fehlt" : "fehlen"} bis zum Ende des Schuljahres.`;
  return `${count} ${free === 1 ? "bleibt" : "bleiben"} frei für Wiederholung und was ausfällt.`;
}

const UNDO_YEAR: UndoWays = { can: commands.canUndoYear, undo: commands.undoYear };

/** What the agent has changed in the plan of a school year, with a button that takes it back as long as nobody has changed the plan since. */
export function YearStep(
  { change, class: classId, difference, names }:
    & Extract<Item, { kind: "changedYear" }>
    & { names: NamesInChat },
) {
  const { year, sequences, gone, rate, balance } = difference;
  const isFirst = isFirstPlan(difference);
  const shown = isFirst ? sequences : sequences.filter((one) => changeOf(one) !== null);
  return (
    <Plan
      name={`${isFirst ? "Neuer Plan" : "Plan geändert"}${forClass(classId, names)}: Schuljahr ${
        nameOfYear(year)
      }`}
    >
      <Sequences sequences={shown} isFirst={isFirst} />
      <Gone gone={gone} />
      {shown.length < sequences.length && <p>Alles andere bleibt, wie es war.</p>}
      {rate !== null && <p>Gerechnet wird mit {lessonsPerWeek(rate)} Stunden in der Woche.</p>}
      {balance && <p>{inWords(balance)}</p>}
      <p>
        <Undoable change={change} ways={UNDO_YEAR} otherwise="Der Plan ist inzwischen anders.">
          Der Plan steht unter „Mein Schuljahr“.
        </Undoable>
      </p>
    </Plan>
  );
}
