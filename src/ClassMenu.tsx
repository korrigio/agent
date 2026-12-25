import { MessageSquare, Users } from "lucide-react";
import type { Class_Serialize as Class } from "./bindings.ts";
import { type Choosable, ListMenu } from "./ListMenu.tsx";

/** Shows the chosen class. A click opens the list of all. */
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
  const icon = canBeNone ? MessageSquare : Users;
  const without: Choosable<number | null> = { value: null, name: none, icon, isApart: true };
  const options = classes.map(({ id, name }) => ({ value: id, name, icon: Users }));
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
