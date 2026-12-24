import { Brain, Scale } from "lucide-react";
import { useState } from "react";
import { Accounts, type AccountsProps, NoAccountsYet } from "./Accounts.tsx";
import type { Choice, Settings_Serialize as Settings } from "./bindings.ts";
import { ModelChoice } from "./ModelMenu.tsx";
import { type Access, startingChoice } from "./models.ts";

/** Everything that the teacher can set, in one place. */
export function SettingsPage(
  { accounts, accountsProblem, access, settings, onChoose, busy, onOpenNotes, onOpenLicences }: {
    /** Nothing until they are loaded. */
    accounts: AccountsProps | null;
    /** Why they cannot be loaded. */
    accountsProblem: string | null;
    access: Access;
    /** Nothing if they cannot be read. */
    settings: Settings | null;
    /** Stores what new chats work with. Returns why it was not stored. */
    onChoose: (choice: Choice) => Promise<string | null>;
    busy: boolean;
    onOpenNotes: () => void;
    onOpenLicences: () => void;
  },
) {
  const [problem, setProblem] = useState<string | null>(null);
  return (
    <div className="page settings">
      <h1>Einstellungen</h1>
      <section aria-labelledby="settings-ai">
        <h2 id="settings-ai">KI-Zugänge</h2>
        {accounts ? <Accounts {...accounts} /> : <NoAccountsYet problem={accountsProblem} />}
      </section>
      {settings && access.connected.length > 0 && (
        <section aria-labelledby="settings-model">
          <h2 id="settings-model">Modell und Gründlichkeit</h2>
          <p>
            Damit beginnt ein neuer Chat. In jedem Chat kannst du beides beim Nachrichtenfeld
            ändern.
          </p>
          <ModelChoice
            choice={startingChoice(settings.newChats, access)}
            access={access}
            onChoose={(choice) => void onChoose(choice).then(setProblem)}
          />
          {problem && <p role="alert">{problem}</p>}
        </section>
      )}
      <section aria-labelledby="settings-notes">
        <h2 id="settings-notes">Gedächtnis</h2>
        <p>Was sich der Agent über dich, deine Fächer und deine Klassen merkt.</p>
        <button type="button" onClick={onOpenNotes}>
          <Brain />Ansehen und ändern
        </button>
      </section>
      <section aria-labelledby="settings-licences">
        <h2 id="settings-licences">Lizenzen</h2>
        <p>
          Korrigio Agent ist freie Software. Die Liste nennt alle Programme, die darin stecken, mit
          ihren Lizenzen.
        </p>
        <button type="button" onClick={onOpenLicences} disabled={busy}>
          <Scale />Lizenzen ansehen
        </button>
      </section>
    </div>
  );
}
