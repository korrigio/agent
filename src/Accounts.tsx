import { Channel } from "@tauri-apps/api/core";
import { CircleCheck, ExternalLink, LogIn, Plug, RotateCcw, Unplug } from "lucide-react";
import { type FormEvent, type ReactNode, useCallback, useEffect, useRef, useState } from "react";
import {
  type Account_Serialize as Account,
  type Accounts_Serialize as AccountsOfTeacher,
  type AiProblem,
  commands,
  type OwnModel,
  type OwnServer,
  type Page,
  type Service,
  type SignInCode,
} from "./bindings.ts";
import { AboutOwnModel, OwnModelForm, OwnModelInUse } from "./OwnModel.tsx";
import { ask, explainAi, openPage } from "./problems.ts";

export const NAMES: Record<Service, string> = {
  chatGpt: "ChatGPT",
  gemini: "Google Gemini",
  grok: "Grok",
  own: "Eigenes Modell",
};

/** What goes to the AI service in a chat that belongs to no class. */
export const FROM_ALL_CLASSES =
  "In einem Chat ohne Klasse gehören dazu die Namen, Termine, Stunden und Schuljahrespläne aller deiner Klassen und Bereiche und " +
  "alles, was du zu erledigen hast, aber keine Dateien daraus und nichts, was er sich über sie gemerkt hat.";

/** The same after "mit". */
export const WITH: Record<Service, string> = { ...NAMES, own: "deinem eigenen Modell" };

/** Where the service shows how much is left, because it does not tell the app. ChatGPT has the settings for apps there too. */
export const USAGE: Record<Service, Page | null> = {
  chatGpt: "chatGptUsage",
  gemini: "geminiUsage",
  grok: null,
  own: null,
};

/** What the teacher reads below one service. */
type Message = { service: Service; text: string; settings?: boolean };

/** A sign-in that waits for the browser. Only Grok has a code. */
type SignIn = { service: Service; address: string | null; code?: string };

/** After the service did not confirm that the sign-in has ended there as well. Grok shows nowhere which apps are signed in. */
const NOT_CONFIRMED: Partial<Record<Service, Omit<Message, "service">>> = {
  chatGpt: {
    text: "Hier ist ChatGPT getrennt, aber OpenAI hat das nicht bestätigt. Entferne " +
      "Korrigio Agent auch in den Einstellungen von ChatGPT.",
    settings: true,
  },
  grok: {
    text:
      "Hier ist Grok getrennt, aber der Anbieter hat das nicht bestätigt. Vielleicht gilt die " +
      "Anmeldung dort noch eine Zeit lang.",
  },
};

/** The accounts as the app knows them, and how to read them again. */
export function useAccounts() {
  const [accounts, setAccounts] = useState<AccountsOfTeacher | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const started = useRef(0);
  const ended = useRef(0);
  /** Reads them again, after something has changed. */
  const renew = useCallback(async () => {
    const turn = ++started.current;
    const result = await ask(commands.aiAccounts(), explainAi);
    ended.current++;
    // What was read before the change does not count any more.
    if (turn !== started.current) return;
    if ("message" in result) return setProblem(result.message);
    setProblem(null);
    setAccounts(result.data);
  }, []);
  /** The same when nothing is known to have changed: the computer does not ask for a password twice. */
  const look = useCallback(() => {
    if (started.current === ended.current) void renew();
  }, [renew]);
  return { accounts, problem, renew, look };
}

export type AccountsProps = {
  accounts: AccountsOfTeacher;
  /** Why they may be out of date. */
  problem: string | null;
  /** Reads the accounts again. */
  onChange: () => Promise<void>;
  /** A service was connected that was not connected before. */
  onConnected: (service: Service, free: boolean) => void;
};

/** Stands where the accounts are needed until they are loaded. The computer can ask for a password before that. */
export function NoAccountsYet({ problem }: {
  /** Why they cannot be loaded. */
  problem: string | null;
}) {
  if (problem) return <p role="alert">{problem}</p>;
  return (
    <p role="status" className="late">
      Korrigio Agent wartet auf den Passwortspeicher deines Computers. Dort liegt dein Zugang zur
      KI. Fragt dein Computer nach einem Passwort, dann gib es ein.
    </p>
  );
}

/** Takes the place of a chat as long as no AI is connected. */
export function Connect(props: AccountsProps) {
  return (
    <div className="page">
      <h2>Verbinde eine KI</h2>
      <Accounts {...props} />
    </div>
  );
}

/** Where the teacher connects and disconnects their AI accounts. */
export function Accounts({ accounts, problem, onChange, onConnected }: AccountsProps) {
  const [busy, setBusy] = useState(false);
  const [message, setMessage] = useState<Message | null>(null);
  const [signIn, setSignIn] = useState<SignIn | null>(null);
  const [key, setKey] = useState("");

  async function run(service: Service, action: () => Promise<Omit<Message, "service"> | null>) {
    setBusy(true);
    setMessage(null);
    const answer = await action();
    await onChange();
    setMessage(answer && { service, ...answer });
    setBusy(false);
  }

  const connect = async (
    service: Service,
    command: () => ReturnType<
      | typeof commands.connectGemini
      | typeof commands.signInChatgpt
      | typeof commands.signInGrok
      | typeof commands.connectOwn
    >,
  ) => {
    let isNew = false;
    let free = false;
    await run(service, async () => {
      const result = await ask<Account | null, AiProblem>(command(), explainAi);
      if ("message" in result) return result.message ? { text: result.message } : null;
      if (service === "gemini") setKey("");
      isNew = accounts[service].state === "notConnected";
      free = result.data?.state === "connected" && result.data.free;
      return null;
    });
    // Only now the accounts say which own model it is.
    if (isNew) onConnected(service, free);
  };

  const signInWithChatGpt = async () => {
    setSignIn({ service: "chatGpt", address: null });
    const channel = new Channel<string>((address) => setSignIn({ service: "chatGpt", address }));
    await connect("chatGpt", () => commands.signInChatgpt(channel));
    setSignIn(null);
  };

  const signInWithGrok = async () => {
    setSignIn({ service: "grok", address: null });
    const channel = new Channel<SignInCode>((shown) => setSignIn({ service: "grok", ...shown }));
    await connect("grok", () => commands.signInGrok(channel));
    setSignIn(null);
  };

  const connectGemini = (event: FormEvent) => {
    event.preventDefault();
    void connect("gemini", () => commands.connectGemini(key));
  };

  const connectOwn = (server: OwnServer, model: string, context: number) =>
    connect("own", () => commands.connectOwn(server, model, context));

  const disconnect = (service: Service) =>
    run(service, async () => {
      const result = await ask(commands.disconnectAi(service), explainAi);
      if ("message" in result) return { text: result.message };
      return result.data ? null : NOT_CONFIRMED[service] ?? null;
    });

  const open = async (service: Service, page: Page) => {
    const text = await openPage(page);
    if (text) setMessage({ service, text });
  };

  const usage = (service: Service) => {
    const page = USAGE[service];
    return page ? () => open(service, page) : undefined;
  };

  const card = (service: Service, whenNotConnected: ReactNode, details?: ReactNode) => (
    <section className="account" aria-label={NAMES[service]}>
      <h3>{NAMES[service]}</h3>
      <State
        account={accounts[service]}
        busy={busy}
        whenNotConnected={whenNotConnected}
        details={details}
        onShowUsage={usage(service)}
        onDisconnect={() =>
          disconnect(service)}
        onRetry={() =>
          run(service, () => Promise.resolve(null))}
      />
      {message?.service === service && (
        <div role="alert">
          <p>{message.text}</p>
          {message.settings && (
            <button
              type="button"
              onClick={usage("chatGpt")}
            >
              <ExternalLink />Einstellungen öffnen
            </button>
          )}
        </div>
      )}
    </section>
  );

  return (
    <>
      {problem && <p role="alert">{problem}</p>}
      <p>
        Korrigio Agent arbeitet mit ChatGPT oder mit Google Gemini. Ein Zugang reicht. Du kannst
        auch Grok oder ein eigenes Modell verbinden. Beides ist experimentell.
      </p>
      {card(
        "chatGpt",
        signIn?.service === "chatGpt"
          ? (
            <WaitForBrowser address={signIn.address}>
              <p role="status">
                Melde dich im Browser an und erlaube Korrigio Agent, dein Abo zu nutzen. Danach geht
                es hier weiter.
              </p>
            </WaitForBrowser>
          )
          : (
            <>
              <p>
                Du nutzt dein eigenes ChatGPT-Konto. Dafür brauchst du ein bezahltes Abo, zum
                Beispiel Plus oder Pro.
              </p>
              <button
                type="button"
                className="primary"
                onClick={signInWithChatGpt}
                disabled={busy}
              >
                <LogIn />Weiter mit ChatGPT
              </button>
            </>
          ),
      )}
      {card(
        "gemini",
        <form onSubmit={connectGemini}>
          <p>
            Du brauchst einen Schlüssel von Google. Zum Ausprobieren reicht ein kostenloser. Damit
            kann der Agent nicht im Internet suchen, und es gibt ein Tageslimit.
          </p>
          <p>
            Mehr geht mit einem Google-Konto, in dem die Abrechnung eingerichtet ist. Google rechnet
            dann nach Verbrauch ab.
          </p>
          <label>
            Gemini-Schlüssel
            <input
              type="password"
              autoComplete="off"
              value={key}
              onChange={(event) => setKey(event.target.value)}
            />
          </label>
          <div className="actions">
            <button type="submit" className="primary" disabled={busy || key.trim() === ""}>
              <Plug />Verbinden
            </button>
            <button type="button" onClick={() => open("gemini", "geminiKeys")}>
              <ExternalLink />Schlüssel bei Google erstellen
            </button>
          </div>
        </form>,
      )}
      {card(
        "grok",
        signIn?.service === "grok"
          ? (
            <WaitForBrowser address={signIn.address}>
              <p role="status">
                Melde dich im Browser bei Grok an und erlaube den Zugriff. Auf der Seite steht „Grok
                Build“, so heißt das Programm des Anbieters. Danach geht es hier weiter.
              </p>
              {signIn.code && (
                <p>
                  Dein Code: <strong className="sign-in-code">{signIn.code}</strong>{" "}
                  Erlaube den Zugriff nur, wenn im Browser derselbe steht.
                </p>
              )}
            </WaitForBrowser>
          )
          : (
            <>
              <p>
                Du nutzt dein eigenes Grok-Konto. Dafür brauchst du ein bezahltes Abo, zum Beispiel
                SuperGrok oder X Premium+.
              </p>
              <p>
                Das ist experimentell: Der Anbieter hat diese App nicht eigens zugelassen, und die
                Verbindung kann jederzeit ausfallen.
              </p>
              <button type="button" onClick={signInWithGrok} disabled={busy}>
                <LogIn />Weiter mit Grok
              </button>
            </>
          ),
      )}
      {card(
        "own",
        <details>
          <summary>Eigenes Modell einrichten</summary>
          <OwnModelForm busy={busy} onConnect={connectOwn} />
        </details>,
        accounts.ownModel && <OwnModelInUse own={accounts.ownModel} />,
      )}
    </>
  );
}

/** Stands in the place of the button as long as the teacher has to do something in the browser. */
function WaitForBrowser({ address, children }: {
  /** Nothing until the sign-in has begun. */
  address: string | null;
  children: ReactNode;
}) {
  return (
    <>
      {children}
      {address && (
        <label>
          Kein Browser offen? Kopiere diese Adresse in deinen Browser.
          <input readOnly value={address} onFocus={(event) => event.target.select()} />
        </label>
      )}
      <button type="button" onClick={() => commands.cancelConnecting()}>Abbrechen</button>
    </>
  );
}

/** Tells how it is with one account and offers what can be done. */
function State({ account, busy, whenNotConnected, details, onShowUsage, onDisconnect, onRetry }: {
  account: Account;
  busy: boolean;
  whenNotConnected: ReactNode;
  /** What there is to know about it when it is connected. */
  details?: ReactNode;
  /** Not for a service that does not show it. */
  onShowUsage?: () => void;
  onDisconnect: () => void;
  onRetry: () => void;
}) {
  const disconnect = (label: string) => (
    <button type="button" onClick={onDisconnect} disabled={busy}>
      <Unplug />
      {label}
    </button>
  );
  switch (account.state) {
    case "notConnected":
      return whenNotConnected;
    case "connected":
      return (
        <>
          <p className="connected">
            <CircleCheck />
            <span>{account.email ? `Verbunden als ${account.email}.` : "Verbunden."}</span>
          </p>
          {account.free && (
            <p>
              Du nutzt den kostenlosen Zugang, ohne Suche im Internet und mit einem Tageslimit. Hast
              du bei Google die Abrechnung eingerichtet? Dann trenne den Schlüssel und verbinde ihn
              noch einmal.
            </p>
          )}
          {details}
          <div className="actions">
            {onShowUsage && (
              <button type="button" onClick={onShowUsage}>
                <ExternalLink />Verbrauch ansehen
              </button>
            )}
            {disconnect("Trennen")}
          </div>
        </>
      );
    case "expired":
      return (
        <>
          <p>
            Deine Anmeldung{account.email && ` als ${account.email}`}{" "}
            ist abgelaufen. Melde dich noch einmal an.
          </p>
          {whenNotConnected}
          {disconnect("Trennen")}
        </>
      );
    case "unreadable":
      return (
        <>
          <p>
            Der gespeicherte Zugang lässt sich nicht lesen. Entsperre den Passwortspeicher deines
            Computers und versuche es noch einmal. Wenn das nicht hilft, entferne den Zugang und
            verbinde ihn neu.
          </p>
          <div className="actions">
            <button type="button" onClick={onRetry} disabled={busy}>
              <RotateCcw />Noch einmal versuchen
            </button>
            {disconnect("Zugang entfernen")}
          </div>
        </>
      );
  }
}

/** What the teacher has to know about Grok. Its terms were read on 2027-01-02. */
function AboutGrok() {
  const [problem, setProblem] = useState<string | null>(null);
  return (
    <>
      <p>
        Der Agent verbraucht dabei dein Grok-Abo. Die Verbindung ist experimentell und kann
        jederzeit ausfallen.
      </p>
      <p>
        Der Anbieter darf mit deinen Inhalten seine KI trainieren, solange du das nicht
        ausschaltest. Den Schalter findest du auf grok.com in den Einstellungen unter „Data“, er
        heißt „Improve the Model“. Ob er auch für andere Apps gilt, sagt der Anbieter nicht. In
        seinen Bedingungen lässt er sich außerdem weitreichende Rechte an deinen Inhalten geben.
      </p>
      <button type="button" onClick={async () => setProblem(await openPage("grok"))}>
        <ExternalLink />grok.com öffnen
      </button>
      {problem && <p role="alert">{problem}</p>}
    </>
  );
}

/** Says once where the teacher's content goes. */
export function Notice({ service, free, own, onRead, onCancel }: {
  service: Service;
  /** Google's free plan. */
  free: boolean;
  own: OwnModel | null;
  onRead: () => void;
  /** Something waits for the answer. Otherwise the service was just connected. */
  onCancel?: () => void;
}) {
  const heading = useRef<HTMLHeadingElement>(null);
  const receiver: Record<Service, string> = {
    chatGpt: "OpenAI",
    gemini: "Google",
    grok: "SpaceXSI, den Anbieter von Grok",
    own: own?.address ?? "deinen Server",
  };
  // It comes in place of what the teacher just used, and is read from its beginning.
  useEffect(() => heading.current?.focus(), []);
  return (
    <section className="page notice" aria-label="Hinweis">
      <h2 ref={heading} tabIndex={-1}>
        {onCancel ? `Bevor es mit ${WITH[service]} losgeht` : `${NAMES[service]} ist verbunden`}
      </h2>
      <p>
        Was der Agent für eine Aufgabe braucht, geht an {receiver[service]}:{" "}
        {free || service === "own"
          ? "deine Nachrichten, die Inhalte der Dateien, die er dafür öffnet, was er sich über dich und die Klasse oder den Bereich gemerkt hat, die Termine daraus, was du dafür zu erledigen hast, die Stunden der Klasse aus deinem Kalender mit dem, was du über sie schreibst, und dein Plan für ihr Schuljahr."
          : "deine Nachrichten, die Inhalte der Dateien, die er dafür öffnet, was er sich über dich und die Klasse oder den Bereich gemerkt hat, die Termine daraus, was du dafür zu erledigen hast, die Stunden der Klasse aus deinem Kalender mit dem, was du über sie schreibst, dein Plan für ihr Schuljahr und seine Suchanfragen im Internet."}
        {" "}
        {FROM_ALL_CLASSES}
      </p>
      {free
        ? (
          <>
            <p>
              Du nutzt den kostenlosen Zugang von Google. Damit kann der Agent nicht im Internet
              suchen, und es gibt ein Tageslimit. Für eine ganze Unterrichtsstunde reicht das
              vielleicht nicht.
            </p>
            <p>
              Mehr bekommst du mit ChatGPT oder wenn du bei Google die Abrechnung einrichtest.
            </p>
          </>
        )
        : service === "own"
        ? own && <AboutOwnModel own={own} />
        : service === "grok"
        ? <AboutGrok />
        : (
          <p>
            {service === "chatGpt"
              ? "Der Agent verbraucht dabei dein ChatGPT-Abo."
              : "Google berechnet dir, was der Agent verbraucht."}
          </p>
        )}
      <p>Sucht der Agent freie Bilder, gehen die Suchwörter an Wikimedia Commons.</p>
      <div className="actions">
        <button type="button" className="primary" onClick={onRead}>
          Verstanden
        </button>
        {onCancel && <button type="button" onClick={onCancel}>Abbrechen</button>}
      </div>
    </section>
  );
}
