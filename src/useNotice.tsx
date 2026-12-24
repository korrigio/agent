import { type ReactNode, useState } from "react";
import { Notice } from "./Accounts.tsx";
import type { Service } from "./bindings.ts";

/** The services of which the teacher has read where their content goes. */
export type Noticed = { services: Service[]; onRead: (service: Service) => void };

/**
 * Everything that sends content to a service asks here before. If the teacher has not read yet where it goes, the notice
 * takes the place of the message field until they agree or cancel.
 */
export function useNotice({ services, onRead }: Noticed, freeGemini: boolean): {
  mayGoTo: (service: Service) => Promise<boolean>;
  notice: ReactNode;
} {
  const [asked, setAsked] = useState<
    { service: Service; answer: (agrees: boolean) => void } | null
  >(null);

  const mayGoTo = (service: Service) =>
    services.includes(service)
      ? Promise.resolve(true)
      : new Promise<boolean>((answer) => setAsked({ service, answer }));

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
        free={asked.service === "gemini" && freeGemini}
        onRead={() => close(true)}
        onCancel={() => close(false)}
      />
    ),
  };
}
