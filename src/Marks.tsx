import { X } from "lucide-react";
import type { ReactNode } from "react";
import type { MarkedPlace } from "./bindings.ts";
import { IconButton } from "./IconButton.tsx";
import type { OpenFile } from "./Items.tsx";
import { describePlace, type Marked } from "./places.ts";

/** The marked places above the message field. Their numbers stand on the pages too. */
export const MarksToSend = ({ places, onRemove }: Pick<Marked, "places" | "onRemove">) => (
  <Marks places={places}>
    {(place, number) => (
      <>
        <span title={place.path}>{describePlace(place)}</span>
        <IconButton
          icon={X}
          name="Entfernen"
          label={`Stelle ${number} entfernen`}
          onClick={() => onRemove(place)}
        />
      </>
    )}
  </Marks>
);

/** The places that belong to a message of the teacher. A click shows the page. */
export const MarksOfMessage = ({ places, onOpen }: { places: MarkedPlace[]; onOpen: OpenFile }) => (
  <Marks places={places}>
    {(place) =>
      onOpen === null ? <span>{describePlace(place)}</span> : (
        <button
          type="button"
          className="link"
          onClick={() => onOpen(place.path, place.page)}
        >
          {describePlace(place)}
        </button>
      )}
  </Marks>
);

function Marks({ places, children }: {
  places: MarkedPlace[];
  /** What stands beside the number of a place. */
  children: (place: MarkedPlace, number: number) => ReactNode;
}) {
  if (places.length === 0) return null;
  return (
    <ol className="marks" aria-label="Markierte Stellen">
      {places.map((place, index) => (
        <li key={index}>
          <b>{index + 1}</b>
          {children(place, index + 1)}
        </li>
      ))}
    </ol>
  );
}
