import type { Area, MarkedPlace } from "./bindings.ts";
import { nameOf } from "./Files.tsx";

/** So many places fit into one message, see `MAX_PLACES` in `src-tauri/src/agent/places.rs`. */
export const MAX_PLACES = 10;

/** All of a page, in the unit of `Area`. */
export const WHOLE = 1000;

/** The places that the teacher has marked for the next message of a chat. */
export type Marked = {
  places: MarkedPlace[];
  onRemove: (place: MarkedPlace) => void;
  /** These are on their way to the agent. */
  onSent: (places: MarkedPlace[]) => void;
  /** Their message did not go out and is in the message field again. */
  onReturned: (places: MarkedPlace[]) => void;
};

export const describePlace = ({ page, path }: MarkedPlace) => `Seite ${page} in „${nameOf(path)}“`;

/** Where an area is, for something that lies over the page. */
export const boxOf = ({ left, top, width, height }: Area) => ({
  left: `${left / 10}%`,
  top: `${top / 10}%`,
  width: `${width / 10}%`,
  height: `${height / 10}%`,
});
