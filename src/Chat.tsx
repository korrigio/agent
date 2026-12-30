import type {
  ChatEntry_Serialize as ChatEntry,
  ClassKind,
  Item_Serialize as Item,
} from "./bindings.ts";
import { ChatActions } from "./ChatActions.tsx";
import { Conversation, type Talking } from "./Conversation.tsx";
import { HandOver, type HandOverProps } from "./HandOver.tsx";
import type { OpenFile } from "./Items.tsx";
import { LessonsOfChat } from "./LessonsOfChat.tsx";
import type { ReadingPosition } from "./readingPosition.ts";
import type { FeedbackOfChat } from "./SuggestedFeedback.tsx";
import type { Reading } from "./useReading.ts";

/** The open chat below its name. */
export function Chat({ chat, entry, kind, handOver, onDeleted, ...conversation }: {
  chat: number;
  reading: Reading;
  /** Nothing until the list of the chats has it. */
  entry?: ChatEntry;
  handOver: HandOverProps;
  onDeleted: () => void;
  place: { item?: number | null };
  positions: Map<number, ReadingPosition>;
  onItems: (chat: number, items: Item[]) => void;
  classId: number | null;
  classNames: ReadonlyMap<number, string>;
  /** What this class is. An area has no lessons to prepare or to hand over. */
  kind: ClassKind;
  onOpenFile: OpenFile;
  feedback: Omit<FeedbackOfChat, "chat">;
} & Talking) {
  return (
    <>
      {entry && (
        <header className="chat-head">
          <ChatActions
            chat={entry}
            more={entry.class !== null && kind === "class" && (
              <>
                <LessonsOfChat chat={chat} />
                <HandOver chat={entry} {...handOver} />
              </>
            )}
            onDeleted={onDeleted}
          >
            <h2>{entry.name}</h2>
          </ChatActions>
        </header>
      )}
      <Conversation chat={chat} kind={kind} {...conversation} />
    </>
  );
}
