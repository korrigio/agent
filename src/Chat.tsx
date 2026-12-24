import type { ChatEntry_Serialize as ChatEntry } from "./bindings.ts";
import { ChatActions } from "./ChatActions.tsx";
import { Conversation, type Talking } from "./Conversation.tsx";
import type { OpenFile } from "./Items.tsx";

/** The open chat below its name. */
export function Chat({ chat, entry, onDeleted, ...conversation }: {
  chat: number;
  /** Nothing until the list of the chats has it. */
  entry?: ChatEntry;
  onDeleted: () => void;
  onOpenFile: OpenFile;
} & Talking) {
  return (
    <>
      {entry && (
        <header className="chat-head">
          <ChatActions chat={entry} onDeleted={onDeleted}>
            <h2>{entry.name}</h2>
          </ChatActions>
        </header>
      )}
      <Conversation chat={chat} {...conversation} />
    </>
  );
}
