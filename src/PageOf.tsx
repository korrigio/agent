import type { ReactNode } from "react";
import type { Area, DrawnPage, Unshown } from "./bindings.ts";
import { boxOf } from "./places.ts";

/** What is on a page: its picture, why there is none, or nothing yet. What lies over it comes as children. */
export function PageOf({ page, drawn, children }: {
  /** Counted from 1. */
  page: number;
  drawn: DrawnPage | Unshown | undefined;
  children?: ReactNode;
}) {
  return (
    <>
      {typeof drawn === "object" && (
        <img src={drawn.picture} alt={`Seite ${page}`} draggable={false} />
      )}
      {children}
      {typeof drawn === "object" && drawn.incomplete && <p>Auf dieser Seite fehlt hier etwas.</p>}
      {typeof drawn === "string" && (
        <p>
          Seite {page} {drawn === "tooLarge"
            ? "ist zu groß, um sie hier zu zeigen."
            : "lässt sich hier nicht zeigen."}
        </p>
      )}
    </>
  );
}

/** A frame around a part of a page. */
export function Frame({ area, number }: { area: Area; number?: number }) {
  return (
    <div className="frame" style={boxOf(area)}>
      {number !== undefined && <b>{number}</b>}
    </div>
  );
}
