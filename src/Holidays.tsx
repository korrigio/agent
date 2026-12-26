import { CalendarOff, MapPin, RotateCw } from "lucide-react";
import {
  commands,
  type FederalState,
  type Holiday_Serialize as Holiday,
  type HolidaysProblem,
} from "./bindings.ts";
import { inWords } from "./days.ts";
import { type Choosable, ListMenu } from "./ListMenu.tsx";
import { ask, explain, explainAi } from "./problems.ts";
import { useAction } from "./useAction.ts";
import type { Loading } from "./useHolidays.ts";

/** In the order of their names. */
export const STATES: Record<FederalState, string> = {
  BW: "Baden-Württemberg",
  BY: "Bayern",
  BE: "Berlin",
  BB: "Brandenburg",
  HB: "Bremen",
  HH: "Hamburg",
  HE: "Hessen",
  MV: "Mecklenburg-Vorpommern",
  NI: "Niedersachsen",
  NW: "Nordrhein-Westfalen",
  RP: "Rheinland-Pfalz",
  SL: "Saarland",
  SN: "Sachsen",
  ST: "Sachsen-Anhalt",
  SH: "Schleswig-Holstein",
  TH: "Thüringen",
};

const PROBLEMS: Record<HolidaysProblem, string> = {
  offline: "Die Ferien lassen sich gerade nicht laden. Dafür braucht die App das Internet.",
  unusable: "Die Ferien lassen sich gerade nicht laden. Versuche es später noch einmal.",
  noData: "Für dieses Bundesland gibt es bei OpenHolidays gerade keine Ferien.",
  calendar: explain({ kind: "calendarUnavailable" }),
};

const NONE: Choosable<FederalState | null> = {
  value: null,
  name: "Keine Ferien",
  icon: CalendarOff,
  isApart: true,
};
const OPTIONS: Choosable<FederalState | null>[] = [
  NONE,
  ...(Object.keys(STATES) as FederalState[]).map((state) => ({
    value: state,
    name: STATES[state],
    icon: MapPin,
  })),
];

export const nameOfHoliday = ({ name, only }: Holiday) =>
  only === null ? name : `${name} (${only})`;

export type HolidaysProps = {
  /** Nothing until the teacher has chosen one. */
  state: FederalState | null;
  /** The settings cannot be read, so nothing can be chosen. */
  isUnreadable: boolean;
  /** Stores the choice. Returns why it was not stored. */
  onChoose: (state: FederalState | null) => Promise<string | null>;
  loading: Loading;
};

/** Whose holidays the calendar shows, where they come from and why there are none. */
export function Holidays(
  { state, isUnreadable, onChoose, loading, loaded = null }: HolidaysProps & {
    /** The day on which those that are shown were loaded, if there are any. */
    loaded?: string | null;
  },
) {
  const { problem: chosenProblem, setProblem, run } = useAction();
  const { isLoading, problem, onRetry } = loading;
  const openSource = () =>
    run(async () => {
      const result = await ask(commands.openPage("openHolidays"), explainAi);
      return "message" in result ? result.message : null;
    });
  if (isUnreadable) {
    return (
      <p>Deine Einstellungen lassen sich nicht lesen. Deshalb fehlen hier gerade die Ferien.</p>
    );
  }
  return (
    <div className="holidays">
      {state === null && (
        <p>
          Wähle dein Bundesland, dann stehen Ferien und Feiertage im Kalender.
        </p>
      )}
      <ListMenu
        label="Bundesland:"
        options={OPTIONS}
        chosen={state}
        none={NONE}
        onChoose={(chosen) => void onChoose(chosen).then(setProblem)}
      />
      {chosenProblem && <p role="alert">{chosenProblem}</p>}
      {isLoading && <p className="late">Die Ferien werden geladen …</p>}
      {problem && !isLoading && (
        <div role="alert">
          <p>
            {PROBLEMS[problem]}
            {loaded && ` Du siehst den Stand vom ${inWords(loaded)}.`}
          </p>
          <div className="actions">
            <button type="button" onClick={onRetry}>
              <RotateCw />Noch einmal versuchen
            </button>
          </div>
        </div>
      )}
      <p>
        <small>
          Ferien und Feiertage:{" "}
          <button type="button" className="link" onClick={openSource}>OpenHolidays</button>, Lizenz
          {" "}
          ODbL 1.0{loaded && `, Stand ${inWords(loaded)}`}. Die App fragt dort nur nach dem
          Bundesland.
        </small>
      </p>
    </div>
  );
}
