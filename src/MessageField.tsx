import { ExternalLink, Lightbulb, Paperclip, SendHorizontal } from "lucide-react";
import { type KeyboardEvent, type ReactNode, useEffect, useRef, useState } from "react";
import { USAGE } from "./Accounts.tsx";
import { type AllAttached, FilesToSend, hasFiles, useAttached } from "./Attached.tsx";
import { type MarkedPlace, type Service } from "./bindings.ts";
import { IconButton } from "./IconButton.tsx";
import { MarksToSend } from "./Marks.tsx";
import type { Marked } from "./places.ts";
import { openPage } from "./problems.ts";
import { SpeakButton, SpeakStatus } from "./Speak.tsx";
import { type Speech, useDictation } from "./useSpeech.ts";
import type { Unsent } from "./useUnsent.ts";

/** What the teacher sends to the agent. */
export type NewMessage = {
  text: string;
  /** Marked in documents. */
  places: MarkedPlace[];
  /** The numbers of the files that wait for it. */
  files: number[];
};

/** Where the teacher writes to the agent, in a chat and at the beginning of a new one. */
export function MessageField(
  {
    place,
    drafts,
    attached,
    speech,
    unsent,
    marked,
    placeholder,
    suggestion,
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
    /** Files that were not sent yet. */
    attached: AllAttached;
    speech: Speech;
    unsent: Unsent;
    /** The places in documents that go with the text. */
    marked?: Marked;
    placeholder: string;
    /** A message that the teacher can send with one click as long as they have written nothing. */
    suggestion?: { label: string; text: string };
    disabled?: boolean;
    /** Something else stands in its place for a moment. */
    hidden?: boolean;
    /** Takes the place of the button for sending. A text can be prepared meanwhile, but not sent. */
    instead?: ReactNode;
    /** Stands below the field, beside the button. */
    below?: ReactNode;
    /** Stands above the field. */
    children?: ReactNode;
    /** Says whether the message is on its way. Otherwise everything stays here. */
    onSend: (message: NewMessage) => Promise<boolean>;
  },
) {
  const [draft, setDraft] = useState(drafts.get(place) ?? "");
  const isSending = unsent.sending.has(place);
  // The message can have been sent from this field before the teacher went to another tab and came back.
  useEffect(() => {
    if (!isSending) setDraft(drafts.get(place) ?? "");
  }, [isSending, drafts, place]);
  const files = useAttached({ place, all: attached, takesDrops: !disabled && !hidden });

  const write = (text: string) => {
    setDraft(text);
    drafts.set(place, text);
  };
  const textarea = useRef<HTMLTextAreaElement>(null);
  const dictating = useDictation({ place, speech, textarea, write });
  const { speaking } = dictating;
  const isBlocked = disabled || isSending || files.isReading || speaking !== null;
  const isEmpty = draft.trim() === "";

  const send = async (text = draft.trim()) => {
    if (isBlocked || text === "" || instead) return;
    unsent.setSending(place, true);
    const places = marked?.places ?? [];
    const sent = files.files;
    if (await onSend({ text, places, files: sent.map(({ id }) => id) })) {
      write("");
      marked?.onSent(places);
      files.onSent(sent);
    }
    unsent.setSending(place, false);
  };

  const onEnter = (event: KeyboardEvent) => {
    // While an accent or a sign is still being put together, Enter only confirms it.
    if (event.key !== "Enter" || event.shiftKey || event.nativeEvent.isComposing) return;
    event.preventDefault();
    if (speaking?.phase === "recording") dictating.end();
    else void send();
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
      <FilesToSend {...files} />
      {marked && <MarksToSend {...marked} />}
      <SpeakStatus {...dictating} speech={speech} />
      <textarea
        ref={textarea}
        aria-label="Nachricht"
        placeholder={placeholder}
        rows={3}
        value={draft}
        onChange={(event) => write(event.target.value)}
        onKeyDown={onEnter}
        onPaste={(event) => {
          if (!hasFiles(event.clipboardData)) return;
          event.preventDefault();
          void files.add("clipboard");
        }}
        disabled={disabled}
      />
      <div className="below">
        <span className="ways">
          <IconButton
            icon={Paperclip}
            name="Fotos und Dateien hinzufügen"
            disabled={disabled}
            onClick={() => files.add("dialog")}
          />
          <SpeakButton {...dictating} disabled={disabled} />
        </span>
        {below}
        {suggestion && isEmpty && !instead && (
          <button
            type="button"
            disabled={isBlocked}
            onClick={() => void send(suggestion.text)}
          >
            <Lightbulb />
            {suggestion.label}
          </button>
        )}
        {instead ?? (
          <button
            type="submit"
            className="primary"
            disabled={isBlocked || isEmpty}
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
  const open = async () => onProblem(await openPage(USAGE[service]));
  return (
    <button type="button" className="link" onClick={open}>
      <ExternalLink />Verbrauch ansehen
    </button>
  );
}
