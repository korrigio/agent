import { Channel } from "@tauri-apps/api/core";
import { useCallback, useEffect, useRef, useState } from "react";
import {
  commands,
  type Reading_Serialize as Step,
  type ReadingAloud_Serialize as ReadingAloud,
  type ReadingChange,
  type ReadingProblem,
  type Sentence,
} from "./bindings.ts";
import { ask, explain, explainReading } from "./problems.ts";
import { useDownload } from "./useDownload.ts";

/** An answer, by its chat and its place in it. */
type Answer = { chat: number; item: number };

type Now = Answer & {
  /** The one that can be heard. Nothing until the first one begins. */
  sentence: number | null;
  isPaused: boolean;
};

export type Reading = ReturnType<typeof useReading>;

const DEFAULTS: ReadingAloud = { automatic: false, speed: 100 };

/** Reads answers aloud. There is one loudspeaker, so there is one reading for all chats. */
export function useReading({ settings, onChange }: {
  settings: ReadingAloud | undefined;
  onChange: (changed: (now: ReadingAloud) => ReadingAloud) => void;
}) {
  const voice = useDownload("voice");
  const [now, setNow] = useState<Now | null>(null);
  /** What the teacher wanted to hear before the voice was there. */
  const [wish, setWish] = useState<Answer & { sentences: Sentence[] } | null>(null);
  const [problem, setProblem] = useState<Answer & { text: string } | null>(null);
  /** The speed that was chosen since the app was started. It counts also when it cannot be stored. */
  const [chosen, setChosen] = useState<number | null>(null);
  const speed = chosen ?? (settings ?? DEFAULTS).speed;

  /** Of the reading that runs. What another one still tells does not count. */
  const current = useRef<object | null>(null);
  const wished = useRef(wish);
  const want = useCallback((next: typeof wish) => setWish(wished.current = next), []);
  /** One command after the other, so that none overtakes the one before. `ask` never fails. */
  const commandsBefore = useRef<Promise<unknown>>(Promise.resolve());
  const inOrder = useCallback(<T>(command: () => Promise<T>): Promise<T> => {
    const done = commandsBefore.current.then(command);
    commandsBefore.current = done;
    return done;
  }, []);

  // One that runs belongs to a page that was loaded again.
  useEffect(() => void inOrder(() => ask(commands.stopReading(), explain)), [inOrder]);

  const stop = useCallback(() => {
    want(null);
    if (!current.current) return;
    current.current = null;
    setNow(null);
    void inOrder(() => ask(commands.stopReading(), explain));
  }, [want, inOrder]);

  const begin = (answer: Answer, sentences: Sentence[]) => {
    stop();
    setProblem(null);
    if (sentences.length === 0) {
      setProblem({ ...answer, text: "In dieser Antwort gibt es nichts zum Vorlesen." });
    } else if (voice.state?.isReady) void read(answer, sentences);
    else want({ ...answer, sentences });
  };

  const read = async ({ chat, item }: Answer, sentences: Sentence[]) => {
    const answer = { chat, item };
    const mine = current.current = {};
    setNow({ ...answer, sentence: null, isPaused: false });
    const end = (problem: ReadingProblem | null) => {
      if (current.current !== mine) return;
      current.current = null;
      setNow(null);
      if (problem === "noVoice") {
        want({ ...answer, sentences });
        void voice.look();
      } else if (problem) setProblem({ ...answer, text: explainReading(problem) });
    };
    const steps = new Channel<Step>((step) => {
      if (current.current !== mine) return;
      if (step.kind === "ended") return end(step.content);
      setNow((now) => now && { ...now, sentence: step.content });
    });
    let refusal: ReadingProblem = "failed";
    const result = await inOrder(() =>
      ask(commands.readAloud(sentences, speed, steps), (problem) => {
        refusal = problem;
        return explainReading(problem);
      })
    );
    if ("message" in result) end(refusal);
  };

  const change = (change: ReadingChange) => {
    if (current.current) void inOrder(() => ask(commands.changeReading(change), explain));
  };
  const setPaused = (isPaused: boolean) => {
    setNow((now) => now && { ...now, isPaused });
    change({ kind: isPaused ? "pause" : "goOn" });
  };

  /** Loads the voice, and reads what the teacher still wants to hear then. */
  const load = async () => {
    const isLoaded = await voice.load();
    const wish = wished.current;
    if (isLoaded && wish) {
      want(null);
      void read(wish, wish.sentences);
    }
    return isLoaded;
  };

  return {
    voice: { ...voice, load },
    now,
    /** The offer to load the voice stands in this chat. */
    offeredIn: wish?.chat ?? null,
    closeOffer: () => want(null),
    problem,
    begin,
    stop,
    setPaused,
    nextParagraph: () => change({ kind: "nextParagraph" }),
    speed,
    setSpeed: (speed: number) => {
      setChosen(speed);
      change({ kind: "speed", content: speed });
      onChange((now) => ({ ...now, speed }));
    },
    /** Each answer is read as soon as the agent has finished. */
    isAutomatic: (settings ?? DEFAULTS).automatic && voice.state?.isReady === true,
  };
}
