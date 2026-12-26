import { Trash2 } from "lucide-react";
import type { ReactNode } from "react";

/** Asks before something goes that does not come back, and says what goes with it. */
export function DeleteQuestion({ name, busy, onDelete, onKeep, children }: {
  /** What the button does, for example "Chat löschen". */
  name: string;
  busy: boolean;
  onDelete: () => void;
  onKeep: () => void;
  children: ReactNode;
}) {
  return (
    <div role="alert">
      <p>{children}</p>
      <div className="actions">
        <button type="button" className="danger" onClick={onDelete} disabled={busy}>
          <Trash2 />
          {name}
        </button>
        {/* Being focused, it also scrolls the question into view. */}
        <button type="button" onClick={onKeep} autoFocus>Behalten</button>
      </div>
    </div>
  );
}
