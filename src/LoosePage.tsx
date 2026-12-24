import { FolderInput, House, MessageSquarePlus } from "lucide-react";
import { useState } from "react";
import {
  type ChatEntry_Serialize as ChatEntry,
  type Class_Serialize as Class,
  commands,
} from "./bindings.ts";
import { Brand } from "./Brand.tsx";
import { Chat } from "./Chat.tsx";
import { ChatList, OtherChats } from "./ChatList.tsx";
import type { ChatPage } from "./ClassPage.tsx";
import { compare } from "./Files.tsx";
import { ask, explain } from "./problems.ts";
import { useAction } from "./useAction.ts";

/** The chats without a class. The agent reaches no files in them until the teacher chooses a class. */
export function LoosePage({ classes, ...page }: { classes: Class[] } & ChatPage) {
  const { chats, chat, classNames, onOpenChat, onClose } = page;
  const loose = chats.filter((one) => one.class === null);
  const open = loose.find((one) => one.id === chat);
  return (
    <div className="app">
      <aside className="bar">
        <Brand />
        <nav>
          <button type="button" className="plain" onClick={onClose}>
            <House />Startseite
          </button>
        </nav>
        <h1>Ohne Klasse</h1>
        <p>Hier kommt der Agent an keine Dateien und kann keine speichern.</p>
        {open && <Assign key={open.id} chat={open} classes={classes} />}
        <section aria-label="Chats">
          <div className="section-head">
            <h2>Chats</h2>
            <button type="button" onClick={() => onOpenChat(null)}>
              <MessageSquarePlus />Neuer Chat
            </button>
          </div>
          <ChatList
            chats={loose}
            open={chat}
            onOpen={({ id }) => onOpenChat(id)}
            onDeleted={page.onDeleted}
          />
        </section>
        <OtherChats
          chats={chats.filter((one) => one.class !== null)}
          classNames={classNames}
          onOpen={({ id }) => onOpenChat(id)}
        />
      </aside>
      <Chat classId={null} page={page} />
    </div>
  );
}

/** Gives the open chat a class. The list of chats then leads to the page of this class. */
function Assign({ chat, classes }: { chat: ChatEntry; classes: Class[] }) {
  const [choice, setChoice] = useState("");
  const { busy, problem, run } = useAction();
  const works = chat.state === "working";
  if (classes.length === 0) {
    return <p>Braucht er Dateien, dann lege auf der Startseite eine Klasse an.</p>;
  }
  const sorted = [...classes].sort((a, b) => compare(a.name, b.name));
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
          {sorted.map(({ id, name }) => <option key={id} value={id}>{name}</option>)}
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
