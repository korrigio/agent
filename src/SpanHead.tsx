import { ChevronLeft, ChevronRight } from "lucide-react";
import type { ReactNode } from "react";
import { IconButton } from "./IconButton.tsx";

/** The head of a month, a week or a school year. The arrows stand before the dates, whose length would move them. */
export function SpanHead({ id, unit, dates, onMove, onToday, children }: {
  id: string;
  unit: "Monat" | "Woche" | "Schuljahr";
  dates: ReactNode;
  onMove: (by: 1 | -1) => void;
  onToday: () => void;
  /** The buttons behind the dates. */
  children: ReactNode;
}) {
  return (
    <div className="span-head">
      <IconButton icon={ChevronLeft} name={`${unit} davor`} onClick={() => onMove(-1)} />
      <IconButton icon={ChevronRight} name={`${unit} danach`} onClick={() => onMove(1)} />
      <button type="button" onClick={onToday}>Heute</button>
      <h2 id={id} aria-live="polite">{dates}</h2>
      {children}
    </div>
  );
}
