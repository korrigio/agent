import { Download, LoaderCircle, Mic, Square, Trash2 } from "lucide-react";
import { type CSSProperties, useEffect, useState } from "react";
import { IconButton } from "./IconButton.tsx";
import type { Speech, useDictation } from "./useSpeech.ts";

type Dictating = ReturnType<typeof useDictation>;

/** Begins and ends a recording. */
export function SpeakButton(
  { speaking, loudness, begin, end, isBusy, disabled }: Dictating & { disabled: boolean },
) {
  if (speaking?.phase === "recording") {
    return (
      <span className="recording" style={{ "--loudness": loudness } as CSSProperties}>
        <IconButton icon={Square} name="Aufnahme beenden" onClick={end} />
      </span>
    );
  }
  const reason = isBusy
    ? "Ein anderer Text wird noch aufgeschrieben."
    : speaking
    ? "Einen Moment"
    : undefined;
  return (
    <IconButton
      icon={Mic}
      name="Sprechen statt tippen"
      disabled={disabled}
      unavailable={reason}
      onClick={begin}
    />
  );
}

/** What happens with the recording, what did not work, or the offer to load what is needed. */
export function SpeakStatus(
  { speaking, isOffered, problem, speech }: Dictating & { speech: Speech },
) {
  if (speaking?.phase === "recording") return <Recording since={speaking.since} />;
  if (speaking) {
    return (
      <p role="status" className="status">
        <LoaderCircle />
        {speaking.phase === "opening"
          ? "Das Mikrofon wird geöffnet …"
          : "Dein Text wird aufgeschrieben …"}
      </p>
    );
  }
  if (isOffered) {
    return (
      <section className="offer" aria-label="Spracheingabe">
        <SpeechModel speech={speech} onClose={speech.closeOffer} />
      </section>
    );
  }
  return problem && <p role="alert">{problem}</p>;
}

function Recording({ since }: { since: number }) {
  const [now, setNow] = useState(since);
  useEffect(() => {
    const clock = setInterval(() => setNow(Date.now()), 500);
    return () => clearInterval(clock);
  }, []);
  const seconds = Math.max(0, Math.floor((now - since) / 1000));
  const time = `${Math.floor(seconds / 60)}:${`${seconds % 60}`.padStart(2, "0")}`;
  return (
    <p className="status">
      <span className="light" />
      <span role="status">Sprich jetzt. Klicke auf das Quadrat, wenn du fertig bist.</span>
      <span className="time" role="timer">{time}</span>
    </p>
  );
}

const megabytes = (bytes: number) => Math.round(bytes / 1_000_000);

/** Loads what writes down the teacher's words, or deletes it. Beside a message it can be closed. */
export function SpeechModel({ speech, onClose }: { speech: Speech; onClose?: () => void }) {
  const { model, loaded, loadProblem, speaking } = speech;
  if (!model) return null;
  const size = megabytes(model.size);
  if (loaded !== null) {
    return (
      <div className="speech">
        <p id="speech-loading">
          Die Spracherkennung wird geladen: {megabytes(loaded)} von {size} MB
        </p>
        <progress aria-labelledby="speech-loading" value={loaded} max={model.size} />
        <div className="actions">
          <button type="button" onClick={speech.stopLoading}>Abbrechen</button>
        </div>
      </div>
    );
  }
  return (
    <div className="speech">
      {model.isReady
        ? (
          <p>
            {onClose
              ? "Die Spracherkennung ist bereit. Klicke auf das Mikrofon und sprich."
              : `Die Spracherkennung ist bereit und belegt ${size} MB auf deinem Computer.`}
          </p>
        )
        : (
          <p>
            Zum Sprechen lädt die App einmal {size}{" "}
            MB aus dem Internet. Danach schreibt dein Computer selbst auf, was du sagst. Deine
            Aufnahme wird nicht verschickt und nicht gespeichert.
          </p>
        )}
      {loadProblem && <p role="alert">{loadProblem}</p>}
      <div className="actions">
        {!model.isReady && (
          <button type="button" className="primary" onClick={speech.load}>
            <Download />
            {loadProblem ? "Noch einmal versuchen" : "Spracherkennung laden"}
          </button>
        )}
        {model.isReady && !onClose && (
          <button type="button" disabled={speaking !== null} onClick={speech.remove}>
            <Trash2 />Spracherkennung löschen
          </button>
        )}
        {onClose && (
          <button type="button" onClick={onClose}>
            {model.isReady ? "Schließen" : "Nicht jetzt"}
          </button>
        )}
      </div>
    </div>
  );
}
