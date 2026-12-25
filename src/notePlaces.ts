import { BookOpen, ListOrdered, type LucideIcon, UserRound, Users } from "lucide-react";
import type { Place } from "./bindings.ts";

/** What the lines of the memory are about. */
export const ICONS: Record<Place["kind"], LucideIcon> = {
  teacher: UserRound,
  subject: BookOpen,
  class: Users,
  series: ListOrdered,
};

export const keyOf = (place: Place) => JSON.stringify(place);

export function titleOf(place: Place, nameOfClass: string): string {
  switch (place.kind) {
    case "teacher":
      return "Über dich";
    case "subject":
      return `Fach ${place.name}`;
    case "class":
      return nameOfClass;
    case "series":
      return `Unterrichtssequenz „${place.name}“`;
  }
}
