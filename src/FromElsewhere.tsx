import { CopyPlus, X } from "lucide-react";
import type { AiProblem, ChatOrigin } from "./bindings.ts";
import { IconButton } from "./IconButton.tsx";
import { explainAi } from "./problems.ts";
import type { Handover } from "./useHandovers.ts";

/** The app cuts off a longer one, see `MAX_SUMMARY` in `src-tauri/src/agent/handover.rs`. */
export const MAX_SUMMARY = 6_000;

/** From where the content of a chat comes. */
export const nameOfOrigin = ({ chat, class: className }: ChatOrigin) =>
  className === null
    ? `„${chat}“ aus einer ZIP-Datei von Kollegen`
    : `Aus dem Chat „${chat}“ der Klasse „${className}“`;

/** Why there is no summary, and what the teacher can do. */
export const NoSummary = ({ problem }: { problem: AiProblem }) => (
  <p role="alert">
    Deine KI hat den Chat nicht zusammengefasst. {explainAi(problem)}{" "}
    Du kannst hier auch selbst in ein paar Sätzen schreiben, worum es ging.
  </p>
);

/** From where a new chat comes, with the summary that goes along with its first message. */
export function FromElsewhere({ handover, onChange, onDiscard }: {
  handover: Handover;
  onChange: (summary: string) => void;
  onDiscard: () => void;
}) {
  const { origin, problem } = handover;
  const isOfColleague = origin.class === null;
  return (
    <section
      className="from-chat"
      aria-label={isOfColleague ? "Von Kollegen" : "Aus einer anderen Klasse"}
    >
      <p className="for-lesson">
        <CopyPlus />
        <span>{nameOfOrigin(origin)}</span>
        <IconButton
          icon={X}
          name="Verwerfen"
          label={isOfColleague
            ? "Was von Kollegen kommt, verwerfen"
            : "Was aus der anderen Klasse kommt, verwerfen"}
          onClick={onDiscard}
        />
      </p>
      {problem && <NoSummary problem={problem} />}
      <label>
        Ziel und Konzept
        <textarea
          rows={6}
          maxLength={MAX_SUMMARY}
          value={origin.summary}
          onChange={(event) => onChange(event.target.value)}
        />
      </label>
      <p className="hint">
        {!problem && "Lies es durch und ändere, was hier nicht passt. "}
        {!isOfColleague && "Notizen und Termine der anderen Klasse sind nicht dabei. "}
        Gespeichert wird erst etwas, wenn du es dem Agenten sagst.
      </p>
    </section>
  );
}
