/**
 * A formula that KaTeX has drawn, for other programs: as an equation of Word and as text that anybody can read. Both are made
 * from the MathML that KaTeX puts beside its drawing for screen readers.
 */

/** One sign, name, number or piece of text. */
export type Run = {
  kind: "run";
  text: string;
  /** Signs stand between two parts or around them, words are not a part of the calculation. */
  is: "sign" | "name" | "number" | "words";
  /** `mathvariant` of MathML. */
  look?: string | null;
};
export type Part =
  | Run
  | { kind: "scripts"; base: Part[]; below: Part[]; above: Part[]; isBeside: boolean }
  /** With both numbers of an atom before it. */
  | { kind: "atom"; below: Part[]; above: Part[]; content: Part }
  /** A sum, an integral and the like with everything that follows. */
  | { kind: "big"; sign: string; below: Part[]; above: Part[]; isBeside: boolean; body: Part[] }
  | { kind: "fraction"; above: Part[]; below: Part[]; hasLine: boolean }
  | { kind: "root"; degree: Part[]; content: Part[] }
  | { kind: "fence"; open: string; close: string; content: Part[] }
  | { kind: "accent"; sign: string; base: Part[] }
  | { kind: "line"; isAbove: boolean; base: Part[] }
  | { kind: "brace"; isAbove: boolean; base: Part[] }
  | { kind: "box"; strikes: string[]; content: Part[] }
  /** Lines that belong together at their signs, or a matrix. */
  | { kind: "table"; rows: Part[][][]; columns: string[]; isAligned: boolean };

const BIG = /^[∑∏∐∫∬∭∮⋃⋂⋁⋀⨁⨂⨀]$/u;
const BRACKETS = { opening: /^[([{⟨⌈⌊]$/u, closing: /^[)\]}⟩⌉⌋]$/u };
/** Stands invisibly between the name of a function and what it is applied to. */
const APPLIED = "\u2061";
/** The signs of KaTeX above something, and the same ones as characters that lie over the one before. A Map, because any
 * word can stand above something as well. */
const ACCENTS = new Map(Object.entries({
  "^": "\u0302",
  "~": "\u0303",
  "˙": "\u0307",
  "¨": "\u0308",
  "ˇ": "\u030c",
  "˘": "\u0306",
  "ˊ": "\u0301",
  "ˋ": "\u0300",
  "˚": "\u030a",
  "⃗": "\u20d7",
  "→": "\u20d7",
}));
const LINE = /^[ˉ‾]$/u;
/** The sets of numbers have signs of their own, which more programs show than the style. */
const DOUBLE_STRUCK: Record<string, string> = {
  C: "ℂ",
  H: "ℍ",
  N: "ℕ",
  P: "ℙ",
  Q: "ℚ",
  R: "ℝ",
  Z: "ℤ",
};
/** A narrower space of KaTeX, in em, is none in a text. */
const NARROWEST_GAP = 0.2;
const GAP: Run = { kind: "run", text: " ", is: "words" };

const tagOf = (element?: Element) => element?.localName ?? "";
const isScript = (element: Element) =>
  /^(msub|msup|msubsup|munder|mover|munderover)$/.test(tagOf(element));
/** A bracket that belongs to everything in its row. One with a size of its own, like `\bigl(`, is only a sign. */
const isFence = (element?: Element) =>
  tagOf(element) === "mo" && element!.getAttribute("fence") === "true" &&
  !element!.hasAttribute("minsize");
/** Beside lines that could have a number at the edge of the page, KaTeX puts empty cells with a class or width of their own. */
const isFiller = (cell: Element) =>
  !cell.textContent && (cell.hasAttribute("class") || cell.hasAttribute("width"));
/** What the small signs above, below or beside it belong to, otherwise the element itself. */
const coreOf = (element: Element) => isScript(element) ? element.children[0]! : element;

export function parse(element?: Element): Part[] {
  if (!element) return [];
  const children = [...element.children];
  const run = (is: Run["is"], text = element.textContent): Part[] =>
    text ? [{ kind: "run", text, is, look: element.getAttribute("mathvariant") }] : [];
  // With something above it, KaTeX puts a whole formula into a sign, a name or a number.
  if (/^m[ino]$/.test(tagOf(element)) && children.length > 0) return row(children);
  switch (tagOf(element)) {
    case "annotation":
    case "mphantom":
      return [];
    case "mspace":
      return Number.parseFloat(element.getAttribute("width") ?? "") >= NARROWEST_GAP ? [GAP] : [];
    case "mi": {
      const set = DOUBLE_STRUCK[element.textContent];
      return set && element.getAttribute("mathvariant") === "double-struck"
        ? [{ kind: "run", text: set, is: "name", look: "normal" }]
        : run("name");
    }
    case "mn":
      return run("number");
    case "mtext":
      return run("words", element.textContent.replace(/[\s\u200b]+/gu, " "));
    case "mo":
      return run("sign", element.textContent.replace(APPLIED, ""));
    case "mfrac":
      return [{
        kind: "fraction",
        above: parse(children[0]),
        below: parse(children[1]),
        hasLine: element.getAttribute("linethickness") !== "0px",
      }];
    case "msqrt":
      return [{ kind: "root", degree: [], content: row(children) }];
    case "mroot":
      return [{ kind: "root", degree: parse(children[1]), content: parse(children[0]) }];
    case "menclose": {
      const strikes = (element.getAttribute("notation") ?? "").split(" ")
        .filter((notation) => notation.endsWith("strike"));
      return [{ kind: "box", strikes, content: row(children) }];
    }
    case "mtable": {
      const columns = (element.getAttribute("columnalign") ?? "").split(" ");
      const rows = children.map((line) =>
        [...line.children].filter((cell) => !isFiller(cell)).map(parse)
      ).filter((cells) => cells.length > 0);
      // In an array with the same sides, the columns have a space between them.
      const isAligned = columns[0] === "right" && columns[1] === "left" &&
        element.getAttribute("columnspacing")!.startsWith("0em");
      return [{ kind: "table", rows, columns, isAligned }];
    }
    default:
      return isScript(element) ? withScripts(element) : row(children);
  }
}

/** Something with signs above, below or beside it. */
function withScripts(element: Element): Part[] {
  const tag = tagOf(element);
  const [first, second, third] = element.children;
  const base = parse(first);
  const isAbove = tag === "mover";
  const sign = tagOf(second) === "mo" ? second!.textContent : "";
  const over = ACCENTS.get(sign);
  if (isAbove && over) return accent(base, sign, over);
  if (LINE.test(sign)) return [{ kind: "line", isAbove, base }];
  if (/^[⏞⏟]$/u.test(sign)) return [{ kind: "brace", isAbove, base }];
  const isOnlyAbove = isAbove || tag === "msup";
  const below = isOnlyAbove ? [] : parse(second);
  const above = isOnlyAbove ? parse(second) : parse(third);
  // mhchem keeps room this way.
  if (below.length === 0 && above.length === 0) return base;
  return [{ kind: "scripts", base, below, above, isBeside: tag.startsWith("ms") }];
}

function accent(base: Part[], sign: string, over: string): Part[] {
  const [part, ...others] = base;
  if (others.length === 0 && part?.kind === "run") {
    // "Entspricht" has a sign of its own.
    if (part.text === "=" && sign === "^") return [{ ...part, text: "≙" }];
    // KaTeX takes the ü in a text apart.
    if (part.is === "words") {
      return [{ ...part, text: `${part.text}${over}`.normalize("NFC") }];
    }
  }
  return [{ kind: "accent", sign: over, base }];
}

function row(elements: Element[]): Part[] {
  const [first] = elements;
  const last = elements.at(-1);
  if (elements.length > 1 && (isFence(first) || isFence(last))) {
    const open = isFence(first) ? first!.textContent : "";
    const close = isFence(last) ? last!.textContent : "";
    const content = row(elements.slice(open ? 1 : 0, close ? -1 : undefined));
    return [{ kind: "fence", open, close, content }];
  }

  const parts: Part[] = [];
  for (const [index, element] of elements.entries()) {
    const core = coreOf(element).textContent;
    const next = elements[index + 1];
    const found = parse(element);
    if (BIG.test(core)) {
      const [part] = found;
      const { below, above, isBeside } = part?.kind === "scripts"
        ? part
        : { below: [], above: [], isBeside: true };
      const body = row(elements.slice(index + 1));
      return [...parts, { kind: "big", sign: core, below, above, isBeside, body }];
    }
    for (const part of found) add(parts, part);
    if (core.endsWith(APPLIED) && next && !/^[([{]/.test(next.textContent)) parts.push(GAP);
  }
  return parts;
}

/** Adds a part to those before it. Some belong together although KaTeX has them one by one. */
function add(parts: Part[], part: Part) {
  const last = parts.at(-1);
  if (part.kind === "scripts" && part.base.length === 0 && last && canHaveScripts(last)) {
    // mhchem writes the 2 of H₂ beside something invisible.
    parts[parts.length - 1] = { ...part, base: [last] };
    return;
  }
  if (part.kind === "run" && last?.kind === "run" && last.is === part.is) {
    const isWord = (run: Run) => run.look === "normal" && /^\p{L}+$/u.test(run.text);
    if (part.is === "words" || (isWord(last) && isWord(part))) {
      parts[parts.length - 1] = { ...last, text: last.text + part.text };
      return;
    }
  }
  if (
    last?.kind === "scripts" && last.base.length === 0 && last.below.length > 0 &&
    last.above.length > 0
  ) {
    parts[parts.length - 1] = { kind: "atom", below: last.below, above: last.above, content: part };
    return;
  }
  parts.push(part);
}

function canHaveScripts(part: Part): boolean {
  // An arrow with a text above it has none.
  if (part.kind === "scripts") return part.isBeside;
  if (part.kind !== "run") return part.kind === "fence" || part.kind === "atom";
  if (part.is === "sign") return BRACKETS.closing.test(part.text);
  return !part.text.endsWith(" ");
}

export function escaped(text: string): string {
  return text.replaceAll("&", "&amp;").replaceAll("<", "&lt;").replaceAll(">", "&gt;")
    .replaceAll('"', "&quot;");
}

// --- The equation of Word ------------------------------------------------------------------------------------------

const LOOKS: Record<string, string> = {
  normal: '<m:sty m:val="p"/>',
  bold: '<m:sty m:val="b"/>',
  "bold-italic": '<m:sty m:val="bi"/>',
  "double-struck": '<m:scr m:val="double-struck"/><m:sty m:val="p"/>',
  script: '<m:scr m:val="script"/><m:sty m:val="p"/>',
  fraktur: '<m:scr m:val="fraktur"/><m:sty m:val="p"/>',
  "sans-serif": '<m:scr m:val="sans-serif"/><m:sty m:val="p"/>',
  monospace: '<m:scr m:val="monospace"/><m:sty m:val="p"/>',
};
const STRIKES: Record<string, string> = {
  updiagonalstrike: "strikeBLTR",
  downdiagonalstrike: "strikeTLBR",
  horizontalstrike: "strikeH",
  verticalstrike: "strikeV",
};
/** Word draws a dotted box where a part is empty. */
const NOTHING = "<m:r><m:t>\u200b</m:t></m:r>";

const property = (name: string, value: string) => `<m:${name} m:val="${escaped(value)}"/>`;
const on = (name: string) => property(name, "on");

function wordRun({ text, is, look }: Run): string {
  // A multi-letter name is upright, as KaTeX shows it.
  const isUpright = is === "name" && [...text].length > 1;
  const looks = is === "words" ? "<m:nor/>" : LOOKS[look ?? (isUpright ? "normal" : "")] ?? "";
  const properties = looks && `<m:rPr>${looks}</m:rPr>`;
  return `<m:r>${properties}<m:t>${escaped(text.replaceAll(" ", "\u00a0"))}</m:t></m:r>`;
}

const word = (parts: Part[]): string => parts.map(wordPart).join("");

function wordPart(part: Part): string {
  const within = (name: string, parts: Part[]) =>
    `<m:${name}>${word(parts) || NOTHING}</m:${name}>`;
  switch (part.kind) {
    case "run":
      return wordRun(part);
    case "scripts": {
      const { base, below, above, isBeside } = part;
      if (isBeside) {
        const name = below.length === 0 ? "sSup" : above.length === 0 ? "sSub" : "sSubSup";
        return `<m:${name}>${within("e", base)}${below.length > 0 ? within("sub", below) : ""}${
          above.length > 0 ? within("sup", above) : ""
        }</m:${name}>`;
      }
      let content = word(base) || NOTHING;
      if (below.length > 0) {
        content = `<m:limLow><m:e>${content}</m:e>${within("lim", below)}</m:limLow>`;
      }
      if (above.length > 0) {
        content = `<m:limUpp><m:e>${content}</m:e>${within("lim", above)}</m:limUpp>`;
      }
      return content;
    }
    case "atom":
      return `<m:sPre>${within("sub", part.below)}${within("sup", part.above)}${
        within("e", [part.content])
      }</m:sPre>`;
    case "big": {
      const { sign, below, above, isBeside, body } = part;
      const properties = property("chr", sign) +
        property("limLoc", isBeside ? "subSup" : "undOvr") +
        (below.length === 0 ? on("subHide") : "") + (above.length === 0 ? on("supHide") : "");
      return `<m:nary><m:naryPr>${properties}</m:naryPr><m:sub>${word(below)}</m:sub>` +
        `<m:sup>${word(above)}</m:sup>${within("e", body)}</m:nary>`;
    }
    case "fraction": {
      const properties = part.hasLine ? "" : `<m:fPr>${property("type", "noBar")}</m:fPr>`;
      return `<m:f>${properties}${within("num", part.above)}${within("den", part.below)}</m:f>`;
    }
    case "root": {
      const properties = part.degree.length === 0 ? `<m:radPr>${on("degHide")}</m:radPr>` : "";
      return `<m:rad>${properties}<m:deg>${word(part.degree)}</m:deg>${
        within("e", part.content)
      }</m:rad>`;
    }
    case "fence":
      return `<m:d><m:dPr>${property("begChr", part.open)}${
        property("endChr", part.close)
      }</m:dPr>${within("e", part.content)}</m:d>`;
    case "accent":
      return `<m:acc><m:accPr>${property("chr", part.sign)}</m:accPr>${
        within("e", part.base)
      }</m:acc>`;
    case "line":
      return `<m:bar><m:barPr>${property("pos", part.isAbove ? "top" : "bot")}</m:barPr>${
        within("e", part.base)
      }</m:bar>`;
    case "brace": {
      const [sign, place, edge] = part.isAbove ? ["⏞", "top", "bot"] : ["⏟", "bot", "top"];
      const properties = property("chr", sign!) + property("pos", place!) +
        property("vertJc", edge!);
      return `<m:groupChr><m:groupChrPr>${properties}</m:groupChrPr>${
        within("e", part.base)
      }</m:groupChr>`;
    }
    case "box": {
      const { strikes, content } = part;
      const edges = ["hideTop", "hideBot", "hideLeft", "hideRight"];
      const properties = strikes.length === 0
        ? ""
        : [...edges, ...strikes.flatMap((strike) => STRIKES[strike] ?? [])].map(on).join("");
      return `<m:borderBox><m:borderBoxPr>${properties}</m:borderBoxPr>${
        within("e", content)
      }</m:borderBox>`;
    }
    case "table": {
      const { rows, columns, isAligned } = part;
      if (rows.length === 0) return NOTHING;
      if (isAligned) {
        const place = "<m:r><m:t>&amp;</m:t></m:r>";
        const lines = rows.map((cells) => `<m:e>${cells.map(word).join(place) || NOTHING}</m:e>`);
        return `<m:eqArr>${lines.join("")}</m:eqArr>`;
      }
      const width = Math.max(...rows.map(({ length }) => length));
      const sides = Array.from(
        { length: width },
        (_, index) =>
          `<m:mc><m:mcPr>${property("count", "1")}${
            property("mcJc", columns[index] || "center")
          }</m:mcPr></m:mc>`,
      );
      const lines = rows.map((cells) =>
        `<m:mr>${sides.map((_, index) => within("e", cells[index] ?? [])).join("")}</m:mr>`
      );
      return `<m:m><m:mPr><m:mcs>${sides.join("")}</m:mcs></m:mPr>${lines.join("")}</m:m>`;
    }
  }
}

// --- Text that anybody can read ------------------------------------------------------------------------------------

/** How text is written that is not simply in a row. */
type Writing = {
  escape: (text: string) => string;
  raise: (text: string) => string;
  lower: (text: string) => string;
  overline: (text: string) => string;
  /** Between the lines of a calculation. */
  newLine: string;
};

const RAISED = { from: "0123456789+−=()ni", to: "⁰¹²³⁴⁵⁶⁷⁸⁹⁺⁻⁼⁽⁾ⁿⁱ" };
const LOWERED = { from: "0123456789+−=()", to: "₀₁₂₃₄₅₆₇₈₉₊₋₌₍₎" };

/** With the small characters that exist, and otherwise behind a sign. */
function small({ from, to }: typeof RAISED, sign: string) {
  return (text: string) => {
    const characters = [...text].map((character) => {
      const place = from.indexOf(character);
      return place < 0 ? null : to[place];
    });
    if (!characters.includes(null)) return characters.join("");
    return /^(\p{L}+|\d+)$/u.test(text) ? `${sign}${text}` : `${sign}(${text})`;
  };
}

const AS_TEXT: Writing = {
  escape: (text) => text,
  raise: small(RAISED, "^"),
  lower: small(LOWERED, "_"),
  overline: (text) => text.replace(/[\p{L}\p{N}]\p{M}*/gu, "$&\u0305"),
  newLine: "\n",
};
const AS_HTML: Writing = {
  escape: escaped,
  raise: (text) => `<sup>${text}</sup>`,
  lower: (text) => `<sub>${text}</sub>`,
  // As characters, because LibreOffice leaves out a line that comes as a style. Tags and escaped signs stay as they are.
  overline: (html) =>
    html.replace(
      /<[^>]*>|&\w+;|([\p{L}\p{N}]\p{M}*)/gu,
      (all, sign) => sign ? `${sign}\u0305` : all,
    ),
  newLine: "<br>",
};

/** Signs without a space on either side. */
const TIGHT = /^[!/.…′∘*%|]$/u;
const SEPARATORS = /^[,;]$/;
/** They can also stand before a single part. */
const BEFORE_ONE = /^[+−±∓¬]$/u;

const isSeparator = (part: Part) =>
  part.kind === "run" && part.is === "sign" && SEPARATORS.test(part.text);
const isBetween = (part: Part) =>
  part.kind === "run" && part.is === "sign" && !TIGHT.test(part.text) &&
  !isSeparator(part) &&
  !BRACKETS.opening.test(part.text) && !BRACKETS.closing.test(part.text);

/** `isTight` leaves out the spaces around signs, as it is usual in small text. */
function readable(parts: Part[], writing: Writing, isTight = false): string {
  let text = "";
  // At the beginning, after a sign and after an opening bracket: here a minus belongs to what follows.
  let isBeginning = true;
  let isAttached = false;
  let bars = 0;
  const write = (piece: string, begins = false) => {
    text += isAttached ? piece.trimStart() : piece;
    isAttached = false;
    isBeginning = begins;
  };
  for (const part of parts) {
    if (part.kind !== "run") {
      write(readablePart(part, writing, isTight));
      continue;
    }
    const shown = part.text === "∣" ? "|" : part.text;
    const piece = writing.escape(shown);
    if (part.is === "words" && !shown.trim()) text += " ";
    else if (shown === "|" && part.is !== "sign") {
      bars += 1;
      write(piece, bars % 2 === 1);
    } else if (part.is !== "sign") write(piece);
    else if (BRACKETS.opening.test(shown)) write(piece, true);
    else if (isSeparator(part)) write(isTight ? piece : `${piece} `, true);
    else if (!isBetween(part)) write(piece);
    else if (isTight) write(piece, true);
    else if (isBeginning && BEFORE_ONE.test(shown)) {
      write(piece, true);
      isAttached = true;
    } else write(` ${piece} `, true);
  }
  return text.replace(/ +/g, " ").replace(/([([{]) /g, "$1").replace(/ ([)\]},;])/g, "$1").trim();
}

function readablePart(
  part: Exclude<Part, Run>,
  writing: Writing,
  isTight: boolean,
): string {
  const read = (parts: Part[]) => readable(parts, writing, isTight);
  const inBrackets = (parts: Part[], isGrouped: boolean) =>
    isGrouped ? `(${read(parts)})` : read(parts);
  const isOne = (parts: Part[]) => parts.length <= 1 && parts[0]?.kind !== "fraction";
  const withSmall = (base: string, below: Part[], above: Part[]) => {
    const lowered = readable(below, writing, true);
    const raised = readable(above, writing, true);
    const isPlain = /^[′∘]+$/u.test(raised);
    return base + (lowered && writing.lower(lowered)) +
      (isPlain ? raised.replaceAll("∘", "°") : raised && writing.raise(raised));
  };
  switch (part.kind) {
    case "scripts": {
      const { base, below, above } = part;
      const [only] = base;
      if (base.length === 1 && only && isBetween(only)) {
        // An arrow with what stands above it.
        const labels = [above, below].map((label) => readable(label, writing, true));
        return ` ${read(base)}${labels.map((label) => label && `[${label}]`).join("")} `;
      }
      return withSmall(inBrackets(base, base.some(isBetween)), below, above);
    }
    case "atom":
      return withSmall("", [], part.above) + withSmall("", part.below, []) + read([part.content]);
    case "big":
      return ` ${withSmall(part.sign, part.below, part.above)} ${read(part.body)}`;
    case "fraction": {
      const { above, below, hasLine } = part;
      if (!hasLine) return ` ${read(above)} über ${read(below)} `;
      const needsBrackets = above.slice(1).some((item) => isBetween(item) || isSeparator(item)) ||
        above.some(({ kind }) => kind === "fraction");
      return ` ${inBrackets(above, needsBrackets)}/${inBrackets(below, !isOne(below))} `;
    }
    case "root": {
      const degree = readable(part.degree, writing, true);
      return `${degree && writing.raise(degree)}√${inBrackets(part.content, !isOne(part.content))}`;
    }
    case "fence": {
      const [open, close] = [part.open, part.close].map((sign) =>
        writing.escape(sign.replace("∣", "|"))
      );
      return `${open}${read(part.content)}${close}`;
    }
    case "accent":
      return read(part.base) + part.sign;
    case "line": {
      const base = read(part.base);
      return part.isAbove ? writing.overline(base) : base;
    }
    case "brace":
      return inBrackets(part.base, !isOne(part.base));
    case "box":
      return read(part.content);
    case "table": {
      if (!part.isAligned) {
        return part.rows.map((cells) => cells.map(read).join(" | ")).join("; ");
      }
      // Two cells are one calculation, and several can stand side by side.
      const lines = part.rows.map((cells) => {
        const pairs = cells.flatMap((cell, index) =>
          index % 2 === 0 ? [readable([...cell, ...cells[index + 1] ?? []], writing)] : []
        );
        return pairs.join(" | ");
      });
      return lines.join(writing.newLine);
    }
  }
}

// -------------------------------------------------------------------------------------------------------------------

/** The formula in signs that every program shows, for example `v = s/t`. */
export function readableFormula(math: Element): string {
  return readable(parse(math), AS_TEXT);
}

/**
 * The formula in HTML. It has the form in which Office itself copies one: Word, Outlook and PowerPoint take the equation and leave
 * out what stands after it, and every other program sees a comment and then the readable text.
 */
export function formulaForOffice(math: Element, isBlock: boolean): string {
  const namespace = 'xmlns:m="http://schemas.microsoft.com/office/2004/12/omml"';
  const parts = parse(math);
  const equation = `<m:oMath ${namespace}>${word(parts)}</m:oMath>`;
  return `<!--[if gte msEquation 12]>${
    isBlock ? `<m:oMathPara ${namespace}>${equation}</m:oMathPara>` : equation
  }<![endif]--><![if !msEquation]>${readable(parts, AS_HTML)}<![endif]>`;
}
