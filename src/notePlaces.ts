import { BookOpen, type LucideIcon, UserRound } from "lucide-react";
import type { ClassKind, Place } from "./bindings.ts";
import { WORDS } from "./classKind.ts";

/** What the lines of the memory are about, for a place in a class or in an area. */
export function iconOf(place: Place, kind: ClassKind): LucideIcon {
  switch (place.kind) {
    case "teacher":
      return UserRound;
    case "subject":
      return BookOpen;
    case "class":
      return WORDS[kind].icon;
    case "series":
      return WORDS[kind].part.icon;
  }
}

export const keyOf = (place: Place) => JSON.stringify(place);

export function titleOf(place: Place, nameOfClass: string, kind: ClassKind): string {
  switch (place.kind) {
    case "teacher":
      return "Über dich";
    case "subject":
      return `Fach ${place.name}`;
    case "class":
      return nameOfClass;
    case "series":
      return `${WORDS[kind].part.one} „${place.name}“`;
  }
}
