import type { YearPlan_Serialize as YearPlan } from "./bindings.ts";
import { daysBetween, monthOf, plusDays, plusMonths, shortMonth } from "./days.ts";

/** So many days need the name of a month or the number of a sequence, also in the smallest window. */
const NAME_DAYS = 18;
const NUMBER_DAYS = 9;

/** Where a day is in the school year, in per cent of the width. A number for the end means the beginning of the next day. */
const placeIn = ({ first, last }: YearPlan) => {
  const all = daysBetween(first, last) + 1;
  return (day: string) => Math.min(Math.max(daysBetween(first, day) / all, 0), 1) * 100;
};

/**
 * The school year as one band over the whole width: the sequences with their numbers, the holidays as gaps, the exams and today. The
 * list below it says the same in words, so screen readers and the keyboard only get that one.
 */
export function YearBand({ plan, today, onChoose }: {
  plan: YearPlan;
  today: string;
  /** The position of a sequence. */
  onChoose: (position: number) => void;
}) {
  const { first, last, sequences, holidays, exams } = plan;
  const place = placeIn(plan);
  const box = (from: string, to: string) => {
    const left = place(from);
    return { left: `${left}%`, width: `${place(plusDays(to, 1)) - left}%` };
  };
  const placed = sequences.flatMap((one, position) =>
    one.first === null || one.last === null ? [] : [{
      position,
      state: one.state,
      title: one.details.title,
      begin: one.first,
      end: one.last,
    }]
  );
  const shown = placed.map((one, index) => {
    // Up to the next one, so that the days between their lessons are no gap.
    const next = placed[index + 1]?.begin;
    return { ...one, end: next !== undefined && next > one.end ? plusDays(next, -1) : one.end };
  });
  const months: string[] = [];
  for (let month = monthOf(first); month <= monthOf(last); month = plusMonths(month, 1)) {
    months.push(month);
  }
  return (
    <div className="year-band" aria-hidden>
      <div className="months">
        {months.filter((month) => daysBetween(first, `${plusMonths(month, 1)}-01`) >= NAME_DAYS)
          .map((month) => (
            <span key={month} style={{ left: `${place(`${month}-01`)}%` }}>
              {shortMonth(month)}
            </span>
          ))}
      </div>
      <div className="band">
        {shown.map(({ position, state, title, begin, end }) => (
          <button
            type="button"
            tabIndex={-1}
            key={position}
            className={`${state} ${position % 2 === 0 ? "even" : "odd"}`}
            style={box(begin, end)}
            title={title}
            onClick={() => onChoose(position)}
          />
        ))}
        {holidays.filter((one) => one.isSchool && one.first <= last && one.last >= first)
          .map((one) => (
            <span
              key={one.first}
              className="free"
              style={box(one.first, one.last)}
              title={one.name}
            />
          ))}
        {/* Above the holidays, which can lie over the beginning of a sequence. */}
        {shown.filter(({ begin, end }) => daysBetween(begin, end) >= NUMBER_DAYS)
          .map(({ position, state, begin }) => (
            <b key={position} className={state} style={{ left: `${place(begin)}%` }}>
              {position + 1}
            </b>
          ))}
        {first <= today && today <= last && (
          <span className="today" style={{ left: `${place(today)}%` }} />
        )}
      </div>
      <div className="exams">
        {exams.map(({ id, details }) => (
          <span key={id} style={{ left: `${place(details.first)}%` }} title={details.title} />
        ))}
      </div>
    </div>
  );
}
