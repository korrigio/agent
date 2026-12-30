import {
  Bug,
  Camera,
  ImagePlus,
  Lightbulb,
  LoaderCircle,
  type LucideIcon,
  MessageCircle,
  SendHorizontal,
  Star,
  X,
} from "lucide-react";
import { useCallback, useId, useState } from "react";
import { hasFiles } from "./Attached.tsx";
import {
  commands,
  type FeedbackKind,
  type FileSource,
  type SuggestedFeedback,
} from "./bindings.ts";
import { Dialog, Wrong } from "./Dialog.tsx";
import felix from "./felix.jpg";
import { IconButton } from "./IconButton.tsx";
import { ask, explain, explainFeedback } from "./problems.ts";
import { useAction } from "./useAction.ts";
import { useDrops } from "./useDrops.ts";

/** Characters, as `MAX_MESSAGE` in `src-tauri/src/feedback.rs`. */
const MAX_MESSAGE = 5000;

const KINDS: Record<FeedbackKind, { name: string; icon: LucideIcon }> = {
  bug: { name: "Fehler", icon: Bug },
  suggestion: { name: "Vorschlag", icon: Lightbulb },
  praise: { name: "Lob", icon: Star },
  other: { name: "Sonstiges", icon: MessageCircle },
};

/** What the teacher has written and not sent. */
type Draft = {
  kind: FeedbackKind | null;
  message: string;
  email: string;
  /** The address with the picture in it. */
  picture: string | null;
  /** The picture shows the window. */
  isScreenshot: boolean;
  /** The chats whose agent has suggested something of it. They learn that it was sent. */
  chats: number[];
};

const EMPTY: Draft = {
  kind: null,
  message: "",
  email: "",
  picture: null,
  isScreenshot: false,
  chats: [],
};

/** Until the window has drawn what was just changed. */
const drawn = () =>
  new Promise<void>((resolve) => {
    // The first call comes before it is drawn.
    requestAnimationFrame(() => requestAnimationFrame(() => resolve()));
  });

/** The message to Felix. It stays when the panel is closed, also while it is being sent. */
export function useFeedback() {
  const [isOpen, setIsOpen] = useState(false);
  const [draft, setDraft] = useState(EMPTY);
  const [isSent, setIsSent] = useState(false);
  const [doing, setDoing] = useState<"sending" | "reading" | "screenshot" | null>(null);
  const { problem, setProblem, run } = useAction();

  const change = useCallback((changed: Partial<Draft>) => {
    setDraft((draft) => ({ ...draft, ...changed }));
  }, []);

  /** Opens what the agent has suggested in a chat, below what the teacher has written here already. */
  const edit = useCallback((chat: number, { about, message }: SuggestedFeedback) => {
    setIsSent(false);
    setIsOpen(true);
    // While one is being sent, the panel shows that one.
    if (doing === "sending") return;
    setDraft((draft) =>
      draft.chats.includes(chat) ? draft : {
        ...draft,
        kind: draft.kind ?? about,
        message: [draft.message.trim(), message].filter(Boolean).join("\n\n"),
        chats: [...draft.chats, chat],
      }
    );
  }, [doing]);

  /** The teacher has sent or declined it in its chat. What they have written here themselves stays. */
  const forget = useCallback((chat: number, suggested: SuggestedFeedback) => {
    setDraft((draft) => {
      if (!draft.chats.includes(chat)) return draft;
      const message = draft.message.replace(suggested.message, "").trim();
      const kind = message === "" ? null : draft.kind;
      return { ...draft, kind, message, chats: draft.chats.filter((one) => one !== chat) };
    });
  }, []);

  const send = () =>
    run(async () => {
      const { kind, message, email, picture, chats } = draft;
      if (!kind) return "Wähle bitte aus, worum es geht.";
      setProblem(null);
      setDoing("sending");
      const sent = commands.sendFeedback({ kind, message, email, picture });
      const result = await ask(sent, explainFeedback);
      setDoing(null);
      if ("message" in result) return result.message;
      setDraft(EMPTY);
      // It has arrived, so a problem with this is no reason to say anything else.
      for (const chat of chats) void ask(commands.answerFeedback(chat, "sent"), explain);
      setIsSent(true);
      return null;
    });

  const add = (source: FileSource) =>
    run(async () => {
      setProblem(null);
      setDoing("reading");
      const result = await ask(commands.addFeedbackPicture(source), explainFeedback);
      setDoing(null);
      if ("message" in result) return result.message;
      if (result.data) change({ picture: result.data, isScreenshot: false });
      return null;
    });

  const takeScreenshot = () =>
    run(async () => {
      setProblem(null);
      setDoing("screenshot");
      await drawn();
      const result = await ask(commands.takeScreenshot(), explainFeedback);
      setDoing(null);
      if ("message" in result) return result.message;
      change({ picture: result.data, isScreenshot: true });
      return null;
    });

  return {
    isOpen,
    open: () => setIsOpen(true),
    edit,
    forget,
    close: () => {
      setIsOpen(false);
      setIsSent(false);
    },
    draft,
    change,
    isSent,
    doing,
    problem,
    send,
    add,
    takeScreenshot,
  };
}

/** Lets the teacher write to Felix, over the page on which they are. */
export function FeedbackPanel({ feedback }: { feedback: ReturnType<typeof useFeedback> }) {
  const { draft, change, isSent, doing, problem, send, add, takeScreenshot, close } = feedback;
  const label = useId();
  /** The keyboard goes from the button that is gone to the one in its place. */
  const [wasRemoved, setWasRemoved] = useState(false);
  const mayAdd = !isSent && doing === null && draft.picture === null;
  const drops = useDrops(mayAdd, () => void add("drop"));

  return (
    <Dialog title="Nachricht an Felix" onClose={close} isUnseen={doing === "screenshot"}>
      {isSent
        ? (
          <div className="question">
            <p role="status">Danke für deine Nachricht!</p>
            <div className="actions">
              <button type="button" className="primary" onClick={close} autoFocus>
                Schließen
              </button>
            </div>
          </div>
        )
        : (
          <form
            className="feedback"
            onSubmit={(event) => {
              event.preventDefault();
              void send();
            }}
            onPaste={(event) => {
              if (!mayAdd || !hasFiles(event.clipboardData)) return;
              event.preventDefault();
              void add("clipboard");
            }}
          >
            <div className="from-felix">
              <img src={felix} alt="Felix Beck" />
              <p>
                Ich bin Felix und entwickle diese App. Melde mir einen Fehler oder schlage eine
                Verbesserung vor. Ich lese jede Nachricht selbst.
              </p>
            </div>
            {/* Directly in a flex box, WebKit leaves room for the legend a second time. */}
            <div>
              <fieldset className="choices" disabled={doing === "sending"}>
                <legend>Worum geht es?</legend>
                {(Object.keys(KINDS) as FeedbackKind[]).map((kind) => {
                  const { name, icon: Icon } = KINDS[kind];
                  return (
                    <label key={kind}>
                      <input
                        type="radio"
                        name={label}
                        checked={draft.kind === kind}
                        onChange={() => change({ kind })}
                      />
                      <Icon />
                      {name}
                    </label>
                  );
                })}
              </fieldset>
            </div>
            <label>
              Nachricht
              <textarea
                rows={4}
                maxLength={MAX_MESSAGE}
                placeholder="Was funktioniert nicht, oder was fehlt dir?"
                value={draft.message}
                readOnly={doing === "sending"}
                onChange={({ target }) => change({ message: target.value })}
              />
            </label>
            <label>
              Deine E-Mail-Adresse (freiwillig)
              {/* Not of the type "email", whose own message would be in the language of the system. */}
              <input
                type="text"
                inputMode="email"
                autoComplete="email"
                spellCheck={false}
                aria-describedby={`${label}-email`}
                value={draft.email}
                readOnly={doing === "sending"}
                onChange={({ target }) => change({ email: target.value })}
              />
              <small id={`${label}-email`}>Nur damit kann ich dir antworten.</small>
            </label>
            <section className="picture" aria-labelledby={`${label}-picture`}>
              <h3 id={`${label}-picture`}>Bild (freiwillig)</h3>
              {draft.picture
                ? (
                  <div className="preview">
                    <img src={draft.picture} alt="Das Bild, das mitgeht" />
                    {draft.isScreenshot && (
                      <p>
                        Der Screenshot zeigt, was in deinem Fenster steht, zum Beispiel Namen von
                        Schülern.
                      </p>
                    )}
                    <IconButton
                      icon={X}
                      name="Bild entfernen"
                      disabled={doing !== null}
                      autoFocus
                      onClick={() => {
                        setWasRemoved(true);
                        change({ picture: null, isScreenshot: false });
                      }}
                    />
                  </div>
                )
                : (
                  <>
                    <div className="actions">
                      <button
                        type="button"
                        onClick={takeScreenshot}
                        disabled={doing !== null}
                        autoFocus={wasRemoved}
                      >
                        <Camera />Screenshot
                      </button>
                      <button type="button" onClick={() => add("dialog")} disabled={doing !== null}>
                        <ImagePlus />Bild auswählen
                      </button>
                    </div>
                    <small>Du kannst ein Bild auch hierher ziehen oder einfügen.</small>
                  </>
                )}
            </section>
            <p className="hint">
              Deine Nachricht geht an den Server von Korrigio. Die Version der App und dein
              Betriebssystem gehen mit, sonst nichts.
            </p>
            <Wrong message={problem ?? drops.problem} />
            {(doing === "sending" || doing === "reading") && (
              <p role="status" className="status">
                <LoaderCircle />
                {doing === "sending"
                  ? "Deine Nachricht wird gesendet …"
                  : "Das Bild wird gelesen …"}
              </p>
            )}
            <div className="actions">
              <button type="submit" className="primary" disabled={doing !== null}>
                <SendHorizontal />Absenden
              </button>
              <button type="button" onClick={close}>Schließen</button>
            </div>
            {drops.isOver && <div className="drop-here">Loslassen, um das Bild hinzuzufügen</div>}
          </form>
        )}
    </Dialog>
  );
}
