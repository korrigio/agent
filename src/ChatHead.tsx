import { useState } from "react";
import { type ChatEntry_Serialize as ChatEntry, commands } from "./bindings.ts";
import { ask, explain } from "./problems.ts";
import { useAction } from "./useAction.ts";

/** The app cuts off a longer name, see `MAX_NAME` in `src-tauri/src/agent/store.rs`. */
const MAX_NAME = 60;

/** The name of the open chat, and what can be done with the whole chat. */
export function ChatHead({ chat, onDeleted }: { chat: ChatEntry; onDeleted: () => void }) {
  /** The new name while the teacher writes it. */
  const [draft, setDraft] = useState<string | null>(null);
  const [deleting, setDeleting] = useState(false);
  const { busy, problem, run } = useAction();
  const works = chat.state === "working";

  const rename = (name: string) =>
    run(async () => {
      const result = await ask(commands.renameChat(chat.id, name), explain);
      if ("message" in result) return result.message;
      setDraft(null);
      return null;
    });

  const remove = () =>
    run(async () => {
      const result = await ask(commands.deleteChat(chat.id), explain);
      if ("message" in result) return result.message;
      onDeleted();
      return null;
    });

  return (
    <header className="chat-head">
      {draft === null
        ? (
          <>
            <h2>{chat.name}</h2>
            <button type="button" onClick={() => setDraft(chat.name)}>Umbenennen</button>
            <button
              type="button"
              onClick={() => setDeleting(true)}
              disabled={works || deleting}
              title={works ? "Halte den Agenten zuerst an." : undefined}
            >
              Löschen
            </button>
          </>
        )
        : (
          <form
            onSubmit={(event) => {
              event.preventDefault();
              void rename(draft);
            }}
          >
            <input
              aria-label="Name des Chats"
              value={draft}
              maxLength={MAX_NAME}
              autoFocus
              onFocus={(event) => event.target.select()}
              onChange={(event) => setDraft(event.target.value)}
            />
            <button type="submit" className="primary" disabled={busy || draft.trim() === ""}>
              Name speichern
            </button>
            <button type="button" onClick={() => setDraft(null)}>Abbrechen</button>
          </form>
        )}
      {problem && <p role="alert">{problem}</p>}
      {deleting && (
        <div role="alert">
          <p>
            Der Chat verschwindet für immer, auch was der Agent darin noch nicht gespeichert hat.
            Die Dateien in deinen Ordnern bleiben.
          </p>
          <div className="actions">
            <button type="button" onClick={remove} disabled={busy || works}>Chat löschen</button>
            <button type="button" onClick={() => setDeleting(false)}>Behalten</button>
          </div>
        </div>
      )}
    </header>
  );
}
