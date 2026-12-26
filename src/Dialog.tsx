import { type ReactNode, useEffect, useId, useLayoutEffect, useRef } from "react";

/** Something to fill in or to decide, over the page. */
export function Dialog({ title, onClose, isUnseen = false, children }: {
  title: string;
  onClose: () => void;
  /** For a moment only the page below can be seen. */
  isUnseen?: boolean;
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
      className={isUnseen ? "dialog unseen" : "dialog"}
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

/** What went wrong. In a small window or on a long page it would often stand outside the visible part. */
export function Wrong({ message }: { message: string | null }) {
  const shown = useRef<HTMLParagraphElement>(null);
  // Only when it is new: the teacher can already be writing somewhere else.
  useEffect(() => void shown.current?.scrollIntoView({ block: "nearest" }), [message]);
  // A new element for each message, so that screen readers read it out.
  return message && <p role="alert" key={message} ref={shown}>{message}</p>;
}
