import { Brain, FolderPlus, MessageSquarePlus, Scale, Users } from "lucide-react";
import type { ChatEntry_Serialize as ChatEntry, Class_Serialize as Class } from "./bindings.ts";
import { Brand } from "./Brand.tsx";
import { ChatList } from "./ChatList.tsx";
import { compare } from "./Files.tsx";

/** All classes with their chats. The first thing the teacher sees. */
export function Overview(
  { classes, chats, problem, chatsProblem, busy, ...actions }: {
    /** Nothing until they are loaded. */
    classes: Class[] | null;
    chats: ChatEntry[] | null;
    problem: string | null;
    /** Why the chats are missing. */
    chatsProblem: string | null;
    busy: boolean;
    /** Nothing opens a chat without a class. */
    onOpen: (classId: number | null) => void;
    onOpenChat: (chat: ChatEntry) => void;
    onCreate: () => void;
    onOpenNotes: () => void;
    onOpenLicences: () => void;
  },
) {
  const { onOpen, onOpenChat, onCreate, onOpenNotes, onOpenLicences } = actions;
  const sorted = [...classes ?? []].sort((a, b) => compare(a.name, b.name));
  const chatsOf = (classId: number | null) =>
    (chats ?? []).filter((chat) => chat.class === classId);
  const loose = chatsOf(null);
  const isFirst = classes?.length === 0;
  return (
    <main className="overview">
      <Brand />
      {classes && <h1>{isFirst ? "Deine erste Klasse" : "Deine Klassen"}</h1>}
      {problem && <p role="alert">{problem}</p>}
      {chatsProblem && <p role="alert">Deine Chats fehlen hier. {chatsProblem}</p>}
      {isFirst && (
        <p>
          Wähle den Ordner, in dem dein Material für diese Klasse liegt. Du hast noch keinen? Dann
          lege gleich im nächsten Fenster einen neuen an. Der Agent arbeitet nur in diesem Ordner.
        </p>
      )}
      {sorted.length > 0 && (
        <ul className="classes">
          {sorted.map((one) => (
            <li key={one.id}>
              <button
                type="button"
                className="plain class"
                onClick={() => onOpen(one.id)}
                disabled={busy}
              >
                <Users />
                <strong>{one.name}</strong>
                <span>{one.folders.map((folder) => folder.name).join(", ")}</span>
              </button>
              <ChatList chats={chatsOf(one.id)} onOpen={onOpenChat} />
            </li>
          ))}
        </ul>
      )}
      {classes && (
        <button type="button" className="primary" onClick={onCreate} disabled={busy}>
          <FolderPlus />
          {isFirst ? "Ordner auswählen" : "Neue Klasse"}
        </button>
      )}
      {classes && !chatsProblem && (
        <section className="loose" aria-label="Chats ohne Klasse">
          {loose.length > 0 && <h2>Ohne Klasse</h2>}
          <ChatList chats={loose} onOpen={onOpenChat} />
          <button type="button" onClick={() => onOpen(null)} disabled={busy}>
            <MessageSquarePlus />Neuer Chat ohne Klasse
          </button>
        </section>
      )}
      {classes && !chatsProblem && (
        <section className="loose" aria-label="Gedächtnis">
          <h2>Gedächtnis</h2>
          <p>Was sich der Agent über dich, deine Fächer und deine Klassen merkt.</p>
          <button type="button" onClick={onOpenNotes} disabled={busy}>
            <Brain />Ansehen und ändern
          </button>
        </section>
      )}
      <button type="button" className="plain licences" onClick={onOpenLicences} disabled={busy}>
        <Scale />Lizenzen
      </button>
    </main>
  );
}
