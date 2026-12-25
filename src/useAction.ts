import { useCallback, useEffect, useRef, useState } from "react";
import type { Problem } from "./bindings.ts";
import { ask, explain } from "./problems.ts";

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
  const working = useRef(false);

  const run = useCallback(async (action: () => Promise<string | null>) => {
    if (working.current) return;
    working.current = true;
    setBusy(true);
    setProblem(await action());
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
    const renewUnlessWorking = () => {
      if (working.current) missed.current = true;
      else void renew();
    };
    renewUnlessWorking();
    globalThis.addEventListener("focus", renewUnlessWorking);
    return () => globalThis.removeEventListener("focus", renewUnlessWorking);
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
