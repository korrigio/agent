import { ExternalLink, SendHorizontal } from "lucide-react";
import { type KeyboardEvent, type ReactNode, useState } from "react";
import { USAGE } from "./Accounts.tsx";
import { commands, type MarkedPlace, type Service } from "./bindings.ts";
import { MarksToSend } from "./Marks.tsx";
import type { Marked } from "./places.ts";
import { ask, explainAi } from "./problems.ts";

/** Where the teacher writes to the agent, in a chat and at the beginning of a new one. */
export function MessageField(
  {
    place,
    drafts,
    marked,
    placeholder,
    disabled = false,
    hidden = false,
    instead,
    below,
    children,
    onSend,
  }: {
    /** What the text is for. It waits there until it is sent. */
    place: string;
    /** Messages that were not sent yet, by place. */
    drafts: Map<string, string>;
    /** The places in documents that go with the text. */
    marked?: Marked;
    placeholder: string;
    disabled?: boolean;
    /** Something else stands in its place for a moment. */
    hidden?: boolean;
    /** Takes the place of the button for sending. A text can be prepared meanwhile, but not sent. */
    instead?: ReactNode;
    /** Stands below the field, beside the button. */
    below?: ReactNode;
    /** Stands above the field. */
    children?: ReactNode;
    /** Says whether the text and the places are on their way. Otherwise they stay here. */
    onSend: (text: string, places: MarkedPlace[]) => Promise<boolean>;
  },
) {
  const [draft, setDraft] = useState(drafts.get(place) ?? "");
  const [sending, setSending] = useState(false);

  const write = (text: string) => {
    setDraft(text);
    drafts.set(place, text);
  };

  const send = async () => {
    const text = draft.trim();
    if (!text || instead || sending || disabled) return;
    setSending(true);
    const places = marked?.places ?? [];
    if (await onSend(text, places)) {
      write("");
      marked?.onSent(places);
    }
    setSending(false);
  };

  const sendWithEnter = (event: KeyboardEvent) => {
    // While an accent or a sign is still being put together, Enter only confirms it.
    if (event.key !== "Enter" || event.shiftKey || event.nativeEvent.isComposing) return;
    event.preventDefault();
    void send();
  };

  return (
    <form
      className="composer"
      hidden={hidden}
      onSubmit={(event) => {
        event.preventDefault();
        void send();
      }}
    >
      {children}
      {marked && <MarksToSend {...marked} />}
      <textarea
        aria-label="Nachricht"
        placeholder={placeholder}
        rows={3}
        value={draft}
        onChange={(event) => write(event.target.value)}
        onKeyDown={sendWithEnter}
        disabled={disabled}
      />
      <div className="below">
        {below}
        {instead ?? (
          <button
            type="submit"
            className="primary"
            disabled={disabled || sending || draft.trim() === ""}
          >
            <SendHorizontal />Senden
          </button>
        )}
      </div>
    </form>
  );
}

/** The plan or account that a chat uses, as part of a sentence. */
const PLANS: Record<Service | "free", string> = {
  chatGpt: "dein ChatGPT-Abo",
  gemini: "dein Google-Konto mit Abrechnung",
  free: "deinen kostenlosen Zugang bei Google",
};

type OnProblem = (message: string | null) => void;

export function PlanInUse({ service, freeGemini, isNext = false, onProblem }: {
  service: Service;
  /** Gemini is used with Google's free plan. */
  freeGemini: boolean;
  /** Only from the next message on. */
  isNext?: boolean;
  onProblem: OnProblem;
}) {
  const plan = PLANS[service === "gemini" && freeGemini ? "free" : service];
  return (
    <p className="plan">
      {isNext ? "Ab deiner nächsten Nachricht nutzt dieser Chat" : "Dieser Chat nutzt"} {plan}.{" "}
      <UsageLink service={service} onProblem={onProblem} />
    </p>
  );
}

/** Opens the page on which the service shows how much is left. */
export function UsageLink({ service, onProblem }: { service: Service; onProblem: OnProblem }) {
  const open = async () => {
    const result = await ask(commands.openPage(USAGE[service]), explainAi);
    onProblem("message" in result ? result.message : null);
  };
  return (
    <button type="button" className="link" onClick={open}>
      <ExternalLink />Verbrauch ansehen
    </button>
  );
}
