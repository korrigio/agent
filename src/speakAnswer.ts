/**
 * An answer as the voice says it, sentence by sentence. Like `copyAnswer.ts` it reads what the window shows, so each sentence
 * knows its place there.
 *
 * The way of taking a text apart is based on `src/utils/coach/answerSpeech.ts` of ChessRiddle Studio, Copyright (C) 2026 Felix
 * Beck, GPL-3.0. Changed on 2026-12-29: from the page instead of Markdown, in German and for teaching.
 */

import type { Sentence } from "./bindings.ts";
import { BLOCKS } from "./copyAnswer.ts";
import { spokenFormula } from "./spokenFormula.ts";

export type SpokenSentence = Sentence & { place: Range };

/** The silence after something, in milliseconds. */
const PAUSES = { sentence: 250, item: 350, paragraph: 600, heading: 700 };
/** Shorter sentences begin sooner. A longer one is cut. */
const LONGEST = 400;
/** More than an hour of speech. */
const MOST = 2_000;

/** What they mean, because the voice would spell them. */
const ABBREVIATIONS: [short: string, spoken: string][] = [
  ["z. B.", "zum Beispiel"],
  ["d. h.", "das heißt"],
  ["u. a.", "unter anderem"],
  ["o. Ä.", "oder Ähnliches"],
  ["u. Ä.", "und Ähnliches"],
  ["i. d. R.", "in der Regel"],
  ["v. a.", "vor allem"],
  ["bzw.", "beziehungsweise"],
  ["usw.", "und so weiter"],
  ["etc.", "et cetera"],
  ["ca.", "circa"],
  ["vgl.", "vergleiche"],
  ["ggf.", "gegebenenfalls"],
  ["evtl.", "eventuell"],
  ["inkl.", "inklusive"],
  ["max.", "maximal"],
  ["mind.", "mindestens"],
  ["Min.", "Minuten"],
  ["Std.", "Stunden"],
  ["Sek.", "Sekunden"],
  ["Nr.", "Nummer"],
  ["Kl.", "Klasse"],
  ["Abb.", "Abbildung"],
  ["Aufg.", "Aufgabe"],
  ["Kap.", "Kapitel"],
  ["Jh.", "Jahrhundert"],
  ["Dr.", "Doktor"],
  ["SuS", "Schülerinnen und Schüler"],
  ["LuL", "Lehrerinnen und Lehrer"],
];
const spaced = (short: string) => short.replaceAll(".", "\\.").replaceAll(" ", "\\s?");
const SHORT = ABBREVIATIONS.map(([short, spoken]) =>
  [new RegExp(`(?<![\\p{L}\\p{N}])${spaced(short)}(?!\\p{L})`, "gu"), spoken] as const
);
/** No sentence ends behind them, behind a single letter or behind a number like in "18. Januar". */
const GOES_ON = new RegExp(
  `(?<![\\p{L}\\p{N}])(\\p{L}\\.|\\d{1,2}\\.|${
    ABBREVIATIONS.filter(([short]) => short.endsWith(".")).map(([short]) => spaced(short)).join("|")
  })$`,
  "u",
);

const FILES = new Map(Object.entries({
  docx: "Word-Datei",
  pptx: "PowerPoint-Datei",
  xlsx: "Excel-Datei",
  pdf: "PDF",
  zip: "ZIP-Datei",
  png: "Bild",
  jpg: "Bild",
  jpeg: "Bild",
}));
const FILE = new RegExp(`([\\p{L}\\p{N}_-]+)\\.(${[...FILES.keys()].join("|")})(?!\\p{L})`, "giu");

const PREFIXES = new Map([["k", "Kilo"], ["d", "Dezi"], ["c", "Zenti"], ["m", "Milli"], ["", ""]]);
/** Behind a number and a space. "8g" is a class, and in a formula, 2 l is no volume. */
const UNITS = new Map(Object.entries({
  km: "Kilometer",
  m: "Meter",
  cm: "Zentimeter",
  mm: "Millimeter",
  kg: "Kilogramm",
  g: "Gramm",
  mg: "Milligramm",
  l: "Liter",
  ml: "Milliliter",
  h: "Stunden",
  min: "Minuten",
  s: "Sekunden",
}));
const UNIT = new RegExp(`(\\d) (${[...UNITS.keys()].join("|")})(?![\\p{L}\\p{N}/²³])`, "gu");
/** Between the words of a formula, so that its letters are not taken for units. */
const IN_FORMULA = "\u2009";
const POWERS = "⁰¹²³⁴⁵⁶⁷⁸⁹";
const INDICES = "₀₁₂₃₄₅₆₇₈₉";
const digits = (text: string, signs: string) =>
  [...text].map((sign) => signs.indexOf(sign)).join("");
/** "9:30" as somebody says it. */
const clock = (hour: string, minute: string) =>
  `${Number(hour)} Uhr${minute === "00" ? "" : ` ${Number(minute)}`}`;

/** A part of an answer in the words that the voice says. Empty if there is nothing to say. */
export function inWords(text: string): string {
  let words = text
    .replace(/https?:\/\/(?:www\.)?([^/\s)]+)[^\s)]*/g, "$1")
    .replace(
      FILE,
      (_, name: string, ending: string) =>
        `${name.replace(/[_-]+/g, " ")}, ${FILES.get(ending.toLowerCase())}`,
    )
    .replace(/[\p{Extended_Pictographic}\u{1F3FB}-\u{1F3FF}\u200d\ufe0f☐☑]/gu, "");
  for (const [short, spoken] of SHORT) words = words.replace(short, spoken);
  words = words
    .replace(/(?<![\p{L}\p{N}])S\.\s?(?=\d)/gu, "Seite ")
    .replace(/(\p{Ll})[:*_](in|innen)(?!\p{L})/gu, "$1 $2")
    // Times come before ranges, because one can stand between two of them.
    .replace(
      /(\d{1,2})[:.](\d\d)\s?(?:[–-]|bis)\s?(\d{1,2})[:.](\d\d)\sUhr/g,
      (_, ...[h1, m1, h2, m2]: string[]) => `${clock(h1!, m1!)} bis ${clock(h2!, m2!)}`,
    )
    .replace(/(\d{1,2})[:.](\d\d)\sUhr/g, (_, hour: string, minute: string) => clock(hour, minute))
    .replace(/(\d[.%]?)\s?–\s?(?=\d)/g, "$1 bis ")
    .replace(/(?<![\p{L}\d.-])(\d+)-(?=\d+(?![\d-]))/gu, "$1 bis ")
    .replace(/(?<![\p{L}])([kdcm]?)m([²³])/gu, (_, prefix: string, power: string) => {
      const unit = `${PREFIXES.get(prefix)}meter`.replace(
        /^\p{L}/u,
        (letter) => letter.toLowerCase(),
      );
      return ` ${power === "²" ? "Quadrat" : "Kubik"}${unit}`;
    })
    .replace(/(\d)\s?km\/h(?!\p{L})/gu, "$1 Kilometer pro Stunde")
    .replace(/(\d)\s?m\/s(?!\p{L})/gu, "$1 Meter pro Sekunde")
    .replace(UNIT, (_, digit: string, unit: string) => `${digit} ${UNITS.get(unit)}`)
    .replace(/°\s?C(?!\p{L})/gu, " Grad Celsius")
    .replace(/°/g, " Grad ")
    .replace(/[⁰¹²³⁴⁵⁶⁷⁸⁹]+/g, (power) => ` hoch ${digits(power, POWERS)} `)
    .replace(/[₀-₉]+/g, (index) => ` ${digits(index, INDICES)} `)
    .replace(/(?<=^|[\s(])[−-](?=\d)/g, "minus ")
    .replace(/(\d)\s+[:÷]\s+(?=\d)/g, "$1 geteilt durch ")
    .replace(/\s[·×⋅]\s/g, " mal ")
    .replace(/\s−\s/g, " minus ")
    .replace(/\s*=\s*/g, " gleich ")
    .replace(/\s*≈\s*/g, " ungefähr ")
    .replace(/\s*≤\s*/g, " kleiner gleich ")
    .replace(/\s*≥\s*/g, " größer gleich ")
    .replace(/\s<\s/g, " kleiner als ")
    .replace(/\s>\s/g, " größer als ")
    .replace(/&/g, " und ")
    .replace(/\s*(?:→|⇒|➔|->|=>)\s*/g, ", dann ")
    .replace(/\s*[—–]\s*|\s+-\s+/g, ", ")
    .replace(/(\p{L})\/(?=\p{L})/gu, "$1, ")
    .replace(/[„“”"»«‚‘*_#|~<>\\]/g, " ")
    .replace(/\s+/g, " ")
    .replace(/ (?=[,.;:!?)])/g, "")
    .replace(/,(?:\s*,)+/g, ",")
    .replace(/^[\s,;:.)]+/, "")
    .trim();
  return /[\p{L}\p{N}]/u.test(words) ? words : "";
}

/** A piece of a line, and what stands for it in the page: a part of a text or a whole element. */
type Piece = { text: string; node: Node };

/** Where the sentences of a text begin and end. */
function cut(text: string): [start: number, end: number][] {
  const ends: number[] = [];
  let start = 0;
  for (const { index, 0: gap } of text.matchAll(/(?<=[.!?…][)“”"»]*)\s+/g)) {
    const sentence = text.slice(start, index);
    const next = text[index + gap.length] ?? "";
    if (GOES_ON.test(sentence) || /\p{Ll}/u.test(next)) continue;
    ends.push(start = index + gap.length);
  }
  ends.push(text.length);
  const parts: [number, number][] = [];
  let begin = 0;
  for (const end of ends) {
    while (end - begin > LONGEST) {
      const beginning = text.slice(begin, begin + LONGEST).replaceAll(IN_FORMULA, " ");
      const comma = beginning.lastIndexOf(", ");
      const space = comma > LONGEST / 2 ? comma + 1 : beginning.lastIndexOf(" ");
      const length = space > 0 ? space + 1 : LONGEST;
      parts.push([begin, begin + length]);
      begin += length;
    }
    if (end > begin) parts.push([begin, end]);
    begin = end;
  }
  return parts;
}

/** Everything of an answer that can be said. `answer` is what `Markdown` in `Items.tsx` has shown. */
export function sentencesOf(answer: Element): SpokenSentence[] {
  const sentences: SpokenSentence[] = [];
  let paragraph = 0;

  /** Says a line. `lead` stands before it only for the ear. */
  const say = (pieces: Piece[], pause: number, lead = "") => {
    const text = pieces.map((piece) => piece.text).join("");
    const parts = cut(text).flatMap(([start, end]) => {
      const words = inWords(text.slice(start, end));
      return words ? [{ words, place: placeOf(pieces, start, end) }] : [];
    });
    parts.forEach(({ words, place }, index) => {
      const isLast = index === parts.length - 1;
      const whole = index === 0 ? lead + words : words;
      sentences.push({
        // Without a sign at its end, the voice stops in the middle of its melody.
        text: /[.!?…:]$/.test(whole) ? whole : `${whole.replace(/[,;]$/, "")}.`,
        pause: isLast ? pause : PAUSES.sentence,
        paragraph,
        place,
      });
    });
  };

  /** Goes through everything in it, in lines and blocks. `lead` is said before the first line. */
  const walk = (container: Element, pause: number, lead = "") => {
    let line: Piece[] = [];
    const endLine = () => {
      const before = sentences.length;
      say(line, pause, lead);
      if (sentences.length > before) lead = "";
      line = [];
    };
    for (const node of container.childNodes) {
      if (!(node instanceof Element)) line.push(...piecesOf(node));
      else if (node.localName === "br") endLine();
      else if (node.matches(BLOCKS)) {
        endLine();
        const before = sentences.length;
        sayBlock(node, pause, lead);
        if (sentences.length > before) lead = "";
      } else line.push(...piecesOf(node));
    }
    endLine();
  };

  const sayBlock = (block: Element, pause: number, lead: string) => {
    switch (block.localName) {
      case "ul":
      case "ol": {
        const first = block instanceof HTMLOListElement ? block.start : null;
        [...block.children].forEach((item, index) =>
          walk(item, PAUSES.item, first === null ? lead : `${first + index}, `)
        );
        return;
      }
      case "table":
        return sayTable(block);
      case "pre":
        return say([{ text: "Hier steht Programmcode.", node: block }], pause, lead);
      case "hr":
        return;
      default:
        if (block.matches(".formula")) return say(piecesOf(block), pause, lead);
        return walk(block, /^h\d$/.test(block.localName) ? PAUSES.heading : pause, lead);
    }
  };

  /** Each cell with the name of its column, so that nobody has to see the table. The first one is the name of its row. */
  const sayTable = (table: Element) => {
    const names = [...table.querySelectorAll("thead th")]
      .map((cell) => inWords(piecesOf(cell).map(({ text }) => text).join("")).replace(/[.:]$/, ""));
    for (const row of table.querySelectorAll("tbody tr")) {
      [...row.children].forEach((cell, index) => {
        const name = index > 0 && names[index] ? `${names[index]}: ` : "";
        walk(cell, index === row.children.length - 1 ? PAUSES.paragraph : PAUSES.sentence, name);
      });
    }
  };

  for (const block of blocksOf(answer)) {
    const before = sentences.length;
    sayBlock(block, PAUSES.paragraph, "");
    // What belongs to a heading is left out together with it.
    if (sentences.length > before && !/^h\d$/.test(block.localName)) paragraph += 1;
  }
  return sentences.slice(0, MOST);
}

const blocksOf = (answer: Element) => [...answer.children].filter((child) => child.matches(BLOCKS));

function piecesOf(node: Node): Piece[] {
  // Each sign keeps its place.
  if (!(node instanceof Element)) {
    return [{ text: (node.textContent ?? "").replace(/\s/g, " "), node }];
  }
  if (node.matches(".formula")) {
    const math = node.querySelector("math");
    const spoken = math ? spokenFormula(math).replaceAll(" ", IN_FORMULA) : node.textContent;
    return [{ text: ` ${spoken} `, node }];
  }
  if (node.localName === "br") return [{ text: " ", node }];
  return [...node.childNodes].flatMap(piecesOf);
}

/** The place in the page from one sign of a line to another one, without the spaces around it. */
function placeOf(pieces: Piece[], start: number, end: number): Range {
  const text = pieces.map((piece) => piece.text).join("").slice(start, end);
  const from = start + text.length - text.trimStart().length;
  const to = start + text.trimEnd().length;
  const range = document.createRange();
  let at = 0;
  let isBegun = false;
  for (const { text, node } of pieces) {
    const next = at + text.length;
    const isText = node.nodeType === Node.TEXT_NODE;
    if (!isBegun && from < next) {
      if (isText) range.setStart(node, from - at);
      else range.setStartBefore(node);
      isBegun = true;
    }
    if (isBegun && to > at) {
      if (isText) range.setEnd(node, Math.min(to, next) - at);
      else range.setEndAfter(node);
    }
    at = next;
  }
  return range;
}
