import { useCallback, useEffect, useLayoutEffect, useReducer, useRef, useState } from "react";
import { type Area, commands, type DrawnPage, type Unshown } from "./bindings.ts";
import { Frame, PageOf } from "./PageOf.tsx";
import { ask, explain } from "./problems.ts";
import { useFrame } from "./useFrame.ts";

/** The app draws at most so many pages in one call, see `DRAWN_AT_ONCE` in `src-tauri/src/agent/show.rs`. */
const AT_ONCE = 5;
/** Pages before and after the visible ones that are drawn as well. */
const BESIDE = 2;
/** Pictures of pages further away than this are dropped. */
const FAR = 30;

/** A marked place on one of the pages. */
export type Mark = { page: number; area: Area; number: number };

/** Where the teacher is in a document. It outlives the panel, so that a tab is as they left it. */
export type DocumentPlace = {
  /** The page at the upper edge, counted from 1. */
  page: number;
  /** The part of it that is above the edge. */
  above: number;
  /** The step of `ZOOMS` in `DocumentView.tsx`. */
  zoom: number;
};

/** What is known about a page. */
type Page = {
  /** The version of the document from which it was drawn. */
  version: string;
  /** The picture, or why there is none. */
  drawn: DrawnPage | Unshown;
};

/**
 * The pages of a document. Every one has its place from the beginning, and only those that the teacher sees get a picture,
 * so that a long document is there at once.
 */
export function Pages({ name, version, sizes, zoom, start, place, marks, marking, onPage }: {
  name: string;
  version: string;
  /** Width and height of every page. */
  sizes: [number, number][];
  /** The width of a page, as a part of the width of the panel. */
  zoom: number;
  /** Goes to this page, counted from 1. Another object means that it is wanted again. */
  start?: { page?: number };
  /** Kept up to date here. */
  place: DocumentPlace;
  marks: Mark[];
  /** The teacher marks places. */
  marking: { onMark: (page: number, area: Area) => void; onEnd: () => void } | null;
  /** The teacher sees this page, counted from 1. */
  onPage: (page: number) => void;
}) {
  const box = useRef<HTMLDivElement>(null);
  const list = useRef<HTMLOListElement>(null);
  /** Pages of an older version stay until the new ones are there. */
  const [pages] = useState(() => new Map<number, Page>());
  const [, redraw] = useReducer((count: number) => count + 1, 0);
  const visible = useRef(new Set<number>());
  const drawing = useRef(false);
  /** Something among several pages could not be drawn. From then on each one is drawn alone. */
  const alone = useRef<string | null>(null);
  const now = useRef({ version, count: sizes.length });
  now.current = { version, count: sizes.length };

  /** The next pages that need a picture: first those that the teacher sees. */
  const missing = useCallback((): [number, number] | null => {
    if (visible.current.size === 0) return null;
    const { version, count } = now.current;
    const [first, last] = [Math.min(...visible.current), Math.max(...visible.current)];
    const isMissing = (page: number) => pages.get(page)?.version !== version;
    const [from, to] = [Math.max(first - BESIDE, 1), Math.min(last + BESIDE, count)];
    const near = Array.from({ length: to - from + 1 }, (_, index) => from + index);
    const start = near.find((page) => page >= first && page <= last && isMissing(page)) ??
      near.find(isMissing);
    if (start === undefined) return null;
    let end = start;
    const most = alone.current === version ? 1 : AT_ONCE;
    while (end < to && end - start + 1 < most && isMissing(end + 1)) end += 1;
    return [start, end];
  }, [pages]);

  /** One call after the other, so that the agent never waits for more than one of them. */
  const draw = useCallback(async () => {
    if (drawing.current) return;
    drawing.current = true;
    for (let next = missing(); next; next = missing()) {
      const [first, last] = next;
      const { version } = now.current;
      const result = await ask(commands.drawPages(version, first, last), explain);
      // The document has changed, or the teacher has left it.
      if (now.current.version !== version) continue;
      if ("data" in result && result.data === null) break;
      const done = "data" in result ? result.data : null;
      if (done?.kind === "pages") {
        for (const drawn of done.value) pages.set(drawn.page, { version, drawn });
      }
      if (done?.kind === "nothing" && done.value !== "appFault" && last > first) {
        alone.current = version;
        continue;
      }
      const reason = done?.kind === "nothing" ? done.value : "appFault";
      for (let page = first; page <= last; page += 1) {
        if (pages.get(page)?.version !== version) pages.set(page, { version, drawn: reason });
      }
      const seen = [...visible.current];
      for (const page of pages.keys()) {
        const isFar = seen.every((one) => Math.abs(one - page) > FAR);
        if ((isFar && seen.length > 0) || page > now.current.count) pages.delete(page);
      }
      redraw();
    }
    drawing.current = false;
  }, [missing, pages]);

  useEffect(() => {
    const seen = visible.current;
    seen.clear();
    const observer = new IntersectionObserver((entries) => {
      for (const { target, isIntersecting } of entries) {
        const page = Number((target as HTMLElement).dataset.page);
        if (isIntersecting) seen.add(page);
        else seen.delete(page);
      }
      void draw();
    }, { root: box.current });
    for (const page of list.current?.children ?? []) observer.observe(page);
    return () => observer.disconnect();
  }, [sizes.length, draw]);

  useEffect(() => void draw(), [version, draw]);

  const onScroll = () => {
    const [top, all] = [box.current?.scrollTop ?? 0, list.current?.children ?? []];
    // The first page that ends below the upper edge.
    let [from, to] = [0, all.length - 1];
    while (from < to) {
      const middle = Math.floor((from + to) / 2);
      const { offsetTop, offsetHeight } = all[middle] as HTMLElement;
      if (offsetTop + offsetHeight > top) to = middle;
      else from = middle + 1;
    }
    const at = all[from] as HTMLElement | undefined;
    if (!at) return;
    place.page = from + 1;
    place.above = (top - at.offsetTop) / (at.offsetHeight || 1);
    onPage(from + 1);
  };
  const goBack = useCallback(() => {
    const all = list.current?.children;
    const { page, above } = place;
    const at = all?.[Math.min(page, all.length) - 1] as HTMLElement | undefined;
    if (at && box.current) box.current.scrollTop = at.offsetTop + above * at.offsetHeight;
  }, [place]);
  useLayoutEffect(() => {
    if (start?.page) Object.assign(place, { page: start.page, above: 0 });
    goBack();
  }, [start, place, goBack]);
  useLayoutEffect(goBack, [zoom, sizes, goBack]);
  useEffect(() => {
    const observer = new ResizeObserver(goBack);
    if (box.current) observer.observe(box.current);
    return () => observer.disconnect();
  }, [goBack]);

  const frame = useFrame({
    page: () => place.page,
    onMark: (page, area) => marking?.onMark(page, area),
    onEnd: () => marking?.onEnd(),
  });
  const beingDrawn = marking && frame.drawn;

  return (
    <div
      className="pages"
      ref={box}
      onScroll={onScroll}
      onKeyDown={marking ? frame.onKeyDown : undefined}
      tabIndex={0}
      role="region"
      aria-label={`Seiten von ${name}`}
    >
      <ol
        ref={list}
        className={marking ? "marking" : undefined}
        style={{ width: `${zoom * 100}%` }}
        {...(marking ? frame.handlers : {})}
      >
        {sizes.map(([width, height], index) => {
          const page = index + 1;
          const drawn = pages.get(page)?.drawn;
          return (
            <li
              key={page}
              className="paper"
              data-page={page}
              style={{ aspectRatio: `${width} / ${height}` }}
            >
              <PageOf page={page} drawn={drawn}>
                {marks.filter((mark) => mark.page === page).map(({ area, number }) => (
                  <Frame key={number} area={area} number={number} />
                ))}
                {beingDrawn?.page === page && <Frame area={beingDrawn.area} />}
              </PageOf>
            </li>
          );
        })}
      </ol>
    </div>
  );
}
