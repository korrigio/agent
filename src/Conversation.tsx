import { Channel } from "@tauri-apps/api/core";
import {
  type KeyboardEvent,
  type ReactNode,
  useCallback,
  useEffect,
  useRef,
  useState,
} from "react";
import { NAMES, USAGE } from "./Accounts.tsx";
import {
  commands,
  type Conversation_Serialize as Talk,
  type Item_Serialize as Item,
  type Progress_Serialize as Progress,
  type Service,
} from "./bindings.ts";
import { Items, Markdown } from "./Items.tsx";
import { ask, explain, explainAi, explainPause } from "./problems.ts";

export type ConversationActions = {
  onWorking: (working: boolean) => void;
  /** Files in the folder have changed. */
  onSaved: () => void;
  onOpenFile: (path: string) => void;
};

/** What is only shown until the next step is there. */
type Live = { text: string; waiting: boolean };
const NOTHING: Live = { text: "", waiting: false };

/** The plan or account that a chat uses, as part of a sentence. */
const PLANS: Record<Service | "free", string> = {
  chatGpt: "dein ChatGPT-Abo",
  gemini: "dein Google-Konto mit Abrechnung",
  free: "deinen kostenlosen Zugang bei Google",
};

/** Nearer to the end than this, the text scrolls along. */
const NEAR_END = 80;

/** The chat of the chosen folder. */
export function Conversation(
  { hasFolder, connected, freeGemini, accountsButton, onWorking, onSaved, onOpenFile }: {
    hasFolder: boolean;
    /** The services that can be used, at least one. */
    connected: Service[];
    /** Gemini is used with Google's free plan. */
    freeGemini: boolean;
    accountsButton: (disabled: boolean) => ReactNode;
  } & ConversationActions,
) {
  const [talk, setTalk] = useState<Talk | null>(null);
  /** Before that, nobody knows whether a message begins a chat or goes on with one. */
  const [loaded, setLoaded] = useState(false);
  const [working, setWorking] = useState(false);
  const [live, setLive] = useState(NOTHING);
  const [draft, setDraft] = useState("");
  const [choice, setChoice] = useState<Service | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const list = useRef<HTMLDivElement>(null);
  const atEnd = useRef(true);

  const load = useCallback(async () => {
    const result = await ask(commands.showChat(), explain);
    if ("message" in result) return setProblem(result.message);
    setTalk(result.data);
    setLoaded(true);
  }, []);
  useEffect(() => {
    if (hasFolder) void load();
  }, [hasFolder, load]);

  useEffect(() => {
    if (atEnd.current && list.current) list.current.scrollTop = list.current.scrollHeight;
  }, [talk, live]);

  const service = talk?.service ?? (choice && connected.includes(choice) ? choice : connected[0]);
  const items = talk?.items ?? [];
  const lost = !connected.includes(service);
  const canWrite = hasFolder && loaded && !lost;

  /** Lets the agent work and shows its steps. Returns whether it has begun. */
  async function run(
    command: (progress: Channel<Progress>) => ReturnType<typeof commands.continueChat>,
  ) {
    let begun = false;
    setWorking(true);
    onWorking(true);
    setProblem(null);
    setTalk((now) => now && { ...now, pause: null });
    atEnd.current = true;
    const add = (item: Item) =>
      setTalk((now) => ({ service, pause: null, items: [...now?.items ?? [], item] }));
    const progress = new Channel<Progress>((step) => {
      begun = true;
      switch (step.kind) {
        case "text":
          return setLive((now) => ({ text: now.text + step.value, waiting: false }));
        case "textLost":
          return setLive(NOTHING);
        case "waiting":
          return setLive({ text: "", waiting: true });
        case "item":
          setLive(NOTHING);
          add(step.value);
          if (step.value.kind === "saved") onSaved();
      }
    });
    const result = await ask(command(progress), explain);
    if ("data" in result) setTalk(result.data);
    else {
      await load();
      setProblem(result.message);
    }
    setLive(NOTHING);
    setWorking(false);
    onWorking(false);
    return begun || "data" in result;
  }

  const send = async () => {
    const text = draft.trim();
    if (!text || working || !canWrite) return;
    setDraft("");
    const begun = await run((progress) => commands.sendMessage(text, service, progress));
    if (!begun) setDraft(text);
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

  const startNew = async () => {
    const result = await ask(commands.newChat(), explain);
    setProblem("message" in result ? result.message : null);
    await load();
  };

  const hint = hasFolder
    ? null
    : "Wähle zuerst links den Ordner, in dem dein Unterrichtsmaterial liegt.";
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
        {live.text && <Markdown text={live.text} sources={[]} onOpenLink={openLink} />}
        {working && !live.text && (
          <p role="status" className="status">
            {live.waiting
              ? "Der KI-Dienst antwortet gerade nicht. Der Agent versucht es gleich noch einmal."
              : "Der Agent arbeitet …"}
          </p>
        )}
        {!working && talk?.pause && (
          <div role="alert" className="pause">
            <p>
              {explainPause(talk.pause)}{" "}
              {talk.pause.kind === "ai" && talk.pause.problem === "limitReached" && usageLink}
            </p>
            <button
              type="button"
              className="primary"
              disabled={lost}
              onClick={() => run((progress) => commands.continueChat(progress))}
            >
              Weiter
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
        {!talk && connected.length > 1 && (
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
          aria-describedby={hint ? "hint" : undefined}
          placeholder={talk
            ? "Antworte dem Agenten"
            : "Nächste Woche beginne ich mit Kapitel 1.8. Was schlägst du vor?"}
          rows={3}
          value={draft}
          onChange={(event) => setDraft(event.target.value)}
          onKeyDown={sendWithEnter}
          disabled={!canWrite}
        />
        {hint && <p id="hint">{hint}</p>}
        <div className="below">
          {accountsButton(working)}
          {talk && <button type="button" onClick={startNew} disabled={working}>Neuer Chat</button>}
          {working
            ? (
              <button type="button" className="primary" onClick={() => commands.stopAgent()}>
                Anhalten
              </button>
            )
            : (
              <button
                type="submit"
                className="primary"
                disabled={!canWrite || draft.trim() === ""}
              >
                Senden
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
