import { Check, LoaderCircle, MessageCircleWarning, Pencil, SendHorizontal } from "lucide-react";
import { useId, useState } from "react";
import { commands, type SuggestedFeedback as Suggested } from "./bindings.ts";
import { ask, explain, explainFeedback } from "./problems.ts";
import { useAction } from "./useAction.ts";

/** What a chat needs to show the message to Felix that the agent has suggested in it. */
export type FeedbackOfChat = {
  chat: number;
  /** Opens the message in the panel, where the teacher can change it and add a picture. */
  onEdit: (chat: number, suggested: Suggested) => void;
  /** The teacher has sent or declined it here, so it does not wait in the panel any more. */
  onAnswered: (chat: number, suggested: Suggested) => void;
};

/** The agent has noticed that the app falls short. One click tells Felix, and the teacher can read everything that goes along. */
export function SuggestedFeedback({ suggested, place, chat, onEdit, onAnswered }: {
  suggested: Suggested;
  place: number;
} & FeedbackOfChat) {
  const { busy, problem, run } = useAction();
  const [isSending, setIsSending] = useState(false);
  /** It has arrived, whatever became of the note about it in the chat. */
  const [hasArrived, setHasArrived] = useState(false);
  const [showsWhole, setShowsWhole] = useState(false);
  const id = useId();

  if (suggested.answer === "sent" || hasArrived) {
    return (
      <p role="status" className="feedback-sent" data-item={place}>
        <Check />Danke, deine Meldung ist bei Felix.
      </p>
    );
  }
  if (suggested.answer === "declined") return null;

  const send = () =>
    run(async () => {
      setIsSending(true);
      const result = await ask(commands.sendSuggestedFeedback(chat), explainFeedback);
      setIsSending(false);
      if ("message" in result) return result.message;
      setHasArrived(true);
      onAnswered(chat, suggested);
      return null;
    });
  const decline = () =>
    run(async () => {
      const result = await ask(commands.answerFeedback(chat, "declined"), explain);
      if ("message" in result) return result.message;
      onAnswered(chat, suggested);
      return null;
    });

  return (
    <section className="suggested-feedback" aria-labelledby={id} data-item={place}>
      <h3 id={id}>
        <MessageCircleWarning />Soll ich das Felix melden?
      </h3>
      <p>„{suggested.text}“</p>
      <div className="actions">
        <button type="button" className="primary" onClick={send} disabled={busy}>
          <SendHorizontal />An Felix senden
        </button>
        <button type="button" onClick={() => onEdit(chat, suggested)} disabled={busy}>
          <Pencil />Ändern
        </button>
        <button type="button" onClick={decline} disabled={busy}>Nein</button>
      </div>
      {isSending && (
        <p role="status" className="status">
          <LoaderCircle />Deine Meldung wird gesendet …
        </p>
      )}
      {problem && <p role="alert">{problem}</p>}
      <small>
        Felix erfährt auch, was genau nicht geklappt hat und zum Beispiel dein Betriebssystem.
        Deinen Chat und deine Dateien sieht er nicht.{" "}
        <button
          type="button"
          className="link"
          aria-expanded={showsWhole}
          onClick={() => setShowsWhole(!showsWhole)}
        >
          {showsWhole ? "Schließen" : "Ansehen"}
        </button>
      </small>
      {showsWhole && (
        <div className="whole">
          <p>{suggested.message}</p>
          <small>Dazu kommen die Version der App und dein Betriebssystem, sonst nichts.</small>
        </div>
      )}
    </section>
  );
}
