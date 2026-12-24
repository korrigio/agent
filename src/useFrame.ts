import { type KeyboardEvent, type PointerEvent, useState } from "react";
import type { Area } from "./bindings.ts";
import { WHOLE } from "./places.ts";

type Point = { x: number; y: number };

/** A frame that is just being drawn. */
type Drag = { page: number; from: Point; to: Point };

/** With a smaller frame, the teacher has only clicked. Like everything here in thousandths of the page. */
const CLICK = 10;
/** Around a click. */
const AROUND = 50;

const within = (value: number) => Math.min(Math.max(Math.round(value), 0), WHOLE);

/** The place of the mouse on the page, whatever size the page has at the moment. */
function pointOn(page: Element, { clientX, clientY }: PointerEvent): Point {
  const { left, top, width, height } = page.getBoundingClientRect();
  return {
    x: within((clientX - left) / (width || 1) * WHOLE),
    y: within((clientY - top) / (height || 1) * WHOLE),
  };
}

function areaOf({ from, to }: Drag, around = 0): Area {
  const [left, top] = [Math.min(from.x, to.x) - around, Math.min(from.y, to.y) - around].map(
    within,
  );
  const [right, bottom] = [Math.max(from.x, to.x) + around, Math.max(from.y, to.y) + around]
    .map(within);
  return { left, top, width: right - left, height: bottom - top };
}

/**
 * Lets the teacher draw a frame on a page, with the mouse, a pen or a finger. A click marks a small part around it, and Enter
 * the whole page. The pages are elements with `data-page`.
 */
export function useFrame({ page, onMark, onEnd }: {
  /** The page that the teacher sees, for the keyboard. */
  page: () => number;
  onMark: (page: number, area: Area) => void;
  onEnd: () => void;
}) {
  const [drag, setDrag] = useState<Drag | null>(null);

  const pageAt = (event: PointerEvent) => (event.target as Element).closest("[data-page]");
  const handlers = {
    onPointerDown: (event: PointerEvent) => {
      const target = pageAt(event);
      if (!target || event.button !== 0) return;
      event.preventDefault();
      event.currentTarget.setPointerCapture(event.pointerId);
      const from = pointOn(target, event);
      setDrag({ page: Number(target.getAttribute("data-page")), from, to: from });
    },
    onPointerMove: (event: PointerEvent) => {
      if (!drag) return;
      // The mouse can be on another page by now, but the frame stays on the first one.
      const target = event.currentTarget.querySelector(`[data-page="${drag.page}"]`);
      if (target) setDrag({ ...drag, to: pointOn(target, event) });
    },
    onPointerUp: () => {
      if (!drag) return;
      const area = areaOf(drag);
      const isClick = area.width < CLICK && area.height < CLICK;
      onMark(drag.page, isClick ? areaOf(drag, AROUND) : area);
      setDrag(null);
    },
    onPointerCancel: () => setDrag(null),
  };
  const onKeyDown = (event: KeyboardEvent) => {
    if (event.key === "Escape") {
      if (drag) setDrag(null);
      else onEnd();
    }
    if (event.key === "Enter") {
      event.preventDefault();
      onMark(page(), { left: 0, top: 0, width: WHOLE, height: WHOLE });
    }
  };
  return { drawn: drag && { page: drag.page, area: areaOf(drag) }, handlers, onKeyDown };
}
