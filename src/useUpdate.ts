import { Channel } from "@tauri-apps/api/core";
import { useCallback, useEffect, useState } from "react";
import { commands, type NewVersion_Serialize as Found } from "./bindings.ts";
import { ask, explainUpdate } from "./problems.ts";
import { useAction } from "./useAction.ts";

/** Many teachers leave the app open for days. */
const ASK_AGAIN = 12 * 60 * 60 * 1000;

export type NewVersion = ReturnType<typeof useUpdate>;

/** Whether there is a newer version of the app, and the way to it. */
export function useUpdate() {
  const [found, setFound] = useState<Found | null>(null);
  /** How much of it is loaded, in percent. */
  const [done, setDone] = useState<number | null>(null);
  const { busy, problem, setProblem, run, working } = useAction();

  useEffect(() => {
    const look = async () => {
      if (working.current) return;
      // Without the internet there is nothing to say: the teacher has not asked for it.
      const result = await ask(commands.findUpdate(), explainUpdate);
      if ("data" in result && !working.current) setFound(result.data);
    };
    void look();
    const timer = setInterval(() => void look(), ASK_AGAIN);
    return () => clearInterval(timer);
  }, [working]);

  /** When this works, the app starts again and nothing comes back. */
  const install = useCallback(() =>
    run(async () => {
      const result = await ask(commands.installUpdate(new Channel(setDone)), explainUpdate);
      setDone(null);
      return "message" in result ? result.message : null;
    }), [run]);
  const forget = useCallback(() => setProblem(null), [setProblem]);
  return { found, done, isInstalling: busy, problem, install, forget };
}
