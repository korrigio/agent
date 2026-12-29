/** A formula in the words with which a teacher reads it out, for the voice that reads answers aloud. */

import { parse, type Part, type Run } from "./copyFormula.ts";

const SIGNS = new Map(Object.entries({
  "+": "plus",
  "−": "minus",
  "-": "minus",
  "±": "plus minus",
  "∓": "minus plus",
  "⋅": "mal",
  "·": "mal",
  "×": "mal",
  "∗": "mal",
  ":": "geteilt durch",
  "÷": "geteilt durch",
  "/": "durch",
  "=": "gleich",
  "≠": "ungleich",
  "≈": "ungefähr gleich",
  "≙": "entspricht",
  "≡": "identisch gleich",
  "∼": "proportional zu",
  "∝": "proportional zu",
  "<": "kleiner als",
  ">": "größer als",
  "≤": "kleiner gleich",
  "≥": "größer gleich",
  "→": "nach",
  "⟶": "wird zu",
  "↦": "wird abgebildet auf",
  "⇒": "daraus folgt",
  "⟹": "daraus folgt",
  "⇔": "genau dann, wenn",
  "⟺": "genau dann, wenn",
  "⇌": "im Gleichgewicht mit",
  "∈": "Element von",
  "∉": "nicht Element von",
  "⊂": "Teilmenge von",
  "⊆": "Teilmenge von",
  "∪": "vereinigt mit",
  "∩": "geschnitten mit",
  "∖": "ohne",
  "∅": "leere Menge",
  "∀": "für alle",
  "∃": "es gibt",
  "∧": "und",
  "∨": "oder",
  "¬": "nicht",
  "∥": "parallel zu",
  "⊥": "senkrecht zu",
  "∠": "Winkel",
  "∞": "unendlich",
  "∂": "d",
  "∇": "Nabla",
  "%": "Prozent",
  "∘": "Grad",
  "°": "Grad",
  "′": "Strich",
  "!": "Fakultät",
  "…": "und so weiter",
  "⋯": "und so weiter",
  "(": "Klammer auf",
  ")": "Klammer zu",
  "[": "Klammer auf",
  "]": "Klammer zu",
  "{": "Klammer auf",
  "}": "Klammer zu",
  "∣": "Betragsstrich",
  "|": "Betragsstrich",
  ",": ",",
  ";": ",",
  ".": ",",
  "∑": "Summe",
  "∏": "Produkt",
  "∫": "Integral",
  "∬": "Doppelintegral",
  "∮": "Ringintegral",
}));

const NAMES = new Map(Object.entries({
  α: "alpha",
  β: "beta",
  γ: "gamma",
  δ: "delta",
  ε: "epsilon",
  ϵ: "epsilon",
  ζ: "zeta",
  η: "eta",
  θ: "theta",
  ϑ: "theta",
  κ: "kappa",
  λ: "lambda",
  μ: "mü",
  ν: "nü",
  ξ: "xi",
  π: "pi",
  ρ: "rho",
  σ: "sigma",
  τ: "tau",
  φ: "phi",
  ϕ: "phi",
  χ: "chi",
  ψ: "psi",
  ω: "omega",
  Γ: "Gamma",
  Δ: "Delta",
  Θ: "Theta",
  Λ: "Lambda",
  Σ: "Sigma",
  Φ: "Phi",
  Ψ: "Psi",
  Ω: "Omega",
  sin: "Sinus",
  cos: "Kosinus",
  tan: "Tangens",
  log: "Logarithmus",
  ln: "natürlicher Logarithmus",
  lg: "Zehnerlogarithmus",
  lim: "Limes",
  max: "Maximum",
  min: "Minimum",
}));

/** "drei viertel" and the like. */
const PARTS_OF_ONE = new Map(Object.entries({
  2: "halbe",
  3: "drittel",
  4: "viertel",
  5: "fünftel",
  6: "sechstel",
  7: "siebtel",
  8: "achtel",
  9: "neuntel",
  10: "zehntel",
  100: "hundertstel",
}));

export function spokenFormula(math: Element): string {
  const isReaction = math.querySelector("annotation")?.textContent.includes("\\ce{");
  const words = spoken(parse(math))
    // "f von x" is how everybody says it.
    .replace(
      /(?<![\p{L}\p{N}])([f-hF-H]|[f-hF-H] Strich) Klammer auf (\S+) Klammer zu/gu,
      "$1 von $2",
    )
    .replace(/\s+/g, " ").replace(/ ,/g, ",").trim();
  return isReaction ? words.replaceAll(" nach ", " wird zu ") : words;
}

const spoken = (parts: Part[]): string => parts.map(spokenPart).filter(Boolean).join(" ");

const spokenRun = ({ text, is }: Run): string => {
  if (is === "words") return text.trim();
  return (is === "sign" ? SIGNS.get(text) : NAMES.get(text)) ?? text;
};

function spokenPart(part: Part): string {
  switch (part.kind) {
    case "run":
      return spokenRun(part);
    case "scripts": {
      const base = spoken(part.base);
      const [below, above] = [spoken(part.below), spoken(part.above)];
      if (base === "Limes") return `Limes für ${below.replace(" nach ", " gegen ")} von`;
      // What stands above an arrow, and the charge of an ion.
      const isPlain = !part.isBeside || /^(\d+ )?(plus|minus)$|^(Strich ?)+$|^Grad$/.test(above);
      return [base, below, above && (isPlain ? above : `hoch ${above}`)].filter(Boolean).join(" ");
    }
    case "atom":
      return `${spoken(part.above)} ${spoken(part.below)} ${spokenPart(part.content)}`;
    case "big": {
      const [from, to] = [spoken(part.below), spoken(part.above)];
      const name = SIGNS.get(part.sign) ?? part.sign;
      return `${name}${from && ` von ${from}`}${to && ` bis ${to}`} über ${spoken(part.body)}`;
    }
    case "fraction": {
      const [above, below] = [spoken(part.above), spoken(part.below)];
      if (!part.hasLine) return `${above} über ${below}`;
      const name = PARTS_OF_ONE.get(below);
      if (name && /^\d+$/.test(above)) {
        return above === "1" ? `ein ${name.replace("halbe", "halb")}` : `${above} ${name}`;
      }
      if (part.above.length <= 1 && part.below.length <= 1) return `${above} durch ${below}`;
      return `Bruch mit Zähler ${above} und Nenner ${below},`;
    }
    case "root": {
      const degree = spoken(part.degree);
      const name = !degree ? "Wurzel" : degree === "3" ? "dritte Wurzel" : `${degree}-te Wurzel`;
      return `${name} aus ${spoken(part.content)}${part.content.length > 1 ? "," : ""}`;
    }
    case "fence": {
      const content = spoken(part.content);
      if (/^[|∣]$/.test(part.open)) {
        return `Betrag von ${content}${part.content.length > 1 ? "," : ""}`;
      }
      // Before several cases there is only one bracket.
      if (!part.open || !part.close) return content;
      return `Klammer auf ${content} Klammer zu`;
    }
    case "accent": {
      const base = spoken(part.base);
      // An arrow, a roof, a dot and two of them.
      if (part.sign === "\u20d7") return `Vektor ${base}`;
      const name = new Map([["\u0302", "Dach"], ["\u0307", "Punkt"], ["\u0308", "zwei Punkt"]]);
      return `${base} ${name.get(part.sign) ?? ""}`;
    }
    case "line": {
      const base = spoken(part.base);
      if (!part.isAbove) return base;
      if (/^\d+$/.test(base)) return `Periode ${base}`;
      return /^[A-Z] ?[A-Z]$/.test(base) ? `Strecke ${base}` : `${base} quer`;
    }
    case "brace":
      return spoken(part.base);
    case "box":
      return spoken(part.content);
    case "table":
      return part.rows.map((cells) => spoken(cells.flat())).join(", ");
  }
}
