import { MessageSquare } from "lucide-react";
import type { Class_Serialize as Class } from "./bindings.ts";
import { ofKind, WORDS } from "./classKind.ts";
import { type Choosable, ListMenu } from "./ListMenu.tsx";

/** What is chosen where both a class and an area are possible, and what the list says without one. */
export const labelsOf = (classes: Class[]) =>
  ofKind("area", classes).length > 0
    ? { label: "Klasse oder Bereich:", choose: "Klasse oder Bereich wählen" }
    : { label: "Klasse:", choose: "Klasse wählen" };

/** Shows the chosen class. A click opens the list of all, first the classes and then the areas. */
export function ClassMenu({ label, classes, classId, none, canBeNone = false, onChoose }: {
  /** What is chosen here, for screen readers. The chosen class follows it. */
  label: string;
  classes: Class[];
  classId: number | null;
  /** What the button says without a class. */
  none: string;
  /** This is one of the choices as well. */
  canBeNone?: boolean;
  onChoose: (classId: number | null) => void;
}) {
  const icon = canBeNone ? MessageSquare : WORDS.class.icon;
  const without: Choosable<number | null> = { value: null, name: none, icon, isApart: true };
  const line = ({ id, name, kind }: Class) => ({ value: id, name, icon: WORDS[kind].icon });
  const known = ofKind("class", classes).map(line);
  const areas = ofKind("area", classes).map((area, index) => ({
    ...line(area),
    isApart: index === 0 && known.length > 0,
  }));
  const options = [...known, ...areas];
  return (
    <ListMenu
      label={label}
      options={canBeNone ? [without, ...options] : options}
      chosen={classId}
      none={{ name: none, icon }}
      onChoose={onChoose}
    />
  );
}
