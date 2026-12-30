import { FolderInput, MessageSquare } from "lucide-react";
import { useState } from "react";
import {
  type ChatEntry_Serialize as ChatEntry,
  type Class_Serialize as Class,
  commands,
} from "./bindings.ts";
import { ChatList } from "./ChatList.tsx";
import { ofKind } from "./classKind.ts";
import { ClassMenu, labelsOf } from "./ClassMenu.tsx";
import { NewChatButton } from "./NewChatButton.tsx";
import type { OpenProps } from "./OpenClass.tsx";
import { ask, explain } from "./problems.ts";
import { useAction } from "./useAction.ts";

/** The chats without a class. The agent reaches no files in them until the teacher chooses a class. */
export function LooseChats({ classes, ...props }: { classes: Class[] } & OpenProps) {
  const { chats, chat, inTabs, onGo, onOpenChat, onDeleted } = props;
  const loose = chats.filter((one) => one.class === null);
  const open = loose.find((one) => one.id === chat);
  return (
    <div className="open-class">
      <div className="title">
        <MessageSquare />
        <h1>Ohne Klasse</h1>
        <NewChatButton classId={null} isHere={chat === null} onGo={onGo} />
      </div>
      <p>
        Hier kümmert sich der Agent um Termine, Schuljahrespläne und was zu erledigen ist, für alle
        Klassen und Bereiche. An Dateien kommt er nur, wenn du sie im Chat hinzufügst, und er kann
        keine speichern.
      </p>
      {open && <Assign key={open.id} chat={open} classes={classes} />}
      {loose.length > 0 && (
        <section aria-label="Chats">
          <ChatList
            chats={loose}
            open={chat}
            inTabs={inTabs}
            onOpen={onOpenChat}
            onDeleted={onDeleted}
          />
        </section>
      )}
    </div>
  );
}

/** Gives the open chat a class or an area. The chat then moves there in the bar. */
function Assign({ chat, classes }: { chat: ChatEntry; classes: Class[] }) {
  const [chosen, setChosen] = useState<number | null>(null);
  /** The class can be gone by now. */
  const choice = classes.some(({ id }) => id === chosen) ? chosen : null;
  const { busy, problem, run } = useAction();
  const works = chat.state === "working";
  const question = ofKind("area", classes).length > 0
    ? "Zu welcher Klasse oder welchem Bereich gehört dieser Chat?"
    : "Zu welcher Klasse gehört dieser Chat?";
  if (classes.length === 0) {
    return (
      <p>
        Braucht er Dateien? Dann lege mit „Neue Klasse“ oder „Neuer Bereich“ einen Ort dafür an.
      </p>
    );
  }
  return (
    <form
      className="assign"
      onSubmit={(event) => {
        event.preventDefault();
        if (choice === null) return;
        void run(async () => {
          const result = await ask(commands.assignChat(chat.id, choice), explain);
          return "message" in result ? result.message : null;
        });
      }}
    >
      <p>{question}</p>
      <ClassMenu
        label={question}
        classes={classes}
        classId={choice}
        none={labelsOf(classes).choose}
        onChoose={setChosen}
      />
      <button type="submit" disabled={busy || works || choice === null}>
        <FolderInput />Zuordnen
      </button>
      {works && <small>Das geht, sobald der Agent fertig ist.</small>}
      {problem && <p role="alert">{problem}</p>}
    </form>
  );
}
