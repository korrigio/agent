import { Channel } from "@tauri-apps/api/core";
import { type RefObject, useCallback, useEffect, useRef, useState } from "react";
import { commands, type Dictation, type SpeechModel as Model } from "./bindings.ts";
import { ask, explain, explainDictation, explainLoading } from "./problems.ts";

/** The message field that can be seen. */
type Field = {
  place: string;
  /** Puts what was said where the teacher writes. */
  insert: (text: string) => void;
  /** Shows how loud it is, in percent. */
  show: (loudness: number) => void;
};

/** What the teacher says for the message of this place. */
type Speaking = {
  place: string;
  /** The microphone is being opened, it is open, or the rest is being written down. */
  phase: "opening" | "recording" | "writing";
  /** When the recording has begun. */
  since: number;
};

export type Speech = ReturnType<typeof useSpeech>;

/**
 * Speaking instead of typing, for all message fields. There is one microphone, and both a recording and the loading of the
 * model go on while the teacher looks at something else.
 */
export function useSpeech(drafts: Map<string, string>) {
  /** Nothing until it is known. */
  const [model, setModel] = useState<Model | null>(null);
  /** How many bytes of the model are there, while it is loaded. */
  const [loaded, setLoaded] = useState<number | null>(null);
  const [loadProblem, setLoadProblem] = useState<string | null>(null);
  const [speaking, setSpeaking] = useState<Speaking | null>(null);
  /** Where the teacher wanted to speak before the model was there. */
  const [offeredIn, setOfferedIn] = useState<string | null>(null);
  /** What did not work, by the place of the message. */
  const [problems, setProblems] = useState<ReadonlyMap<string, string>>(new Map());
  const field = useRef<Field>(null);

  const look = useCallback(async () => {
    const result = await ask(commands.speechModel(), explain);
    if ("data" in result) setModel(result.data);
  }, []);

  useEffect(() => {
    void look();
    // One that runs belongs to a page that was loaded again.
    void ask(commands.discardDictation(), explain);
  }, [look]);

  const setProblem = (place: string, problem: string | null) =>
    setProblems((known) => {
      const next = new Map(known);
      if (problem === null) next.delete(place);
      else next.set(place, problem);
      return next;
    });

  const load = async () => {
    setLoaded(0);
    setLoadProblem(null);
    const result = await ask(commands.loadSpeechModel(new Channel(setLoaded)), explainLoading);
    await look();
    setLoaded(null);
    // Whoever has stopped it learns from there whether that worked.
    if ("message" in result && result.message) setLoadProblem(result.message);
  };

  const change = async (command: ReturnType<typeof commands.removeSpeechModel>) => {
    setLoadProblem(null);
    const result = await ask(command, explain);
    await look();
    if ("message" in result) setLoadProblem(result.message);
  };

  const begin = async (place: string) => {
    if (speaking) return;
    setOfferedIn(null);
    setProblem(place, null);
    setSpeaking({ place, phase: "opening", since: 0 });
    const onStep = (step: Dictation) => {
      const shown = field.current?.place === place ? field.current : null;
      switch (step.kind) {
        case "loudness":
          setSpeaking((now) =>
            now?.phase === "opening" ? { place, phase: "recording", since: Date.now() } : now
          );
          return shown?.show(step.content);
        case "writing":
          return setSpeaking({ place, phase: "writing", since: 0 });
        case "ended": {
          const { text, problem } = step.content;
          setSpeaking(null);
          if (problem) setProblem(place, explainDictation(problem));
          if (text === "") return;
          if (shown) shown.insert(text);
          else drafts.set(place, insertAt(drafts.get(place) ?? "", text).draft);
        }
      }
    };
    const result = await ask(
      commands.beginDictation(new Channel(onStep)),
      (problem) => problem === "noModel" ? "" : explainDictation(problem),
    );
    if (!("message" in result)) return;
    setSpeaking(null);
    if (result.message) return setProblem(place, result.message);
    setOfferedIn(place);
    await look();
  };

  /** The teacher has finished speaking. */
  const end = useCallback(() => void ask(commands.endDictation(), explain), []);

  return {
    model,
    loaded,
    loadProblem,
    speaking,
    offeredIn,
    problems,
    field,
    load,
    stopLoading: () => change(commands.stopLoadingSpeechModel()),
    remove: () => change(commands.removeSpeechModel()),
    closeOffer: () => setOfferedIn(null),
    begin,
    end,
  };
}

/** Lets a message field take part. Leaving it ends its recording, and the text waits there. */
export function useDictation(
  { place, speech, textarea, write }: {
    place: string;
    speech: Speech;
    textarea: RefObject<HTMLTextAreaElement | null>;
    write: (text: string) => void;
  },
) {
  const [loudness, setLoudness] = useState(0);
  const { field, end } = speech;
  const mine = speech.speaking?.place === place ? speech.speaking : null;
  const latest = useRef({ write, isSpeaking: false });
  useEffect(() => {
    latest.current = { write, isSpeaking: mine !== null && mine.phase !== "writing" };
  });

  useEffect(() => {
    const own: Field = {
      place,
      show: setLoudness,
      insert: (text) => {
        const input = textarea.current;
        if (!input) return;
        const { value, selectionStart, selectionEnd } = input;
        const next = insertAt(value, text, selectionStart, selectionEnd);
        latest.current.write(next.draft);
        // Not if the teacher writes something else meanwhile, for example in the search.
        const { activeElement } = document;
        const isFree = activeElement === document.body || input.form?.contains(activeElement);
        requestAnimationFrame(() => {
          if (isFree) input.focus();
          input.setSelectionRange(next.cursor, next.cursor);
        });
      },
    };
    field.current = own;
    return () => {
      if (field.current === own) field.current = null;
      if (latest.current.isSpeaking) end();
    };
  }, [place, field, textarea, end]);

  return {
    speaking: mine,
    loudness,
    begin: () => void speech.begin(place),
    end,
    /** The text of another message is still being written down. */
    isBusy: speech.speaking !== null && mine === null,
    isOffered: speech.offeredIn === place,
    problem: speech.problems.get(place) ?? null,
  };
}

/** Puts a text into another one, instead of what is selected there, and says where the teacher goes on. */
export function insertAt(draft: string, text: string, start = draft.length, end = start) {
  const before = draft.slice(0, start);
  const after = draft.slice(end);
  const lead = before === "" || /\s$/.test(before) ? "" : " ";
  const trail = after === "" || /^[\s.,;:!?]/.test(after) ? "" : " ";
  return {
    draft: before + lead + text + trail + after,
    cursor: before.length + lead.length + text.length,
  };
}
