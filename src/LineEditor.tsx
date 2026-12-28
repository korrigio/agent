import { Check } from "lucide-react";
import type { FormEvent, ReactNode } from "react";
import { useUnfinished } from "./useUnfinished.ts";

/** One line that the teacher writes. */
export function LineEditor(
  { label, text, maxLength, busy, placeholder, children, onChange, onSave, onCancel }: {
    label: string;
    text: string;
    maxLength: number;
    busy: boolean;
    placeholder?: string;
    /** More buttons. */
    children?: ReactNode;
    onChange: (text: string) => void;
    onSave: () => void;
    /** Nothing if there is nothing to go back to. */
    onCancel: (() => void) | null;
  },
) {
  useUnfinished(text.trim() !== "");
  const save = (event: FormEvent) => {
    event.preventDefault();
    onSave();
  };
  return (
    <form className="line-editor" onSubmit={save}>
      <label>
        {label}
        <input
          value={text}
          maxLength={maxLength}
          placeholder={placeholder}
          autoFocus={onCancel !== null}
          onChange={(event) => onChange(event.target.value)}
        />
      </label>
      <button type="submit" className="primary" disabled={busy || text.trim() === ""}>
        <Check />Speichern
      </button>
      {onCancel && <button type="button" onClick={onCancel}>Abbrechen</button>}
      {children}
    </form>
  );
}
