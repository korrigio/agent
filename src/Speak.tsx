import { Download as DownloadIcon, LoaderCircle, Mic, Square, Trash2 } from "lucide-react";
import { type CSSProperties, useEffect, useId, useState } from "react";
import { IconButton } from "./IconButton.tsx";
import type { Download } from "./useDownload.ts";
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
        <DownloadOffer kind="recogniser" download={speech.recogniser} onClose={speech.closeOffer} />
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

const WORDS = {
  recogniser: {
    name: "Spracherkennung",
    offer: (size: number) =>
      `Zum Sprechen lädt die App einmal ${size} MB aus dem Internet. Danach schreibt dein Computer selbst auf, was du ` +
      "sagst. Deine Aufnahme wird nicht verschickt und nicht gespeichert.",
    ready: "Die Spracherkennung ist bereit. Klicke auf das Mikrofon und sprich.",
  },
  voice: {
    name: "Stimme",
    offer: (size: number) =>
      `Zum Vorlesen lädt die App einmal ${size} MB aus dem Internet. Danach liest dein Computer die Antworten selbst ` +
      "vor. Dabei wird nichts verschickt.",
    ready: "Die Stimme ist bereit. Klicke unter einer Antwort auf den Lautsprecher.",
  },
};

/** Loads what the teacher needs to speak or to listen, or deletes it. Beside a message it can be closed. */
export function DownloadOffer({ kind, download, isInUse = false, onClose }: {
  kind: keyof typeof WORDS;
  download: Download;
  isInUse?: boolean;
  onClose?: () => void;
}) {
  const label = useId();
  const { state, loaded, problem } = download;
  const { name, offer, ready } = WORDS[kind];
  if (!state) return null;
  const size = megabytes(state.size);
  if (loaded !== null) {
    return (
      <div className="speech">
        <p id={label}>
          Die {name} wird geladen: {megabytes(loaded)} von {size} MB
        </p>
        <progress aria-labelledby={label} value={loaded} max={state.size} />
        <div className="actions">
          <button type="button" onClick={download.stopLoading}>Abbrechen</button>
        </div>
      </div>
    );
  }
  return (
    <div className="speech">
      <p>
        {!state.isReady
          ? offer(size)
          : onClose
          ? ready
          : `Die ${name} ist bereit und belegt ${size} MB auf deinem Computer.`}
      </p>
      {problem && <p role="alert">{problem}</p>}
      <div className="actions">
        {!state.isReady && (
          <button type="button" className="primary" onClick={download.load}>
            <DownloadIcon />
            {problem ? "Noch einmal versuchen" : `${name} laden`}
          </button>
        )}
        {state.isReady && !onClose && (
          <button type="button" disabled={isInUse} onClick={download.remove}>
            <Trash2 />
            {name} löschen
          </button>
        )}
        {onClose && (
          <button type="button" onClick={onClose}>
            {state.isReady ? "Schließen" : "Nicht jetzt"}
          </button>
        )}
      </div>
    </div>
  );
}
