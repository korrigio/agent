import { Cpu, LoaderCircle, Plug, Search } from "lucide-react";
import { type FormEvent, useState } from "react";
import { commands, type OwnModel, type OwnServer } from "./bindings.ts";
import { ListMenu } from "./ListMenu.tsx";
import { ask, explainAi } from "./problems.ts";

/** See `MIN_CONTEXT` in `src-tauri/src/ai/own.rs`. */
const MIN_CONTEXT = 32_000;
/** More is a slip of the keyboard. */
const MAX_CONTEXT = 10_000_000;

const number = new Intl.NumberFormat("de");

/** The address belongs to this computer. The model can run somewhere else nevertheless. */
function isHere(address: string): boolean {
  const { hostname } = new URL(address);
  return hostname === "localhost" || hostname === "[::1]" || hostname.startsWith("127.");
}

/** Where the teacher's content goes with their own model, and what they have to know about it. */
export function AboutOwnModel({ own }: { own: OwnModel }) {
  const { address, pictures } = own;
  return (
    <>
      <p>
        {isHere(address)
          ? "Diese Adresse gehört zu deinem Computer. Ob das Modell auch dort rechnet, entscheidet das Programm, in dem es läuft."
          : "Wer diesen Server betreibt, kann alles lesen, was dorthin geht."}
        {!isHere(address) && address.startsWith("http://") &&
          " Die Verbindung ist nicht verschlüsselt. Nutze sie nur in einem Netz, dem du vertraust."}
      </p>
      <p>
        Im Internet suchen kann der Agent mit einem eigenen Modell nicht. {!pictures &&
          "Dieses Modell sieht auch keine Bilder. Fotos, gescannte Seiten und das Aussehen fertiger Dokumente kann der Agent damit nicht prüfen."}
      </p>
    </>
  );
}

/** Which model is connected. */
export function OwnModelInUse({ own }: { own: OwnModel }) {
  return (
    <>
      <p>
        {own.model} auf {own.address}, liest bis zu {number.format(own.context)} Token.
      </p>
      <AboutOwnModel own={own} />
    </>
  );
}

/** Asks for the address, then for one of the models that are there. */
export function OwnModelForm({ busy, onConnect }: {
  /** Something is going on with an account, also here. */
  busy: boolean;
  onConnect: (server: OwnServer, model: string, context: number) => Promise<void>;
}) {
  const [server, setServer] = useState<OwnServer>({ address: "", key: "" });
  /** The models on this server, as soon as it has answered. */
  const [models, setModels] = useState<string[] | null>(null);
  const [model, setModel] = useState("");
  const [context, setContext] = useState(`${MIN_CONTEXT}`);
  const [isSearching, setIsSearching] = useState(false);
  const [isTrying, setIsTrying] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);

  const change = (changed: Partial<OwnServer>) => {
    setServer({ ...server, ...changed });
    setModels(null);
    setModel("");
    setProblem(null);
  };

  const search = async () => {
    setIsSearching(true);
    setProblem(null);
    const result = await ask(commands.ownModels(server), explainAi);
    setIsSearching(false);
    if ("message" in result) return setProblem(result.message);
    setModels(result.data);
    setModel(result.data.length === 1 ? result.data[0] : "");
  };

  const submit = async (event: FormEvent) => {
    event.preventDefault();
    if (!models) return await search();
    setIsTrying(true);
    await onConnect(server, model, tokens);
    setIsTrying(false);
  };

  const isWaiting = isSearching || isTrying;
  const tokens = Number(context);
  const isLength = Number.isInteger(tokens) && tokens >= MIN_CONTEXT && tokens <= MAX_CONTEXT;
  return (
    <form onSubmit={submit}>
      <p>
        Für alle, die sich damit auskennen: Verbinde ein Modell, das bei dir, an deiner Schule oder
        bei einem Anbieter läuft, zum Beispiel mit Ollama oder LM Studio. Das ist experimentell. Wie
        gut der Agent arbeitet, hängt stark vom Modell ab.
      </p>
      <label>
        Adresse des Servers
        <input
          value={server.address}
          placeholder="http://localhost:11434/v1"
          spellCheck={false}
          autoComplete="off"
          disabled={isWaiting}
          onChange={(event) => change({ address: event.target.value })}
        />
      </label>
      <label>
        Schlüssel, falls der Server einen verlangt
        <input
          type="password"
          autoComplete="off"
          value={server.key}
          disabled={isWaiting}
          onChange={(event) => change({ key: event.target.value })}
        />
      </label>
      {models && (
        <>
          {models.length > 0
            ? (
              <div className="own-model">
                <span>Modell</span>
                <ListMenu
                  label="Modell"
                  options={models.map((name) => ({ value: name, name, icon: Cpu }))}
                  chosen={model}
                  none={{ name: "Modell wählen", icon: Cpu }}
                  onChoose={setModel}
                />
              </div>
            )
            : (
              <label>
                Der Server nennt keine Modelle. Name des Modells
                <input
                  value={model}
                  spellCheck={false}
                  disabled={isWaiting}
                  onChange={(event) => setModel(event.target.value)}
                />
              </label>
            )}
          <label>
            Kontextlänge in Token
            <input
              type="number"
              min={MIN_CONTEXT}
              max={MAX_CONTEXT}
              step={1}
              value={context}
              disabled={isWaiting}
              onChange={(event) => setContext(event.target.value)}
            />
          </label>
          <p>
            So viel liest das Modell auf einmal. Der Agent braucht mindestens{" "}
            {number.format(MIN_CONTEXT)}{" "}
            Token, mehr ist besser. Stelle auf deinem Server mindestens denselben Wert ein. Bei
            Ollama heißt er „Context length“ und ist oft zu klein.
          </p>
        </>
      )}
      {isTrying && (
        <p role="status">
          Die App probiert aus, ob das Modell genug lesen und Werkzeuge benutzen kann. Auf deinem
          eigenen Computer dauert das vielleicht einige Minuten.
        </p>
      )}
      {problem && <p role="alert">{problem}</p>}
      <div className="actions">
        {models
          ? (
            <button
              type="submit"
              className="primary"
              disabled={busy || isWaiting || model.trim() === "" || !isLength}
            >
              {isTrying ? <LoaderCircle /> : <Plug />}Ausprobieren und verbinden
            </button>
          )
          : (
            <button
              type="submit"
              className="primary"
              disabled={busy || isWaiting || server.address.trim() === ""}
            >
              {isSearching ? <LoaderCircle /> : <Search />}Modelle suchen
            </button>
          )}
        {isTrying && (
          <button type="button" onClick={() => commands.cancelConnecting()}>Abbrechen</button>
        )}
      </div>
    </form>
  );
}
