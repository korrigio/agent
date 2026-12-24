import { Plug } from "lucide-react";
import { useCallback, useEffect, useState } from "react";
import { Accounts, NAMES, Notice } from "./Accounts.tsx";
import {
  type Accounts_Serialize as AccountsOfTeacher,
  commands,
  type Service,
} from "./bindings.ts";
import { ChatActions } from "./ChatActions.tsx";
import type { ChatPage } from "./ClassPage.tsx";
import { Conversation } from "./Conversation.tsx";
import type { OpenFile } from "./Items.tsx";
import { ask, explainAi } from "./problems.ts";

const SERVICES: Service[] = ["chatGpt", "gemini"];

/** The right side: the AI accounts first, then the conversation. */
export function Chat({ classId, page, onOpenFile = null }: {
  classId: number | null;
  page: ChatPage;
  onOpenFile?: OpenFile;
}) {
  const { chats, chat, drafts, onOpenChat, onDeleted } = page;
  const [accounts, setAccounts] = useState<AccountsOfTeacher | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const [managing, setManaging] = useState(false);
  const [notice, setNotice] = useState<{ service: Service; free: boolean } | null>(null);

  const renew = useCallback(async () => {
    const result = await ask(commands.aiAccounts(), explainAi);
    if ("message" in result) return setProblem(result.message);
    setProblem(null);
    setAccounts(result.data);
  }, []);
  useEffect(() => void renew(), [renew]);

  if (!accounts) {
    return <main className="chat">{problem && <p role="alert">{problem}</p>}</main>;
  }
  if (notice) {
    return (
      <main className="chat">
        <Notice {...notice} onClose={() => setNotice(null)} />
      </main>
    );
  }
  const connected = SERVICES.filter((service) => accounts[service].state === "connected");
  if (managing || connected.length === 0) {
    return (
      <main className="chat">
        <div className="accounts">
          <h2>{connected.length > 0 ? "Deine KI-Zugänge" : "Verbinde eine KI"}</h2>
          {problem && <p role="alert">{problem}</p>}
          <p>Korrigio Agent arbeitet mit ChatGPT oder mit Google Gemini. Ein Zugang reicht.</p>
          <Accounts
            accounts={accounts}
            onChange={renew}
            onConnected={(service, free) => {
              setNotice({ service, free });
              setManaging(false);
            }}
          />
          {connected.length > 0 && (
            <button type="button" onClick={() => setManaging(false)}>
              Zurück zum Chat
            </button>
          )}
        </div>
      </main>
    );
  }
  const entry = chats.find(({ id }) => id === chat);
  return (
    <main className="chat">
      {problem && <p role="alert">{problem}</p>}
      {entry && (
        <header className="chat-head">
          <ChatActions key={entry.id} chat={entry} onDeleted={() => onDeleted(entry.id)}>
            <h2>{entry.name}</h2>
          </ChatActions>
        </header>
      )}
      <Conversation
        key={chat ?? `new in ${classId}`}
        chat={chat}
        classId={classId}
        drafts={drafts}
        connected={connected}
        freeGemini={accounts.gemini.state === "connected" && accounts.gemini.free}
        accountsButton={
          <button type="button" onClick={() => setManaging(true)}>
            <Plug />Verbunden mit {connected.map((service) => NAMES[service]).join(" und ")}
          </button>
        }
        onBegun={onOpenChat}
        onOpenFile={onOpenFile}
      />
    </main>
  );
}
