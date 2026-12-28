import type { AiProblem, Choice, Effort, Model, Service } from "./bindings.ts";

/** Every model with its service, its name and what speaks for it. */
export const MODELS: Record<Model, { service: Service; name: string; about: string }> = {
  astra: { service: "chatGpt", name: "GPT-6.3 Astra", about: "Empfohlen" },
  sol: {
    service: "chatGpt",
    name: "GPT-6.2 Sol",
    about: "Verbraucht weniger von deinem Abo",
  },
  helium: { service: "gemini", name: "Gemini Helium", about: "Empfohlen" },
  neon: { service: "gemini", name: "Gemini 4 Neon", about: "Stärker, kostet aber mehr" },
};

/**
 * Every level with its name and what it costs, so that nobody takes the fast one for the best one. Where a level stands
 * without the others, `full` says both.
 */
export const EFFORTS: Record<Effort, { name: string; about: string; full: string }> = {
  fast: { name: "Schnell", about: "Weniger gründlich", full: "Schnell, weniger gründlich" },
  balanced: { name: "Ausgewogen", about: "Empfohlen", full: "Ausgewogen" },
  thorough: { name: "Gründlich", about: "Dauert länger", full: "Gründlich, dauert länger" },
};

/** What the teacher can use at the moment. */
export type Access = {
  /** The connected services. */
  connected: Service[];
  /** Gemini is used with Google's free plan, which has only one model. */
  freeGemini: boolean;
};

export const serviceOf = ({ model }: Choice): Service => MODELS[model].service;

export const describe = ({ model, effort }: Choice) =>
  `${MODELS[model].name} · ${EFFORTS[effort].full}`;

export const isSame = (a: Choice, b: Choice) => a.model === b.model && a.effort === b.effort;

/** The models of the connected services, for each of them the recommended one first. */
export function offered({ connected, freeGemini }: Access): Model[] {
  const models = Object.keys(MODELS) as Model[];
  return models.filter((model) =>
    connected.includes(MODELS[model].service) && !(model === "neon" && freeGemini)
  );
}

/** What speaks for a model, or what it lacks. */
export const aboutModel = (model: Model, { freeGemini }: Access) =>
  model === "helium" && freeGemini
    ? "Kostenloser Zugang, ohne Suche im Internet"
    : MODELS[model].about;

/** What a new chat works with: what the teacher wants, or with the same thoroughness what is recommended. */
export function startingChoice(wanted: Choice | null | undefined, access: Access): Choice {
  const models = offered(access);
  if (wanted && models.includes(wanted.model)) return wanted;
  return { model: models[0], effort: wanted?.effort ?? "balanced" };
}

/** Problems with one service that the other one does not have. */
const OTHER_HELPS: AiProblem[] = [
  "limitReached",
  "creditsUsedUp",
  "rateLimited",
  "overloaded",
  "keyRejected",
  "notEligible",
  "signInAgain",
  "notConnected",
  "modelUnavailable",
  "billingNeeded",
];
const SAME_SERVICE_HELPS: AiProblem[] = ["modelUnavailable", "billingNeeded"];

/** The recommended model of the other service, if it is connected. */
export function otherService(choice: Choice, access: Access): Choice[] {
  const others = offered(access).filter((model) => MODELS[model].service !== serviceOf(choice));
  return others.slice(0, 1).map((model) => ({ ...choice, model }));
}

/** With what a chat can go on after a problem, and which service could be connected for it. */
export function waysOut(
  problem: AiProblem,
  choice: Choice,
  access: Access,
): { choices: Choice[]; connect: Service | null } {
  if (problem === "effortUnavailable") {
    const lower: Effort[] = choice.effort === "thorough"
      ? ["balanced", "fast"]
      : [choice.effort === "balanced" ? "fast" : "balanced"];
    return { choices: lower.map((effort) => ({ ...choice, effort })), connect: null };
  }
  if (!OTHER_HELPS.includes(problem)) return { choices: [], connect: null };
  const same = SAME_SERVICE_HELPS.includes(problem)
    ? offered(access).filter((model) =>
      model !== choice.model && MODELS[model].service === serviceOf(choice)
    )
    : [];
  const other: Service = serviceOf(choice) === "gemini" ? "chatGpt" : "gemini";
  // A disturbance passes sooner than an account is set up.
  const canConnect = problem !== "overloaded" && !access.connected.includes(other);
  return {
    choices: [...same.map((model) => ({ ...choice, model })), ...otherService(choice, access)],
    connect: canConnect ? other : null,
  };
}
