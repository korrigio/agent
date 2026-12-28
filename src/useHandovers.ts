import { useRef, useState } from "react";
import { type AllAttached, forget } from "./Attached.tsx";
import type { AiProblem, ChatOrigin, Taken_Serialize as Taken } from "./bindings.ts";

/** What a new chat in a class begins with, because the teacher took it along from another class or got it from a colleague. */
export type Handover = {
  origin: ChatOrigin;
  /** Why there is no summary. */
  problem: AiProblem | null;
  /** Where its message, its files and its marked places wait. A message that was begun in the class before stays. */
  place: string;
};

/** The teacher can send it as it is. */
const MESSAGE = "Ich möchte das auch in dieser Klasse verwenden. Was würdest du dafür ändern?";
const MESSAGE_OF_COLLEAGUE =
  "Ich habe das von Kollegen bekommen und möchte es in dieser Klasse verwenden. Was würdest du " +
  "dafür ändern?";

/** What was taken along waits here for each class, until it is sent or discarded. */
export function useHandovers({ drafts, attached, onGone }: {
  drafts: Map<string, string>;
  attached: AllAttached;
  /** Nothing will be sent from this place any more. */
  onGone: (place: string) => void;
}) {
  const [all, setAll] = useState<ReadonlyMap<number, Handover>>(new Map());
  const count = useRef(0);
  const latest = useRef(all);
  latest.current = all;
  const set = (classId: number, handover: Handover | null) =>
    setAll((known) => {
      const next = new Map(known);
      if (handover) next.set(classId, handover);
      else next.delete(classId);
      return next;
    });

  const clear = (classId: number) => {
    const old = all.get(classId);
    if (!old) return;
    forget(attached.get(old.place) ?? []);
    attached.delete(old.place);
    drafts.delete(old.place);
    onGone(old.place);
  };

  return {
    all,
    /** Takes the place of what waited for the class before. */
    add: (classId: number, { origin, files, problem }: Taken) => {
      clear(classId);
      // Each one has its own place. What was discarded can still get an answer, and that is not about the next one.
      const place = `taken into ${classId}, ${++count.current}`;
      drafts.set(place, origin.class === null ? MESSAGE_OF_COLLEAGUE : MESSAGE);
      attached.set(place, files);
      set(classId, { origin, problem, place });
    },
    write: (classId: number, summary: string) => {
      const old = all.get(classId);
      if (old) set(classId, { ...old, origin: { ...old.origin, summary } });
    },
    discard: (classId: number) => {
      clear(classId);
      set(classId, null);
    },
    /** This one belongs to a chat now. Says whether it still waited, because it can have been discarded meanwhile. */
    onSent: (classId: number, { place }: Handover) => {
      const isWaiting = latest.current.get(classId)?.place === place;
      if (isWaiting) set(classId, null);
      return isWaiting;
    },
  };
}
