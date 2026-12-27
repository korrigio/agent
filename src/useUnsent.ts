import { useCallback, useMemo, useState } from "react";

/** What happens to the messages that wait at a place until they are sent. */
export type Unsent = {
  /** Why they could not be sent. */
  problems: ReadonlyMap<string, string>;
  tell: (place: string, problem: string | null) => void;
  /** The places whose message is just on its way. */
  sending: ReadonlySet<string>;
  setSending: (place: string, isSending: boolean) => void;
};

/** Outside the pages, because the teacher can be in another tab when a message comes back, and be here again before that. */
export function useUnsent(): Unsent {
  const [problems, setProblems] = useState<ReadonlyMap<string, string>>(new Map());
  const [sending, setAllSending] = useState<ReadonlySet<string>>(new Set());
  const tell = useCallback((place: string, problem: string | null) =>
    setProblems((known) => {
      if ((known.get(place) ?? null) === problem) return known;
      const next = new Map(known);
      if (problem === null) next.delete(place);
      else next.set(place, problem);
      return next;
    }), []);
  const setSending = useCallback((place: string, isSending: boolean) =>
    setAllSending((known) => {
      const next = new Set(known);
      if (isSending) next.add(place);
      else next.delete(place);
      return next;
    }), []);
  return useMemo(() => ({ problems, tell, sending, setSending }), [
    problems,
    tell,
    sending,
    setSending,
  ]);
}
