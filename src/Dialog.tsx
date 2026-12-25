import { type ReactNode, useId, useLayoutEffect, useRef } from "react";

/** Something to fill in or to decide, over the page. */
export function Dialog({ title, onClose, children }: {
  title: string;
  onClose: () => void;
  children: ReactNode;
}) {
  const box = useRef<HTMLDialogElement>(null);
  const heading = useId();
  // Closing it also gives the keyboard back to where it was before.
  useLayoutEffect(() => {
    const dialog = box.current;
    dialog?.showModal();
    return () => dialog?.close();
  }, []);
  return (
    <dialog
      ref={box}
      className="dialog"
      aria-labelledby={heading}
      onCancel={(event) => {
        // It goes away together with what belongs to it.
        event.preventDefault();
        onClose();
      }}
    >
      <h2 id={heading}>{title}</h2>
      {children}
    </dialog>
  );
}

/** What is wrong with something that was entered. In a small window it would stand below the edge. */
export function Wrong({ message }: { message: string | null }) {
  return message && (
    <p
      role="alert"
      key={message}
      ref={(element) => {
        element?.scrollIntoView({ block: "nearest" });
      }}
    >
      {message}
    </p>
  );
}
