import { Download } from "lucide-react";
import { useId, useState } from "react";
import { BarLink } from "./Bar.tsx";
import { Dialog, Wrong } from "./Dialog.tsx";
import { Markdown } from "./Items.tsx";
import type { NewVersion as Update } from "./useUpdate.ts";

/** Says in the bar that there is a newer version, and installs it when the teacher wants that. */
export function NewVersion({ update }: { update: Update }) {
  const { found, done, isInstalling, problem, install, forget } = update;
  const [isOpen, setIsOpen] = useState(false);
  const id = useId();
  const news = useId();
  if (found === null) return null;
  const close = () => {
    setIsOpen(false);
    forget();
  };
  return (
    <>
      <BarLink
        icon={<Download />}
        name="Neue Version verfügbar"
        isHere={false}
        onClick={() => setIsOpen(true)}
      />
      {isOpen && (
        <Dialog title={`Version ${found.version} installieren`} onClose={close}>
          <div className="question">
            <p>
              Die App lädt die neue Version, schließt sich und öffnet sich wieder. Deine Chats und
              Dateien bleiben, wie sie sind. Schicke vorher ab, was du gerade schreibst.
            </p>
            {found.notes !== null && (
              <section>
                <h3 id={news}>Das ist neu</h3>
                <div className="news" tabIndex={0} role="region" aria-labelledby={news}>
                  {/* Without sources no address in it can be opened. */}
                  <Markdown text={found.notes} sources={[]} onOpenLink={() => {}} />
                </div>
              </section>
            )}
            {isInstalling && (
              <div>
                <p id={id}>
                  {done === 100
                    ? "Die neue Version wird installiert."
                    : `Die neue Version wird geladen${done === null ? "." : `: ${done} %`}`}
                </p>
                <progress aria-labelledby={id} value={done ?? undefined} max={100} />
              </div>
            )}
            <Wrong message={problem} />
            <div className="actions">
              <button
                type="button"
                className="primary"
                disabled={isInstalling}
                onClick={() => void install()}
              >
                Jetzt installieren
              </button>
              <button type="button" onClick={close}>
                {isInstalling ? "Schließen" : "Später"}
              </button>
            </div>
          </div>
        </Dialog>
      )}
    </>
  );
}
