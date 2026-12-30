import type { PlannedSequence_Serialize as PlannedSequence } from "./bindings.ts";
import { daysBetween, monthOf, plusDays, plusMonths, shortMonth } from "./days.ts";

/** So many days need the name of a month, also in the smallest window. */
const NAME_DAYS = 18;

/** Where everything is between these two days, in per cent of the width. What goes beyond them ends there. */
export function placesIn({ first, last }: { first: string; last: string }) {
  const all = daysBetween(first, last) + 1;
  /** The beginning of a day. */
  const place = (day: string) => Math.min(Math.max(daysBetween(first, day) / all, 0), 1) * 100;
  const box = (from: string, to: string) => {
    const left = place(from);
    return { left: `${left}%`, width: `${place(plusDays(to, 1)) - left}%` };
  };
  return { place, box };
}

/** The sequences that have lessons, each drawn up to the next one, so that the days between their lessons are no gap. */
export function bandOf(sequences: PlannedSequence[]) {
  const placed = sequences.flatMap(({ first, last, state, details: { title } }, position) =>
    first === null || last === null ? [] : [{ position, state, title, begin: first, last }]
  );
  return placed.map((one, index) => {
    const next = placed[index + 1]?.begin;
    return { ...one, end: next !== undefined && next > one.last ? plusDays(next, -1) : one.last };
  });
}

/** The names of the months above a school year. */
export function Months({ first, last }: { first: string; last: string }) {
  const { place } = placesIn({ first, last });
  const months: string[] = [];
  for (let month = monthOf(first); month <= monthOf(last); month = plusMonths(month, 1)) {
    months.push(month);
  }
  return (
    <div className="months">
      {months.filter((month) => daysBetween(first, `${plusMonths(month, 1)}-01`) >= NAME_DAYS)
        .map((month) => (
          <span key={month} style={{ left: `${place(`${month}-01`)}%` }}>{shortMonth(month)}</span>
        ))}
    </div>
  );
}
