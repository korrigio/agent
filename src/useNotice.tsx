import { type ReactNode, useEffect, useRef, useState } from "react";
import { Notice } from "./Accounts.tsx";
import type { Service } from "./bindings.ts";
import type { Access } from "./models.ts";

/** The services of which the teacher has read where their content goes. */
export type Noticed = { services: Service[]; onRead: (service: Service) => void };

/**
 * Everything that sends content to a service asks here before. If the teacher has not read yet where it goes, the notice
 * takes the place of the message field until they agree or cancel.
 */
export function useNotice({ services, onRead }: Noticed, access: Access): {
  mayGoTo: (service: Service) => Promise<boolean>;
  notice: ReactNode;
} {
  const [asked, setAsked] = useState<
    { service: Service; answer: (agrees: boolean) => void } | null
  >(null);

  /** Answers what waits, if something does. */
  const answerOpen = useRef((_agrees: boolean) => {});
  // Whoever goes to another tab without an answer has not agreed. A page that is only hidden keeps its state, so the notice has to
  // go as well.
  useEffect(() => () => {
    answerOpen.current(false);
    setAsked(null);
  }, []);

  const mayGoTo = (service: Service) =>
    services.includes(service) ? Promise.resolve(true) : new Promise<boolean>((answer) => {
      answerOpen.current = answer;
      setAsked({ service, answer });
    });

  const close = (agrees: boolean) => {
    if (!asked) return;
    if (agrees) onRead(asked.service);
    setAsked(null);
    asked.answer(agrees);
  };
  return {
    mayGoTo,
    notice: asked && (
      <Notice
        service={asked.service}
        free={asked.service === "gemini" && access.freeGemini}
        own={access.own}
        onRead={() => close(true)}
        onCancel={() => close(false)}
      />
    ),
  };
}
