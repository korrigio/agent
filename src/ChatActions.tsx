import { Check, Pencil, Trash2 } from "lucide-react";
import { type ReactNode, useRef, useState } from "react";
import { type ChatEntry_Serialize as ChatEntry, commands } from "./bindings.ts";
import { IconButton } from "./IconButton.tsx";
import { ask, explain } from "./problems.ts";
import { useAction } from "./useAction.ts";

/** The app cuts off a longer name, see `MAX_NAME` in `src-tauri/src/agent/store.rs`. */
const MAX_NAME = 60;

/** What can be done with a whole chat, beside its name in a list or above the open chat. */
export function ChatActions({ chat, children, more, onDeleted }: {
  chat: ChatEntry;
  /** The name of the chat. While the teacher writes another one, the field takes its place. */
  children: ReactNode;
  /** Another button beside the others. */
  more?: ReactNode;
  onDeleted: () => void;
}) {
  /** The new name while the teacher writes it. */
  const [draft, setDraft] = useState<string | null>(null);
  /** The field was closed, so the keyboard goes back to where it came from. */
  const [wasRenaming, setWasRenaming] = useState(false);
  const [deleting, setDeleting] = useState(false);
  const trash = useRef<HTMLButtonElement>(null);
  const { busy, problem, setProblem, run } = useAction();
  const works = chat.state === "working";

  const stopRenaming = () => {
    setDraft(null);
    setWasRenaming(true);
    setProblem(null);
  };
  const keep = () => {
    setDeleting(false);
    setProblem(null);
    trash.current?.focus();
  };

  const rename = (name: string) =>
    run(async () => {
      const result = await ask(commands.renameChat(chat.id, name), explain);
      if ("message" in result) return result.message;
      stopRenaming();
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
    <>
      {draft === null
        ? (
          <div className="managed">
            {children}
            <div className="chat-actions">
              {more}
              <IconButton
                icon={Pencil}
                name="Umbenennen"
                label={`Umbenennen: ${chat.name}`}
                autoFocus={wasRenaming}
                onClick={() => {
                  setDeleting(false);
                  setProblem(null);
                  setDraft(chat.name);
                }}
              />
              <IconButton
                ref={trash}
                icon={Trash2}
                name="Löschen"
                label={`Löschen: ${chat.name}`}
                aria-expanded={deleting}
                unavailable={works ? "Halte den Agenten zuerst an." : undefined}
                onClick={() => setDeleting(true)}
              />
            </div>
          </div>
        )
        : (
          <form
            className="rename"
            onSubmit={(event) => {
              event.preventDefault();
              void rename(draft);
            }}
            onKeyDown={(event) => event.key === "Escape" && stopRenaming()}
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
              <Check />Name speichern
            </button>
            <button type="button" onClick={stopRenaming}>Abbrechen</button>
          </form>
        )}
      {problem && <p role="alert">{problem}</p>}
      {deleting && (
        <div role="alert">
          <p>
            Der Chat verschwindet für immer, auch hinzugefügte Dateien und was der Agent darin noch
            nicht gespeichert hat. Die Dateien in deinen Ordnern bleiben.
          </p>
          <div className="actions">
            <button type="button" className="danger" onClick={remove} disabled={busy || works}>
              <Trash2 />Chat löschen
            </button>
            {/* Being focused, it also scrolls the question into view. */}
            <button type="button" onClick={keep} autoFocus>Behalten</button>
          </div>
        </div>
      )}
    </>
  );
}
