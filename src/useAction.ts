import { useCallback, useEffect, useRef, useState } from "react";
import type { Problem } from "./bindings.ts";
import { ask, explain } from "./problems.ts";
import { useUnfinished } from "./useUnfinished.ts";

type Change = Promise<{ status: "ok"; data: null } | { status: "error"; error: Problem }>;

/**
 * For questions whose answers can overtake each other, for example when the teacher goes on to another week. Each question gets a
 * function that says whether it is still the last one.
 */
export function useLatest() {
  const last = useRef(0);
  return useCallback(() => {
    const own = ++last.current;
    return () => own === last.current;
  }, []);
}

/** Runs what the teacher clicked, one thing at a time. An action returns why it had no effect, or nothing. */
export function useAction() {
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  /** How many actions have ended, and how many of them the teacher could see end. On a page that is hidden this effect waits. */
  const [ended, setEnded] = useState(0);
  const [seen, setSeen] = useState(0);
  useEffect(() => setSeen(ended), [ended]);
  useUnfinished(busy || (problem !== null && ended !== seen));
  const working = useRef(false);

  const run = useCallback(async (action: () => Promise<string | null>) => {
    if (working.current) return;
    working.current = true;
    setBusy(true);
    setProblem(await action());
    setEnded((count) => count + 1);
    working.current = false;
    setBusy(false);
  }, []);
  return { busy, problem, setProblem, run, working };
}

/**
 * For something that others change too: reads it again when the teacher comes back to the window, whenever there is news,
 * and after everything that the teacher changes here.
 */
export function useChanges(
  { run, working }: ReturnType<typeof useAction>,
  renew: () => Promise<void>,
  news: unknown,
) {
  const latest = useRef(renew);
  /** There was something to read again while a change was being made. */
  const missed = useRef(false);
  useEffect(() => {
    latest.current = renew;
    const renewNowOrLater = () => {
      if (working.current) missed.current = true;
      else void renew();
    };
    renewNowOrLater();
    globalThis.addEventListener("focus", renewNowOrLater);
    return () => globalThis.removeEventListener("focus", renewNowOrLater);
  }, [renew, working, news]);

  // The teacher can go on, for example to another week, while something is being changed.
  return changeAnd(run, async () => {
    do {
      missed.current = false;
      await latest.current();
    } while (missed.current);
  });
}

/** Changes something and shows what it is like then. `onDone` only follows when it worked. */
export const changeAnd =
  (run: ReturnType<typeof useAction>["run"], renew: () => Promise<void>) =>
  (command: () => Change, onDone = () => {}) =>
    run(async () => {
      const result = await ask(command(), explain);
      await renew();
      if ("message" in result) return result.message;
      onDone();
      return null;
    });

type Question<T> = () => Promise<{ status: "ok"; data: T } | { status: "error"; error: Problem }>;

/**
 * Something that is read again and again. The last answer stays when a later question fails, together with the reason, and a
 * reason that stays is only logged once. Without a question there is nothing. `question` has to stay the same as long as it
 * asks for the same.
 */
export function useReading<T>(question: Question<T> | null) {
  const [answer, setAnswer] = useState<T | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const logged = useRef<string | null>(null);
  const begin = useLatest();
  const renew = useCallback(async () => {
    if (!question) return;
    const isLast = begin();
    const result = await ask(question(), explain, logged.current);
    if (!isLast()) return;
    const message = "message" in result ? result.message : null;
    setProblem(logged.current = message);
    if ("data" in result) setAnswer(result.data);
  }, [question, begin]);
  return { answer, problem, renew };
}
