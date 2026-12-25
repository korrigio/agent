import { CalendarCheck } from "lucide-react";
import { useCallback, useState } from "react";
import { commands, type Preparation_Serialize as Preparation } from "./bindings.ts";
import { whenOf } from "./days.ts";
import { Dialog, Wrong } from "./Dialog.tsx";
import { IconButton } from "./IconButton.tsx";
import { ask, explain } from "./problems.ts";
import { keyOf } from "./Upcoming.tsx";
import { useAction, useChanges, useLatest } from "./useAction.ts";

/** Opens the list of what a chat with a class can prepare. */
export function LessonsOfChat({ chat }: { chat: number }) {
  const [isOpen, setIsOpen] = useState(false);
  return (
    <>
      <IconButton
        icon={CalendarCheck}
        name="Stunden zuordnen"
        aria-expanded={isOpen}
        onClick={() => setIsOpen(true)}
      />
      {isOpen && <Lessons chat={chat} onClose={() => setIsOpen(false)} />}
    </>
  );
}

/** The next lessons and exams of the class. A tick is stored at once. */
function Lessons({ chat, onClose }: { chat: number; onClose: () => void }) {
  const [known, setKnown] = useState<Preparation[] | null>(null);
  const [listProblem, setListProblem] = useState<string | null>(null);
  const action = useAction();
  const { busy, problem } = action;
  const begin = useLatest();
  const renew = useCallback(async () => {
    const isLast = begin();
    const result = await ask(commands.readOccasions(chat), explain);
    if (!isLast()) return;
    if ("message" in result) return setListProblem(result.message);
    setListProblem(null);
    setKnown(result.data);
  }, [chat, begin]);
  const change = useChanges(action, renew, null);
  return (
    <Dialog title="Was bereitet dieser Chat vor?" onClose={onClose}>
      <div className="lessons-of-chat">
        <p>
          Der Agent weiß dann, um welche Stunde es geht, und die Startseite zeigt sie mit diesem
          Chat und seinen Dateien.
        </p>
        <Wrong message={problem ?? listProblem} />
        {known?.length === 0 && (
          <p className="hint">Im Kalender steht keine Stunde und keine Prüfung dieser Klasse.</p>
        )}
        <ul>
          {known?.map(({ occasion, chats }) => (
            <li key={keyOf(occasion)}>
              <label>
                <input
                  type="checkbox"
                  checked={chats.includes(chat)}
                  disabled={busy}
                  onChange={({ target }) => {
                    const { checked } = target;
                    void change(() => commands.setPrepares(chat, occasion.parts, checked));
                  }}
                />
                <span>
                  {whenOf(occasion)}
                  {occasion.title !== null && <small>Prüfung: {occasion.title}</small>}
                  {occasion.state === "cancelled" && <small>fällt aus</small>}
                </span>
              </label>
            </li>
          ))}
        </ul>
        <div className="actions">
          <button type="button" className="primary" onClick={onClose}>Schließen</button>
        </div>
      </div>
    </Dialog>
  );
}
