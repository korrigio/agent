import { FolderInput, MessageSquare, MessageSquarePlus } from "lucide-react";
import { useState } from "react";
import {
  type ChatEntry_Serialize as ChatEntry,
  type Class_Serialize as Class,
  commands,
} from "./bindings.ts";
import { BarLink } from "./Bar.tsx";
import { ChatList } from "./ChatList.tsx";
import type { OpenProps } from "./OpenClass.tsx";
import { ask, explain } from "./problems.ts";
import { useAction } from "./useAction.ts";

/** The chats without a class. The agent reaches no files in them until the teacher chooses a class. */
export function LooseChats({ classes, ...props }: { classes: Class[] } & OpenProps) {
  const { chats, chat, onGo, onOpenChat, onDeleted } = props;
  const loose = chats.filter((one) => one.class === null);
  const open = loose.find((one) => one.id === chat);
  return (
    <div className="open-class">
      <div className="title">
        <MessageSquare />
        <h1>Ohne Klasse</h1>
      </div>
      <p>
        Hier kommt der Agent nur an Dateien, die du im Chat hinzufügst, und kann keine speichern.
      </p>
      {open && <Assign key={open.id} chat={open} classes={classes} />}
      <div className="bar-links">
        <BarLink
          icon={MessageSquarePlus}
          name="Neuer Chat"
          isHere={chat === null}
          onClick={() => onGo({ kind: "chat", classId: null, chat: null })}
        />
      </div>
      {loose.length > 0 && (
        <section aria-label="Chats">
          <h2>Chats</h2>
          <ChatList chats={loose} open={chat} onOpen={onOpenChat} onDeleted={onDeleted} />
        </section>
      )}
    </div>
  );
}

/** Gives the open chat a class. The chat then moves to this class in the bar. */
function Assign({ chat, classes }: { chat: ChatEntry; classes: Class[] }) {
  const [choice, setChoice] = useState("");
  const { busy, problem, run } = useAction();
  const works = chat.state === "working";
  if (classes.length === 0) {
    return <p>Braucht er Dateien? Dann lege mit „Neue Klasse“ eine an.</p>;
  }
  return (
    <form
      className="assign"
      onSubmit={(event) => {
        event.preventDefault();
        void run(async () => {
          const result = await ask(commands.assignChat(chat.id, Number(choice)), explain);
          return "message" in result ? result.message : null;
        });
      }}
    >
      <label>
        Zu welcher Klasse gehört dieser Chat?
        <select value={choice} onChange={(event) => setChoice(event.target.value)}>
          <option value="">Klasse wählen</option>
          {classes.map(({ id, name }) => <option key={id} value={id}>{name}</option>)}
        </select>
      </label>
      <button type="submit" disabled={busy || works || choice === ""}>
        <FolderInput />Zuordnen
      </button>
      {works && <small>Das geht, sobald der Agent fertig ist.</small>}
      {problem && <p role="alert">{problem}</p>}
    </form>
  );
}
