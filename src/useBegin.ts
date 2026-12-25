import { useState } from "react";
import { type Choice, commands, type Part } from "./bindings.ts";
import type { Talking } from "./Conversation.tsx";
import type { NewMessage } from "./MessageField.tsx";
import { serviceOf } from "./models.ts";
import { ask, explain } from "./problems.ts";
import { useNotice } from "./useNotice.tsx";

/** Begins chats in a class or without one. As long as there is a `notice`, it stands where the chat is begun. */
export function useBegin({ classId, choice, access, noticed, prepares = [], onBegun }: {
  classId: number | null;
  choice: Choice;
  /** The lessons or the exam that the chat prepares. */
  prepares?: Part[];
  onBegun: (chat: number) => void;
} & Pick<Talking, "access" | "noticed">) {
  const [problem, setProblem] = useState<string | null>(null);
  const { mayGoTo, notice } = useNotice(noticed, access.freeGemini);

  /** Says whether the message is on its way. */
  const begin = async ({ text, places, files }: NewMessage) => {
    setProblem(null);
    if (!await mayGoTo(serviceOf(choice))) return false;
    const begun = commands.beginChat(classId, choice, text, places, files, prepares);
    const result = await ask(begun, explain);
    if ("message" in result) {
      setProblem(result.message);
      return false;
    }
    onBegun(result.data);
    return true;
  };
  return { begin, notice, problem, setProblem };
}
