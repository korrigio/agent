import { Brain, Scale } from "lucide-react";
import { useId, useState } from "react";
import { Accounts, type AccountsProps, NoAccountsYet } from "./Accounts.tsx";
import type { Settings_Serialize as Settings, Wording } from "./bindings.ts";
import { ModelChoice, Option } from "./ModelMenu.tsx";
import { type Access, startingChoice } from "./models.ts";
import { SpeechModel } from "./Speak.tsx";
import type { Speech } from "./useSpeech.ts";

const WORDINGS: Record<Wording, string> = {
  short: "die Schüler",
  both: "die Schülerinnen und Schüler",
  colon: "die Schüler:innen",
};

/** Everything that the teacher can set, in one place. */
export function SettingsPage(
  {
    accounts,
    accountsProblem,
    access,
    settings,
    onChange,
    speech,
    busy,
    onOpenNotes,
    onOpenLicences,
  }: {
    /** Nothing until they are loaded. */
    accounts: AccountsProps | null;
    /** Why they cannot be loaded. */
    accountsProblem: string | null;
    access: Access;
    /** Nothing if they cannot be read. */
    settings: Settings | null;
    /** Stores what the teacher changes. Returns why it was not stored. */
    onChange: (changed: Partial<Settings>) => Promise<string | null>;
    speech: Speech;
    busy: boolean;
    onOpenNotes: () => void;
    onOpenLicences: () => void;
  },
) {
  const group = useId();
  /** Why the last change was not stored, beside what was changed. */
  const [problem, setProblem] = useState<{ of: keyof Settings; text: string } | null>(null);
  const change = async (of: keyof Settings, changed: Partial<Settings>) => {
    const text = await onChange(changed);
    setProblem(text === null ? null : { of, text });
  };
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
            onChoose={(choice) => void change("newChats", { newChats: choice })}
          />
          {problem?.of === "newChats" && <p role="alert">{problem.text}</p>}
        </section>
      )}
      {settings && (
        <section aria-labelledby="settings-wording">
          <h2 id="settings-wording">Schreibweise</h2>
          <p>
            So nennt der Agent Gruppen von Personen, im Chat und in neuen Texten. Eine Änderung gilt
            ab deiner nächsten Nachricht.
          </p>
          <div className="options">
            <fieldset aria-labelledby="settings-wording">
              {(Object.keys(WORDINGS) as Wording[]).map((wording) => (
                <Option
                  key={wording}
                  group={group}
                  name={WORDINGS[wording]}
                  isChosen={wording === settings.wording}
                  onChoose={() => void change("wording", { wording })}
                />
              ))}
            </fieldset>
          </div>
          {problem?.of === "wording" && <p role="alert">{problem.text}</p>}
        </section>
      )}
      {settings && (
        <section aria-labelledby="settings-messages">
          <h2 id="settings-messages">Meldungen des Computers</h2>
          <p>
            Wenn du gerade etwas anderes machst, sagt dir dein Computer, dass der Agent fertig ist,
            eine Frage hat oder nicht weiterkommt. Die Meldung nennt nur den Namen des Chats.
          </p>
          <div className="options">
            <label>
              <input
                type="checkbox"
                checked={!settings.silent}
                onChange={() => void change("silent", { silent: !settings.silent })}
              />
              <span>Meldungen zeigen</span>
            </label>
          </div>
          {problem?.of === "silent" && <p role="alert">{problem.text}</p>}
        </section>
      )}
      <section aria-labelledby="settings-speech">
        <h2 id="settings-speech">Sprechen statt tippen</h2>
        <SpeechModel speech={speech} />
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
