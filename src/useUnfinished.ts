import { createContext, useContext, useId, useInsertionEffect } from "react";

/** What is unfinished on the page of a class: something would be lost if another page took its place. Nothing on other pages. */
export const Unfinished = createContext<Set<string> | null>(null);

/**
 * Says that something waits here for the teacher or is still going on: a form in which they write, a question, an action or why it
 * failed. Each one tells it for itself, as long as it is there. It is an insertion effect because React ends the others as soon as a page is hidden, although what was
 * written there stays and what was begun goes on.
 */
export function useUnfinished(isUnfinished: boolean) {
  const all = useContext(Unfinished);
  const id = useId();
  useInsertionEffect(() => {
    if (!all || !isUnfinished) return;
    all.add(id);
    return () => void all.delete(id);
  }, [all, id, isUnfinished]);
}
