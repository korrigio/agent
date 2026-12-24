import { Channel } from "@tauri-apps/api/core";
import { LoaderCircle, Play, Square } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { NAMES } from "./Accounts.tsx";
import {
  commands,
  type Conversation_Serialize as Talk,
  type Progress_Serialize as Progress,
  type Service,
  type Waiting,
} from "./bindings.ts";
import { Items, Markdown, type OpenFile } from "./Items.tsx";
import { MessageField, PlanInUse, UsageLink } from "./MessageField.tsx";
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

/** Nearer to the end than this, the text scrolls along. */
const NEAR_END = 80;

/** One chat. The agent works on when the teacher leaves it. */
export function Conversation({ chat, connected, freeGemini, drafts, onOpenFile }: {
  chat: number;
  /** The services that can be used. */
  connected: Service[];
  freeGemini: boolean;
  /** Messages that were not sent yet, by place. */
  drafts: Map<string, string>;
  onOpenFile: OpenFile;
}) {
  const [talk, setTalk] = useState<Talk | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const list = useRef<HTMLDivElement>(null);
  const atEnd = useRef(true);

  useEffect(() => {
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

  const service = talk?.service;
  const lost = service !== undefined && !connected.includes(service);
  const live = talk?.live;

  const send = async (text: string) => {
    setProblem(null);
    atEnd.current = true;
    const result = await ask(commands.sendMessage(chat, text), explain);
    if (!("message" in result)) return true;
    setProblem(result.message);
    return false;
  };

  const command = async (answer: ReturnType<typeof commands.continueChat>) => {
    const result = await ask(answer, explain);
    setProblem("message" in result ? result.message : null);
  };

  const openLink = async (address: string) => {
    const result = await ask(commands.openLink(address), explainAi);
    setProblem("message" in result ? result.message : null);
  };

  return (
    <>
      <div
        className="conversation"
        role="log"
        ref={list}
        onScroll={({ currentTarget: { scrollHeight, scrollTop, clientHeight } }) => {
          atEnd.current = scrollHeight - scrollTop - clientHeight < NEAR_END;
        }}
      >
        <Items items={talk?.items ?? []} onOpenFile={onOpenFile} onOpenLink={openLink} />
        {live?.text && <Markdown text={live.text} sources={[]} onOpenLink={openLink} />}
        {live && !live.text && (
          <p role="status" className="status">
            <LoaderCircle />
            {live.waiting ? WAITING[live.waiting] : "Der Agent arbeitet …"}
          </p>
        )}
        {talk?.pause && (
          <div role="alert" className="pause">
            <p>
              {explainPause(talk.pause)}{" "}
              {talk.pause.kind === "ai" && talk.pause.problem === "limitReached" && (
                <UsageLink service={talk.service} onProblem={setProblem} />
              )}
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
      <MessageField
        place={`${chat}`}
        drafts={drafts}
        placeholder="Antworte dem Agenten"
        disabled={!talk || lost}
        instead={live && (
          <button
            type="button"
            className="primary"
            onClick={() => command(commands.stopChat(chat))}
          >
            <Square />Anhalten
          </button>
        )}
        below={service && !lost && (
          <PlanInUse service={service} freeGemini={freeGemini} onProblem={setProblem} />
        )}
        onSend={send}
      >
        {problem && <p role="alert">{problem}</p>}
        {lost && (
          <p role="alert">
            Dieser Chat läuft mit {NAMES[service]}. Verbinde {NAMES[service]}{" "}
            in den Einstellungen wieder oder beginne einen neuen Chat.
          </p>
        )}
      </MessageField>
    </>
  );
}
