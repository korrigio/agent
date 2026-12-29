import { createContext, useContext } from "react";
import type { Colour } from "./bindings.ts";

/** The colours of the classes by their number. */
export const ClassColours = createContext<ReadonlyMap<number, Colour>>(new Map());

/** All colours with their names, as the teacher sees them side by side. How they look is in `style.css`. */
export const COLOURS: Record<Colour, string> = {
  blue: "Blau",
  sky: "Hellblau",
  teal: "Türkis",
  green: "Grün",
  lime: "Hellgrün",
  yellow: "Gelb",
  orange: "Orange",
  red: "Rot",
  pink: "Rosa",
  violet: "Violett",
  brown: "Braun",
  grey: "Grau",
};

/** The colour of a class. It only helps the eye, so what stands beside it always names the class too, in the calendar and in a tab to screen readers and with the mouse. */
export function ClassDot({ classId }: {
  /** Without a class there is nothing. */
  classId: number | null;
}) {
  const colours = useContext(ClassColours);
  const colour = classId === null ? undefined : colours.get(classId);
  return colour ? <Dot colour={colour} /> : null;
}

export const Dot = ({ colour }: { colour: Colour }) => (
  <span className={`class-dot ${colour}`} aria-hidden />
);
