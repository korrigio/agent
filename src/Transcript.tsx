/**
 * What is said in a chat, scrolled to where the teacher is in it.
 *
 * Based on `src/components/panels/coach/AiTranscriptFrame.tsx` of ChessRiddle Studio, Copyright (C) 2026 Felix Beck, GPL-3.0.
 * Changed on 2026-12-26: without reading aloud and without the panel around it, with this app's own buttons.
 */

import { ArrowDown, ArrowUp } from "lucide-react";
import {
  Component,
  type ReactNode,
  type Ref,
  useCallback,
  useEffect,
  useImperativeHandle,
  useLayoutEffect,
  useRef,
  useState,
} from "react";
import {
  anchorIn,
  applyScrolling,
  isAway,
  questionAbove,
  type ReadingPosition,
  ROUNDING,
  see,
  type Seen,
  shiftTo,
} from "./readingPosition.ts";

/**
 * Tells when React is about to change the page, which only a class can. While an answer is replaced, WebKit goes to the
 * beginning of the text. What the teacher has scrolled can be told from that only before.
 */
class BeforeUpdate extends Component<{ onBeforeUpdate: () => void; children: ReactNode }> {
  override getSnapshotBeforeUpdate() {
    this.props.onBeforeUpdate();
    return null;
  }
  // React requires it beside `getSnapshotBeforeUpdate`.
  override componentDidUpdate() {}
  override render() {
    return this.props.children;
  }
}

export type TranscriptHandle = {
  /** Goes to the end and along with it from now on. */
  toEnd: () => void;
  /** Goes to a message and stays there. Returns it, or nothing if there is none at this place. */
  toItem: (item: number) => HTMLElement | null;
  /** The message at this place, without going there. */
  find: (item: number) => HTMLElement | null;
};

/**
 * Whoever is at the end goes along with everything that is added. As soon as the teacher scrolls up, the line that they read
 * stays where it is, until they come back to the end.
 */
export function Transcript({ position, children, ref }: {
  /** It is changed here and found again when the chat is shown again. */
  position: ReadingPosition;
  children: ReactNode;
  ref: Ref<TranscriptHandle>;
}) {
  const box = useRef<HTMLDivElement>(null);
  const said = useRef<HTMLDivElement>(null);
  /** Nothing until the chat has its place, and while there is no room for it. */
  const seen = useRef<Seen | null>(null);
  const [hasMoreBelow, setHasMoreBelow] = useState(false);
  const [hasQuestionAbove, setHasQuestionAbove] = useState(false);

  const offerWays = useCallback(() => {
    const away = isAway(box.current!, position);
    setHasMoreBelow(away);
    setHasQuestionAbove(questionAbove(box.current!, away) !== null);
  }, [position]);

  /** From now on this place counts, wherever it came from. */
  const arrive = useCallback(() => {
    seen.current = see(box.current!);
    offerWays();
  }, [offerWays]);

  /** Puts the chat where the teacher is, after anything that can have moved it. */
  const settle = useCallback(() => {
    const element = box.current!;
    // In a small window, a long message can take all the room.
    if (element.clientHeight === 0) {
      seen.current = null;
      return;
    }
    if (position.isFollowing) element.scrollTop = element.scrollHeight;
    else {
      position.anchor ??= anchorIn(element);
      const shift = position.anchor ? shiftTo(element, position.anchor) : 0;
      if (Math.abs(shift) >= ROUNDING) element.scrollTop += shift;
    }
    arrive();
  }, [position, arrive]);

  /** Takes in what the teacher has scrolled, also when the browser has not reported it yet. */
  const takeScrolling = useCallback(() => {
    const element = box.current!;
    // Without room, the browser can go anywhere.
    if (!seen.current || element.clientHeight === 0) return;
    if (element.scrollTop === seen.current.top) return;
    applyScrolling(element, position, seen.current);
    // Another size is still to be settled.
    seen.current = { ...seen.current, top: element.scrollTop };
  }, [position]);

  const isTaken = useRef(false);
  const beforeUpdate = useCallback(() => {
    takeScrolling();
    isTaken.current = true;
  }, [takeScrolling]);

  // Everything that is drawn again can have changed the text.
  useLayoutEffect(() => {
    if (!isTaken.current) takeScrolling();
    isTaken.current = false;
    settle();
  });

  // The window, the message field or a picture has changed its size.
  useEffect(() => {
    const observer = new ResizeObserver(() => {
      takeScrolling();
      settle();
    });
    observer.observe(box.current!);
    observer.observe(said.current!);
    return () => observer.disconnect();
  }, [settle, takeScrolling]);

  const toEnd = useCallback(() => {
    position.isFollowing = true;
    position.anchor = null;
    // What was scrolled before does not count any more.
    seen.current = null;
    settle();
  }, [position, settle]);

  const stay = useCallback(() => {
    position.isFollowing = false;
    position.anchor = anchorIn(box.current!);
    arrive();
  }, [position, arrive]);

  const toQuestion = () => {
    const element = box.current!;
    const question = questionAbove(element, isAway(element, position));
    if (!question) return;
    element.scrollTop += question.getBoundingClientRect().top - element.getBoundingClientRect().top;
    stay();
  };

  const find = (item: number) =>
    said.current?.querySelector<HTMLElement>(`[data-item="${item}"]`) ?? null;
  useImperativeHandle(ref, () => ({
    toEnd,
    find,
    toItem: (item) => {
      const message = find(item);
      if (!message) return null;
      message.scrollIntoView({ block: "center" });
      stay();
      return message;
    },
  }), [toEnd, stay]);

  return (
    <div
      className="conversation"
      ref={box}
      onScroll={() => {
        if (!seen.current) return;
        takeScrolling();
        offerWays();
      }}
    >
      <BeforeUpdate onBeforeUpdate={beforeUpdate}>
        <div className={hasQuestionAbove ? "said has-way-back" : "said"} role="log" ref={said}>
          {children}
        </div>
      </BeforeUpdate>
      {(hasQuestionAbove || hasMoreBelow) && (
        <div className="ways-in-chat">
          <div>
            {hasQuestionAbove && (
              <button type="button" onClick={toQuestion}>
                <ArrowUp />Meine Frage
              </button>
            )}
            {hasMoreBelow && (
              <button type="button" onClick={toEnd}>
                <ArrowDown />Neueste
              </button>
            )}
          </div>
        </div>
      )}
    </div>
  );
}
