import { Channel } from "@tauri-apps/api/core";
import { useCallback, useEffect, useState } from "react";
import { commands, type Download as Which, type SpeechDownload } from "./bindings.ts";
import { ask, explain, explainLoading } from "./problems.ts";

export type Download = ReturnType<typeof useDownload>;

/** What the teacher loads once to speak or to listen. The loading goes on while they look at something else. */
export function useDownload(which: Which) {
  /** Nothing until it is known. */
  const [state, setState] = useState<SpeechDownload | null>(null);
  /** How many bytes are there, while it is loaded. */
  const [loaded, setLoaded] = useState<number | null>(null);
  const [problem, setProblem] = useState<string | null>(null);

  const look = useCallback(async () => {
    const result = await ask(commands.speechDownload(which), explain);
    if ("data" in result) setState(result.data);
  }, [which]);
  useEffect(() => void look(), [look]);

  /** Says whether it is there now. */
  const load = async () => {
    setLoaded(0);
    setProblem(null);
    const loading = commands.loadSpeechDownload(which, new Channel(setLoaded));
    const result = await ask(loading, explainLoading);
    await look();
    setLoaded(null);
    // Whoever has stopped it learns from there whether that worked.
    if ("message" in result && result.message) setProblem(result.message);
    return "data" in result;
  };

  const change = async (command: ReturnType<typeof commands.removeSpeechDownload>) => {
    setProblem(null);
    const result = await ask(command, explain);
    await look();
    if ("message" in result) setProblem(result.message);
  };

  return {
    state,
    loaded,
    problem,
    look,
    load,
    stopLoading: () => change(commands.stopLoadingSpeechDownload(which)),
    remove: () => change(commands.removeSpeechDownload(which)),
  };
}
