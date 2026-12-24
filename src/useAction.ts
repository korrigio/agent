import { useCallback, useEffect, useRef, useState } from "react";
import type { Problem } from "./bindings.ts";
import { ask, explain } from "./problems.ts";

type Change = Promise<{ status: "ok"; data: null } | { status: "error"; error: Problem }>;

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
  useEffect(() => {
    const renewUnlessWorking = () => {
      if (!working.current) void renew();
    };
    renewUnlessWorking();
    globalThis.addEventListener("focus", renewUnlessWorking);
    return () => globalThis.removeEventListener("focus", renewUnlessWorking);
  }, [renew, working, news]);

  return changeAnd(run, renew);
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
