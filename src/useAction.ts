import { useCallback, useRef, useState } from "react";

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
