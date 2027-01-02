import { ExternalLink, Lightbulb, Paperclip, SendHorizontal, Square } from "lucide-react";
import {
  type KeyboardEvent,
  type ReactNode,
  type Ref,
  useEffect,
  useImperativeHandle,
  useRef,
  useState,
} from "react";
import { USAGE } from "./Accounts.tsx";
import { type AllAttached, FilesToSend, hasFiles, useAttached } from "./Attached.tsx";
import type { MarkedPlace, NextMessage_Serialize as NextMessage, Service } from "./bindings.ts";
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

/** The agent works in the chat. A message that is sent now waits until it has finished. */
type Work = {
  /** It was stopped already and finishes only its last step. */
  isStopping: boolean;
  onStop: () => void;
  /** Only while a message waits: sends it at once, and takes it back into the field. */
  onSendNow?: () => void;
  onTakeBack?: () => void;
};

export type MessageFieldHandle = {
  /** Puts a message that did not go out before what the teacher has written since. */
  giveBack: (message: NextMessage) => void;
  focus: () => void;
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
    work,
    below,
    children,
    onSend,
    ref,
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
    work?: Work;
    /** Stands below the field, beside the button. */
    below?: ReactNode;
    /** Stands above the field. */
    children?: ReactNode;
    /** Says whether the message is on its way. Otherwise everything stays here. */
    onSend: (message: NewMessage) => Promise<boolean>;
    ref?: Ref<MessageFieldHandle>;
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

  // Also when the teacher has gone to another tab meanwhile: everything is kept outside of the field.
  useImperativeHandle(ref, () => ({
    giveBack: ({ text, files, places }) => {
      write([text, drafts.get(place) ?? ""].filter((one) => one.trim() !== "").join("\n\n"));
      attached.change(place, [...files, ...(attached.get(place) ?? [])]);
      marked?.onReturned(places);
    },
    focus: () => textarea.current?.focus(),
  }));

  const send = async (text = draft.trim()) => {
    if (isBlocked || text === "") return;
    // The button can be used up by the click, and the next key belongs to the field.
    textarea.current?.focus();
    unsent.setSending(place, true);
    const places = marked?.places ?? [];
    const sent = files.files;
    const written = draft;
    if (await onSend({ text, places, files: sent.map(({ id }) => id) })) {
      // What came back or was written meanwhile stays.
      const now = drafts.get(place) ?? "";
      const at = now.lastIndexOf(written);
      write(at < 0 ? now : (now.slice(0, at) + now.slice(at + written.length)).trim());
      marked?.onSent(places);
      files.onSent(sent);
    }
    unsent.setSending(place, false);
  };

  const hasNothing = isEmpty && files.files.length === 0 && !marked?.places.length;
  const onKey = (event: KeyboardEvent) => {
    // While an accent or a sign is still being put together, the keys belong to that.
    if (event.nativeEvent.isComposing) return;
    if (event.key === "ArrowUp" && draft === "" && work?.onTakeBack) {
      event.preventDefault();
      work.onTakeBack();
    }
    if (event.key !== "Enter" || event.shiftKey) return;
    event.preventDefault();
    if (speaking?.phase === "recording") dictating.end();
    else if (hasNothing && !isBlocked && work?.onSendNow) {
      // The key that sent the message can still be held down.
      if (!event.repeat) work.onSendNow();
    } else void send();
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
        onKeyDown={onKey}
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
        {suggestion && isEmpty && !work && (
          <button
            type="button"
            disabled={isBlocked}
            onClick={() => void send(suggestion.text)}
          >
            <Lightbulb />
            {suggestion.label}
          </button>
        )}
        <span className="send">
          {work && (
            <IconButton
              icon={Square}
              name="Anhalten"
              disabled={work.isStopping}
              onClick={() => {
                work.onStop();
                textarea.current?.focus();
              }}
            />
          )}
          <button
            type="submit"
            className="primary"
            disabled={isBlocked || isEmpty}
          >
            <SendHorizontal />Senden
          </button>
        </span>
      </div>
    </form>
  );
}

/** The plan or account that a chat uses, as part of a sentence. */
const PLANS: Record<Service | "free", string> = {
  chatGpt: "dein ChatGPT-Abo",
  gemini: "dein Google-Konto mit Abrechnung",
  grok: "dein Grok-Abo",
  own: "dein eigenes Modell",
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

/** Opens the page on which the service shows how much is left, if it has one. */
export function UsageLink({ service, onProblem }: { service: Service; onProblem: OnProblem }) {
  const page = USAGE[service];
  if (!page) return null;
  const open = async () => onProblem(await openPage(page));
  return (
    <button type="button" className="link" onClick={open}>
      <ExternalLink />Verbrauch ansehen
    </button>
  );
}
