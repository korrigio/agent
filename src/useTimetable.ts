import { useCallback, useEffect, useRef, useState } from "react";
import {
  commands,
  type TimetableProblem,
  type TimetableSource_Serialize as TimetableSource,
} from "./bindings.ts";
import { ask, explain } from "./problems.ts";
import { useLatest } from "./useAction.ts";

/** How often the window asks whether it is time to read the link again. The app decides. In milliseconds. */
const ASK_AGAIN = 10 * 60 * 1000;

/** The timetable from the program of the school. */
export type Timetable = {
  /** Nothing if there is none, or until it is known. */
  source: TimetableSource | null;
  /** The app has said whether there is one. */
  isKnown: boolean;
  /** Why the app cannot say it. */
  sourceProblem: string | null;
  /** Why the link could not be read the last time. The lessons from before are still there. */
  problem: TimetableProblem | "unexpected" | null;
  /** The teacher waits for it. */
  isReading: boolean;
  /** Another number means that there can be other lessons. */
  renewed: number;
  /** Reads the link now. */
  onRead: () => void;
  /** Something else than the lessons themselves was changed: the link, or the classes. */
  onChanged: () => Promise<void>;
};

/** Lets the app read the link: at its start, now and then, and when the teacher comes back to the window. */
export function useTimetable(): Timetable {
  const [source, setSource] = useState<TimetableSource | null>(null);
  const [isKnown, setIsKnown] = useState(false);
  const [sourceProblem, setSourceProblem] = useState<string | null>(null);
  const [problem, setProblem] = useState<Timetable["problem"]>(null);
  const [isReading, setIsReading] = useState(false);
  const [renewed, setRenewed] = useState(0);
  const begin = useLatest();
  /** So that a problem that stays is only logged once. */
  const logged = useRef<string | null>(null);

  const read = useCallback(async (isWanted: boolean) => {
    const isLast = begin();
    const look = async () => {
      const result = await ask(commands.timetableSource(), explain, logged.current);
      if (!isLast()) return;
      const message = "message" in result ? result.message : null;
      setSourceProblem(logged.current = message);
      if ("data" in result) {
        setSource(result.data);
        setIsKnown(true);
      }
      setRenewed((count) => count + 1);
    };
    // What is there is shown before the link is read, which can take half a minute.
    if (!isWanted) await look();
    const problem = await commands.renewTimetable(isWanted).then(
      (result) => result.status === "ok" ? null : result.error,
      (error) => {
        console.error(error);
        return "unexpected" as const;
      },
    );
    if (!isLast()) return;
    setProblem(problem);
    await look();
  }, [begin]);

  useEffect(() => {
    const again = () => void read(false);
    again();
    const timer = setInterval(again, ASK_AGAIN);
    globalThis.addEventListener("focus", again);
    return () => {
      clearInterval(timer);
      globalThis.removeEventListener("focus", again);
    };
  }, [read]);

  const onRead = useCallback(() => {
    setIsReading(true);
    void read(true).finally(() => setIsReading(false));
  }, [read]);
  const onChanged = useCallback(() => read(false), [read]);
  return { source, isKnown, sourceProblem, problem, isReading, renewed, onRead, onChanged };
}
