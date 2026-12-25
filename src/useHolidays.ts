import { useCallback, useEffect, useState } from "react";
import { commands, type FederalState, type HolidaysProblem } from "./bindings.ts";

/** How loading the holidays goes. */
export type Loading = {
  isLoading: boolean;
  /** Why the last try gave none. */
  problem: HolidaysProblem | null;
  /** Another number means that there can be other holidays in the calendar. */
  renewed: number;
  onRetry: () => void;
};

/**
 * Lets the app load the holidays of the chosen state: at the start, when the teacher chooses another state, and when they come to
 * the calendar. The app itself knows whether the ones that are there are still good.
 */
export function useHolidays(state: FederalState | null, isShown: boolean): Loading {
  const [isLoading, setIsLoading] = useState(false);
  const [problem, setProblem] = useState<HolidaysProblem | null>(null);
  const [renewed, setRenewed] = useState(0);
  const [tries, setTries] = useState(0);
  const onRetry = useCallback(() => setTries((count) => count + 1), []);

  useEffect(() => {
    setProblem(null);
    setRenewed((count) => count + 1);
    if (state === null) return setIsLoading(false);
    let isOver = false;
    const end = (problem: HolidaysProblem | null) => {
      if (isOver) return;
      setIsLoading(false);
      setProblem(problem);
      setRenewed((count) => count + 1);
    };
    setIsLoading(true);
    commands.renewHolidays(state).then(
      (result) => end(result.status === "ok" ? null : result.error),
      (error) => {
        console.error(error);
        end("calendar");
      },
    );
    return () => {
      isOver = true;
    };
  }, [state, isShown, tries]);

  return { isLoading, problem, renewed, onRetry };
}
