import { Plus } from "lucide-react";
import { IconButton } from "./IconButton.tsx";
import type { View } from "./tabs.ts";

/** Begins a chat in the open class, or without one. */
export function NewChatButton({ classId, isHere, onGo }: {
  classId: number | null;
  /** A new chat is open there now. */
  isHere: boolean;
  onGo: (view: View) => void;
}) {
  return (
    <IconButton
      icon={Plus}
      name="Neuer Chat"
      aria-current={isHere ? "page" : undefined}
      onClick={() => onGo({ kind: "chat", classId, chat: null })}
    />
  );
}
