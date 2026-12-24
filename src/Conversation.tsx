import { Channel } from "@tauri-apps/api/core";
import { LoaderCircle, Play, SendHorizontal, Square } from "lucide-react";
import { type KeyboardEvent, type ReactNode, useEffect, useRef, useState } from "react";
import { NAMES, USAGE } from "./Accounts.tsx";
import {
  commands,
  type Conversation_Serialize as Talk,
  type Progress_Serialize as Progress,
  type Service,
  type Waiting,
} from "./bindings.ts";
import { Items, Markdown, type OpenFile } from "./Items.tsx";
import { ask, explain, explainAi, explainPause } from "./problems.ts";

/** The chat after the next thing that happened in it. */
function after(talk: Talk | null, step: Progress): Talk | null {
  if (step.kind === "now") return step.value;
  if (!talk) return null;
  const live = talk.live ?? { text: "", waiting: null };
  switch (step.kind) {
    case "text":
      return { ...talk, live: { text: live.text + step.value, waiting: null } };
    case "textLost":
      return { ...talk, live: { text: "", waiting: null } };
    case "waiting":
      return { ...talk, live: { ...live, waiting: step.value } };
    case "item":
      return { ...talk, items: [...talk.items, step.value], live: { text: "", waiting: null } };
  }
}

const WAITING: Record<Waiting, string> = {
  service: "Der KI-Dienst antwortet gerade nicht. Der Agent versucht es gleich noch einmal.",
  turn:
    "Ein anderer Chat rechnet gerade. Der Agent macht hier weiter, sobald dein Computer genug " +
    "Speicher frei hat.",
};

/** The plan or account that a chat uses, as part of a sentence. */
const PLANS: Record<Service | "free", string> = {
  chatGpt: "dein ChatGPT-Abo",
  gemini: "dein Google-Konto mit Abrechnung",
  free: "deinen kostenlosen Zugang bei Google",
};

/** Nearer to the end than this, the text scrolls along. */
const NEAR_END = 80;

/** One chat, or an empty one that begins with the first message. The agent works on when the teacher leaves it. */
export function Conversation(
  { chat, classId, connected, freeGemini, accountsButton, drafts, onBegun, onOpenFile }: {
    /** Nothing as long as it has not begun. */
    chat: number | null;
    /** The class in which it begins. */
    classId: number | null;
    /** The services that can be used, at least one. */
    connected: Service[];
    /** Gemini is used with Google's free plan. */
    freeGemini: boolean;
    accountsButton: ReactNode;
    /** Messages that were not sent yet, by chat. */
    drafts: Map<string, string>;
    onBegun: (chat: number) => void;
    onOpenFile: OpenFile;
  },
) {
  const [talk, setTalk] = useState<Talk | null>(null);
  const place = chat === null ? `new in ${classId}` : `${chat}`;
  const [draft, setDraft] = useState(drafts.get(place) ?? "");
  const [choice, setChoice] = useState<Service | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  /** The message is on its way. */
  const [sending, setSending] = useState(false);
  const list = useRef<HTMLDivElement>(null);
  const atEnd = useRef(true);

  useEffect(() => {
    if (chat === null) return;
    let isShown = true;
    const progress = new Channel<Progress>((step) => {
      if (!isShown) return;
      setTalk((talk) => after(talk, step));
      // The teacher sees how the work ended, so it is not new in the list.
      if (step.kind === "now" && !step.value.live) void ask(commands.seeChat(chat), explain);
    });
    void ask(commands.openChat(chat, progress), explain).then((result) => {
      if (isShown && "message" in result) setProblem(result.message);
    });
    return () => {
      isShown = false;
    };
  }, [chat]);

  useEffect(() => {
    if (atEnd.current && list.current) list.current.scrollTop = list.current.scrollHeight;
  }, [talk]);

  const service = talk?.service ?? (choice && connected.includes(choice) ? choice : connected[0]);
  const items = talk?.items ?? [];
  const lost = !connected.includes(service);
  const live = talk?.live;
  const canWrite = (chat === null || talk !== null) && !lost;

  const write = (text: string) => {
    setDraft(text);
    drafts.set(place, text);
  };

  const send = async () => {
    const text = draft.trim();
    if (!text || live || sending || !canWrite) return;
    setSending(true);
    setProblem(null);
    atEnd.current = true;
    const result = chat === null
      ? await ask(commands.beginChat(classId, service, text), explain)
      : await ask(commands.sendMessage(chat, text), explain);
    setSending(false);
    if ("message" in result) return setProblem(result.message);
    write("");
    if (result.data !== null) onBegun(result.data);
  };

  /** Does something with a chat that has begun. */
  const command = async (answer: ReturnType<typeof commands.continueChat>) => {
    const result = await ask(answer, explain);
    setProblem("message" in result ? result.message : null);
  };

  const sendWithEnter = (event: KeyboardEvent) => {
    // While an accent or a sign is still being put together, Enter only confirms it.
    if (event.key !== "Enter" || event.shiftKey || event.nativeEvent.isComposing) return;
    event.preventDefault();
    void send();
  };

  const openInBrowser = async (answer: ReturnType<typeof commands.openLink>) => {
    const result = await ask(answer, explainAi);
    setProblem("message" in result ? result.message : null);
  };
  const openLink = (address: string) => openInBrowser(commands.openLink(address));
  const usageLink = (
    <button
      type="button"
      className="link"
      onClick={() => openInBrowser(commands.openPage(USAGE[service]))}
    >
      Verbrauch ansehen
    </button>
  );

  return (
    <>
      <div
        className={items.length > 0 ? "conversation" : "conversation empty"}
        role="log"
        ref={list}
        onScroll={({ currentTarget: { scrollHeight, scrollTop, clientHeight } }) => {
          atEnd.current = scrollHeight - scrollTop - clientHeight < NEAR_END;
        }}
      >
        {items.length === 0 && (
          <>
            <h2>Was möchtest du vorbereiten?</h2>
            <p>
              Eine Stunde, eine ganze Reihe, eine Prüfung oder nur ein Arbeitsblatt: Schreib dem
              Agenten einfach, worum es geht. Ihr könnt auch erst eine Idee besprechen, ganz ohne
              Dateien.
            </p>
          </>
        )}
        <Items items={items} onOpenFile={onOpenFile} onOpenLink={openLink} />
        {live?.text && <Markdown text={live.text} sources={[]} onOpenLink={openLink} />}
        {live && !live.text && (
          <p role="status" className="status">
            <LoaderCircle />
            {live.waiting ? WAITING[live.waiting] : "Der Agent arbeitet …"}
          </p>
        )}
        {chat !== null && talk?.pause && (
          <div role="alert" className="pause">
            <p>
              {explainPause(talk.pause)}{" "}
              {talk.pause.kind === "ai" && talk.pause.problem === "limitReached" && usageLink}
            </p>
            <button
              type="button"
              className="primary"
              disabled={lost}
              onClick={() => command(commands.continueChat(chat))}
            >
              <Play />Weiter
            </button>
          </div>
        )}
      </div>
      <form
        className="composer"
        onSubmit={(event) => {
          event.preventDefault();
          void send();
        }}
      >
        {problem && <p role="alert">{problem}</p>}
        {lost && (
          <p role="alert">
            Dieser Chat läuft mit {NAMES[service]}. Verbinde {NAMES[service]}{" "}
            wieder oder beginne einen neuen Chat.
          </p>
        )}
        {chat === null && connected.length > 1 && (
          <fieldset>
            <legend>Mit welcher KI beginnt dieser Chat?</legend>
            {connected.map((one) => (
              <label key={one}>
                <input
                  type="radio"
                  name="service"
                  checked={one === service}
                  onChange={() => setChoice(one)}
                />
                {NAMES[one]}
              </label>
            ))}
          </fieldset>
        )}
        <textarea
          aria-label="Nachricht"
          placeholder={chat !== null
            ? "Antworte dem Agenten"
            : "Nächste Woche beginne ich mit Kapitel 1.8. Was schlägst du vor?"}
          rows={3}
          value={draft}
          onChange={(event) => write(event.target.value)}
          onKeyDown={sendWithEnter}
          disabled={!canWrite}
        />
        <div className="below">
          {accountsButton}
          {chat !== null && live
            ? (
              <button
                type="button"
                className="primary"
                onClick={() => command(commands.stopChat(chat))}
              >
                <Square />Anhalten
              </button>
            )
            : (
              <button
                type="submit"
                className="primary"
                disabled={!canWrite || sending || draft.trim() === ""}
              >
                <SendHorizontal />Senden
              </button>
            )}
        </div>
        {!lost && (
          <p className="plan">
            Dieser Chat nutzt {PLANS[service === "gemini" && freeGemini ? "free" : service]}.{" "}
            {usageLink}
          </p>
        )}
      </form>
    </>
  );
}
