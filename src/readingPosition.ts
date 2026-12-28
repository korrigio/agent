/**
 * Where the teacher is in a chat: at its end, which the chat follows, or at a line that stays where it is on the screen,
 * whatever changes above or below it.
 *
 * Based on `transcriptPosition.ts` and `AiTranscriptFrame.tsx` in `src/components/panels/coach/` of ChessRiddle Studio,
 * Copyright (C) 2026 Felix Beck, GPL-3.0. Changed on 2026-12-26: lines are found by the elements that the text consists of,
 * the app keeps the positions, and any scrolling up ends the following, not only that of more than 24 px.
 */

/** A line of the chat and how far below the upper edge it is shown. */
type Anchor = {
  /** The place of its message among all items, as in `data-item`. */
  item: string;
  /** 0 is the message itself, n the nth paragraph or the like in it. */
  line: number;
  offset: number;
};

export type ReadingPosition = {
  isFollowing: boolean;
  /** The line at which a teacher is who is not at the end. */
  anchor: Anchor | null;
};

/** The position in this chat, which stays in the map from now on. A chat that is shown for the first time begins at its end. */
export function positionIn(positions: Map<number, ReadingPosition>, chat: number): ReadingPosition {
  const position = positions.get(chat) ?? { isFollowing: true, anchor: null };
  positions.set(chat, position);
  return position;
}

/** Whoever scrolls down to here has reached the end. Whoever scrolls up from the end leaves it at once. */
const NEAR_END = 24;
/** Places are whole pixels in some browsers, so one that is less than this beside an edge is at it. */
export const ROUNDING = 1;

/** Whether there is something below that the teacher has not chosen to go along with. */
export const isAway = (box: HTMLElement, { isFollowing }: ReadingPosition) =>
  !isFollowing && box.scrollHeight - box.scrollTop - box.clientHeight >= ROUNDING;

/** What the browser said about the scrolling when it was last looked at. */
export type Seen = { top: number; height: number; view: number };

export const see = (box: HTMLElement): Seen => ({
  top: box.scrollTop,
  height: box.scrollHeight,
  view: box.clientHeight,
});

/**
 * Takes what the teacher has scrolled since then into the position. The browser also moves a text that has become too short
 * for its place, which is not the teacher.
 */
export function applyScrolling(box: HTMLElement, position: ReadingPosition, seen: Seen) {
  const now = see(box);
  const moved = now.top - seen.top;
  const isResized = now.height !== seen.height || now.view !== seen.view;
  const furthest = now.height - now.view;
  if (isResized && furthest < seen.top && now.top >= furthest - ROUNDING) return;
  // Measured by the text that the teacher scrolled. It can have changed since.
  const left = seen.height - now.top - seen.view;
  position.isFollowing = left < ROUNDING || (moved > 0 && left <= NEAR_END);
  if (position.isFollowing) position.anchor = null;
  else if (isResized && position.anchor) position.anchor.offset -= moved;
  else position.anchor = anchorIn(box);
}

const LINES = "p, li, h1, h2, h3, h4, h5, h6, pre, tr, .formula.block";

const linesOf = (message: Element) => [message, ...message.querySelectorAll(LINES)];

/**
 * The line at which the teacher is: the first one that begins in view, or, where a single one fills it, the last one that
 * began above. Nothing in a chat without messages.
 */
export function anchorIn(box: HTMLElement): Anchor | null {
  const view = box.getBoundingClientRect();
  let above: Anchor | null = null;
  for (const message of box.querySelectorAll<HTMLElement>("[data-item]")) {
    if (message.getBoundingClientRect().bottom < view.top) continue;
    for (const [line, element] of linesOf(message).entries()) {
      const offset = element.getBoundingClientRect().top - view.top;
      const anchor = { item: message.dataset.item!, line, offset };
      if (offset >= view.height) return above ?? anchor;
      if (offset >= 0) return anchor;
      above = anchor;
    }
  }
  return above;
}

/**
 * How far the chat must be scrolled to show the line where the teacher had it. 0 when its message is gone. For a line that the
 * message does not have any more, its last one counts.
 */
export function shiftTo(box: HTMLElement, { item, line, offset }: Anchor): number {
  const message = box.querySelector(`[data-item="${item}"]`);
  if (!message) return 0;
  const lines = linesOf(message);
  const { top } = lines[Math.min(line, lines.length - 1)].getBoundingClientRect();
  return top - box.getBoundingClientRect().top - offset;
}

/**
 * The teacher's message that the shown answer belongs to, when it is out of view above. At the end this is the last one,
 * further up the one before the upper edge.
 */
export function questionAbove(box: HTMLElement, away: boolean): Element | null {
  const edge = box.getBoundingClientRect().top + ROUNDING;
  const questions = [...box.querySelectorAll(".teacher[data-item]")];
  const question = away
    ? questions.findLast((one) => one.getBoundingClientRect().top <= edge)
    : questions.at(-1);
  return question && question.getBoundingClientRect().bottom <= edge ? question : null;
}
