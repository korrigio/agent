import { Brain, Scale } from "lucide-react";
import { Accounts, type AccountsProps } from "./Accounts.tsx";

/** Everything that the teacher can set, in one place. */
export function SettingsPage({ accounts, accountsProblem, busy, onOpenNotes, onOpenLicences }: {
  /** Nothing until they are loaded. */
  accounts: AccountsProps | null;
  /** Why they cannot be loaded. */
  accountsProblem: string | null;
  busy: boolean;
  onOpenNotes: () => void;
  onOpenLicences: () => void;
}) {
  return (
    <div className="page settings">
      <h1>Einstellungen</h1>
      <section aria-labelledby="settings-ai">
        <h2 id="settings-ai">KI-Zugänge</h2>
        {accounts
          ? <Accounts {...accounts} />
          : accountsProblem && <p role="alert">{accountsProblem}</p>}
      </section>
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
