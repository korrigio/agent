import { Gauge, LoaderCircle, Pause, Play, SkipForward, Square } from "lucide-react";
import { useEffect } from "react";
import { IconButton } from "./IconButton.tsx";
import { ListMenu } from "./ListMenu.tsx";
import { DownloadOffer } from "./Speak.tsx";
import { sentencesOf } from "./speakAnswer.ts";
import type { Reading } from "./useReading.ts";

/** In percent. `src-tauri/src/speech/reading.rs` takes nothing outside of them. */
const SPEEDS = [100, 125, 150, 175, 200].map((value) => ({
  value,
  name: `${`${value / 100}`.replace(".", ",")}×`,
  icon: Gauge,
}));

/** What the teacher can do with the answer that is being read in this chat, or the offer to load the voice. */
export function ReadingBar({ chat, reading }: { chat: number; reading: Reading }) {
  const { now, problem } = reading;
  if (reading.offeredIn === chat) {
    return (
      <section className="offer" aria-label="Vorlesen">
        <DownloadOffer kind="voice" download={reading.voice} onClose={reading.closeOffer} />
      </section>
    );
  }
  if (now?.chat !== chat) {
    return problem?.chat === chat ? <p role="alert">{problem.text}</p> : null;
  }
  return (
    <div className="reading" role="group" aria-label="Vorlesen">
      {now.sentence === null
        ? (
          <p role="status" className="status">
            <LoaderCircle />
            Gleich geht es los …
          </p>
        )
        : (
          <>
            {now.isPaused
              ? <IconButton icon={Play} name="Weiter" onClick={() => reading.setPaused(false)} />
              : <IconButton icon={Pause} name="Pause" onClick={() => reading.setPaused(true)} />}
            <IconButton
              icon={SkipForward}
              name="Nächster Absatz"
              onClick={reading.nextParagraph}
            />
          </>
        )}
      <ListMenu
        label="Tempo"
        options={SPEEDS}
        chosen={reading.speed}
        none={{ name: `${reading.speed} %`, icon: Gauge }}
        onChoose={reading.setSpeed}
      />
      <IconButton icon={Square} name="Vorlesen beenden" onClick={reading.stop} />
    </div>
  );
}

/** The name of the mark in `style.css`. */
const MARK = "spoken";

/** Marks the sentence that can be heard. `find` gives the answer in the page. */
export function useSpokenMark(sentence: number | null, find: () => Element | null) {
  // Without a list of what it uses, because everything that is drawn again can have changed the page.
  useEffect(() => {
    // Safari has it since version 17.2. Without it the voice is all.
    if (sentence === null || !("highlights" in CSS)) return;
    const answer = find();
    const place = answer && sentencesOf(answer)[sentence]?.place;
    if (place) CSS.highlights.set(MARK, new Highlight(place));
    return () => void CSS.highlights.delete(MARK);
  });
}
