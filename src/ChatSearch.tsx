import { useEffect, useState } from "react";
import { type ChatEntry_Serialize as ChatEntry, commands, type FoundChat } from "./bindings.ts";
import { ClassDot } from "./ClassDot.tsx";
import { shortTime } from "./Files.tsx";
import { ask, explain } from "./problems.ts";

/** The teacher is still writing, in milliseconds. */
const PAUSE = 200;
/** The app finds no more chats than this, see `MAX_FOUND` in `src-tauri/src/agent/search.rs`. */
const MOST = 50;

/** Searches all chats. As long as there are words in the field, the results take the place of the lists. */
export function useChatSearch() {
  const [words, setWords] = useState("");
  const [found, setFound] = useState<FoundChat[] | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const wanted = words.trim();

  useEffect(() => {
    if (wanted === "") {
      setFound(null);
      setProblem(null);
      return;
    }
    // An answer to earlier words can come later than the one to these.
    let isNewest = true;
    const timer = setTimeout(async () => {
      const result = await ask(commands.searchChats(wanted), explain);
      if (!isNewest) return;
      setFound("data" in result ? result.data : null);
      setProblem("message" in result ? result.message : null);
    }, PAUSE);
    return () => {
      isNewest = false;
      clearTimeout(timer);
    };
  }, [wanted]);
  return { words, setWords, isSearching: wanted !== "", found, problem };
}

/** The chats with the words, the best and newest first. A click opens the chat at the message. */
export function FoundChats({ found, problem, chats, open, classNames, onOpen }: {
  /** Nothing until the first answer is there. */
  found: FoundChat[] | null;
  problem: string | null;
  chats: ChatEntry[];
  /** The chat that is open. */
  open: number | null;
  classNames: Map<number, string>;
  onOpen: (chat: ChatEntry, item: number | null) => void;
}) {
  if (problem) return <p role="alert">{problem}</p>;
  if (!found) return null;
  const results = found.flatMap(({ chat, message }) => {
    // It can have been deleted since then.
    const entry = chats.find(({ id }) => id === chat);
    if (!entry) return [];
    return [{ entry, message, className: entry.class !== null && classNames.get(entry.class) }];
  });
  return (
    <section aria-label="Gefundene Chats">
      {results.length === 0 && <p role="status">Dazu gibt es keinen Chat.</p>}
      <ul className="found">
        {results.map(({ entry, message, className }) => (
          <li key={entry.id}>
            <button
              type="button"
              className="plain"
              aria-current={entry.id === open ? "page" : undefined}
              onClick={() => onOpen(entry, message?.item ?? null)}
            >
              <strong>{entry.name}</strong>
              {message && (
                <span>
                  {message.before}
                  <mark>{message.word}</mark>
                  {message.after}
                </span>
              )}
              <small>
                {className && (
                  <span>
                    <ClassDot classId={entry.class} />
                    {className}
                  </span>
                )}
                {entry.at !== null && <time>{shortTime(entry.at)}</time>}
              </small>
            </button>
          </li>
        ))}
      </ul>
      {found.length === MOST && (
        <p role="status">Es gibt vielleicht noch mehr. Schreib ein weiteres Wort dazu.</p>
      )}
    </section>
  );
}
