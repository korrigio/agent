import type { YearPlan_Serialize as YearPlan } from "./bindings.ts";
import { daysBetween } from "./days.ts";
import { bandOf, Months, placesIn } from "./yearPlaces.tsx";

/** So many days need the number of a sequence, also in the smallest window. */
const NUMBER_DAYS = 9;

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
  const { place, box } = placesIn(plan);
  const shown = bandOf(sequences);
  return (
    <div className="year-band" aria-hidden>
      <Months first={first} last={last} />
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
