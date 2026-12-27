import { type ChatOrigin, type Choice, commands, type Part } from "./bindings.ts";
import type { Talking } from "./Conversation.tsx";
import type { NewMessage } from "./MessageField.tsx";
import { serviceOf } from "./models.ts";
import { ask, explain } from "./problems.ts";
import { useNotice } from "./useNotice.tsx";

/** Begins chats in a class or without one. As long as there is a `notice`, it stands where the chat is begun. */
export function useBegin(
  { place, classId, choice, access, noticed, unsent, prepares = [], origin = null, onBegun }: {
    /** Where the message waits until it is sent. */
    place: string;
    classId: number | null;
    choice: Choice;
    /** The lessons or the exam that the chat prepares. */
    prepares?: Part[];
    /** The chat in another class that it continues. */
    origin?: ChatOrigin | null;
    onBegun: (chat: number) => void;
  } & Pick<Talking, "access" | "noticed" | "unsent">,
) {
  const { mayGoTo, notice } = useNotice(noticed, access.freeGemini);

  /** Says whether the message is on its way. */
  const begin = async ({ text, places, files }: NewMessage) => {
    unsent.tell(place, null);
    if (!await mayGoTo(serviceOf(choice))) return false;
    const background = { prepares, origin };
    const begun = commands.beginChat(classId, choice, text, places, files, background);
    const result = await ask(begun, explain);
    if ("message" in result) {
      unsent.tell(place, result.message);
      return false;
    }
    onBegun(result.data);
    return true;
  };
  return { begin, notice, problem: unsent.problems.get(place) ?? null };
}
