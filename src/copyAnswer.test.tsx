import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import type { Item_Serialize as Item, Source } from "./bindings.ts";
import { copied } from "./copyAnswer.ts";
import { Items } from "./Items.tsx";
import { NOT_COPIED } from "./problems.ts";

let calls: [string, Record<string, unknown>][];
let refusal: unknown;

beforeEach(() => {
  calls = [];
  refusal = null;
  mockIPC((command, input) => {
    calls.push([command, input as Record<string, unknown>]);
    return refusal ? Promise.reject(refusal) : null;
  });
});

afterEach(() => {
  cleanup();
  clearMocks();
  vi.useRealTimers();
  vi.restoreAllMocks();
});

const agent = (
  text: string,
  sources: Source[] = [],
  searchSuggestions: string | null = null,
): Item => ({ kind: "agent", text, sources, searchSuggestions });
const show = (...items: Item[]) =>
  render(<Items items={items} onOpenFile={() => {}} onOpenLink={() => {}} />);
const buttons = () => screen.getAllByRole("button", { name: "Antwort kopieren" });
/** What lies in the clipboard after a click. */
const copy = async (index = 0) => {
  fireEvent.click(buttons()[index]!);
  await act(async () => await Promise.resolve());
  const [command, content] = calls.at(-1)!;
  expect(command).toBe("copy_answer");
  return content as { html: string; text: string };
};
const copyOf = (text: string, sources?: Source[]) => {
  const { container, unmount } = show(agent(text, sources));
  const content = copied(container.querySelector(".markdown")!);
  unmount();
  return content;
};
const FORMULA =
  /^<p><!--\[if gte msEquation 12\]>(.*)<!\[endif\]--><!\[if !msEquation\]>(.*)<!\[endif\]> \.<\/p>$/s;
/** A formula within a sentence, as an equation of Word and as text. */
const formula = (latex: string) => {
  const { html, text } = copyOf(`$$${latex}$$ .`);
  return { word: FORMULA.exec(html)?.[1] ?? "", text: text.replace(/ \.$/, "") };
};

test("copies headings, bold text and lists as such, and without the signs of Markdown", () => {
  const { html, text } = copyOf(
    "# Ausflug\n\nLiebe Eltern,  \nam **3. Mai** gehen *wir* in den Zoo & <Park>.\n\n" +
      "- Brot\n- Geld\n  1. 5 €\n  2. mehr\n\n3. drei\n4. vier\n\n> Bitte ~~bald~~ `pünktlich`!\n\n---\n\n" +
      "- [x] fertig\n- [ ] offen",
  );
  expect(html.replaceAll("\n", "")).toBe(
    "<h1>Ausflug</h1><p>Liebe Eltern,<br>am <strong>3. Mai</strong> gehen <em>wir</em> in den Zoo " +
      "&amp; &lt;Park&gt;.</p><ul><li>Brot</li><li>Geld" +
      '<ol start="1"><li>5 €</li><li>mehr</li></ol></li></ul>' +
      '<ol start="3"><li>drei</li><li>vier</li></ol>' +
      "<blockquote><p>Bitte <del>bald</del> <code>pünktlich</code>!</p></blockquote><hr>" +
      "<ul><li>☑ fertig</li><li>☐ offen</li></ul>",
  );
  expect(text).toBe(
    "Ausflug\n\nLiebe Eltern,\nam 3. Mai gehen wir in den Zoo & <Park>.\n\n" +
      "• Brot\n• Geld\n  1. 5 €\n  2. mehr\n\n3. drei\n4. vier\n\nBitte bald pünktlich!\n\n" +
      "• ☑ fertig\n• ☐ offen",
  );
});

test("copies a table with lines, and with tabs for a plain text field", () => {
  const lines = "$$\\begin{aligned}a&=b\\\\&=c\\end{aligned}$$";
  const { html, text } = copyOf(
    `| Zeit | Phase |\n| --- | ---: |\n| 5 min | **Einstieg** |\n| 9 min | ${lines} |`,
  );
  expect(html).toContain(
    '<table border="1" cellspacing="0" cellpadding="4" style="border-collapse:collapse"><thead>' +
      '<tr><th align="left">Zeit</th><th align="right">Phase</th></tr></thead><tbody>' +
      '<tr><td align="left">5 min</td><td align="right"><strong>Einstieg</strong></td></tr>',
  );
  expect(html).toMatch(/<td align="right"><!--\[if gte msEquation 12\]>.*a = b<br>= c.*<\/td>/);
  // A line break would begin a new row.
  expect(text).toBe("Zeit\tPhase\n5 min\tEinstieg\n9 min\ta = b = c");
});

test("keeps the text of code and the address of a source", () => {
  const url = "https://example.org/?a=1&b=2";
  const { html, text } = copyOf(`Siehe [Zoo](${url}), <${url}>.\n\n\`\`\`\na\n  b\n\`\`\``, [
    { url, title: "Zoo" },
  ]);
  expect(html).toContain('<a href="https://example.org/?a=1&amp;b=2">Zoo</a>');
  expect(html).toContain("<pre><code>a\n  b\n</code></pre>");
  expect(text).toBe(`Siehe Zoo (${url}), ${url}.\n\na\n  b`);
});

test("copies a formula once: as an equation for Word and as readable text for everything else", () => {
  const { html, text } = copyOf("Es gilt $$v = \\frac{s}{t}$$ immer.\n\n$$E = mc^2$$");
  expect(text).toBe("Es gilt v = s/t immer.\n\nE = mc²");
  // What a program without equations shows.
  const shown = new DOMParser().parseFromString(html, "text/html").body;
  expect(shown.textContent).toBe("Es gilt v = s/t immer.\nE = mc2");
  expect(shown.querySelector("sup")?.textContent).toBe("2");
  expect(html).not.toMatch(/\$|\\frac|<math|class=/);
  expect(html.match(/<m:oMath /g)).toHaveLength(2);
  expect(html.match(/<m:oMathPara /g)).toHaveLength(1);

  expect(formula("v = \\frac{s}{t}").word).toBe(
    '<m:oMath xmlns:m="http://schemas.microsoft.com/office/2004/12/omml"><m:r><m:t>v</m:t></m:r>' +
      "<m:r><m:t>=</m:t></m:r><m:f><m:num><m:r><m:t>s</m:t></m:r></m:num>" +
      "<m:den><m:r><m:t>t</m:t></m:r></m:den></m:f></m:oMath>",
  );
});

test.each([
  ["x_{1,2} = \\frac{-b \\pm \\sqrt{b^2-4ac}}{2a}", "x_(1,2) = (−b ± √(b² − 4ac))/(2a)"],
  ["s = \\frac{1}{2} a t^2", "s = 1/2 at²"],
  ["2\\frac{1}{3} + 3,5 \\cdot 10^{-3}", "2 1/3 + 3,5 ⋅ 10⁻³"],
  ["\\left(\\frac{1}{2}\\right)^2 < |-3|", "(1/2)² < |−3|"],
  ["E_\\text{kin} = 5\\,\\frac{\\mathrm{km}}{\\mathrm{h}}", "E_kin = 5 km/h"],
  ["\\sum_{i=1}^{n} i^2", "∑_(i=1)ⁿ i²"],
  ["\\int_0^1 x^2\\,\\mathrm{d}x", "∫₀¹ x² dx"],
  ["\\lim_{x\\to 0} \\sin x = \\sin(\\alpha)", "lim_(x→0) sin x = sin(α)"],
  ["\\ce{2 H2 + O2 -> 2 H2O}", "2 H₂ + O₂ → 2 H₂O"],
  ["\\ce{Ca(OH)2}, \\ce{SO4^2-}, \\ce{^{14}_{6}C}", "Ca(OH)₂, SO₄²⁻, ¹⁴₆C"],
  ["\\ce{A <=>[H+] B} \\ce{->[x] ^{1}_{0}n}", "A ⇌[H⁺] B →[x] ¹₀n"],
  ["\\vec{F} \\hat{=} 90^\\circ, 20\\,^\\circ\\text{C}, f''(x)", "F⃗ ≙ 90°, 20 °C, f′′(x)"],
  ["\\sqrt[3]{8} \\in \\mathbb{N}", "³√8 ∈ ℕ"],
  ["\\begin{pmatrix}1&2\\\\3&4\\end{pmatrix}", "(1 | 2; 3 | 4)"],
  [
    "f(x)=\\begin{cases}1&x>0\\\\0&\\text{sonst für}\\end{cases}",
    "f(x) = {1 | x > 0; 0 | sonst für",
  ],
  ["\\begin{aligned}a&=b\\\\&=-c\\end{aligned}", "a = b\n= −c"],
  ["\\binom{n}{k} + \\cancel{x} + \\underbrace{a+b}_{c}", "(n über k) + x + (a + b)_c"],
  ["1, 2,5, 3 + x_{1,2} = 12,34 + f(2, 3)", "1, 2,5, 3 + x_(1,2) = 12,34 + f(2, 3)"],
  ["\\ce{0,5 H2O ->[1,5] H2} = 3,5", "0,5 H₂O →[1,5] H₂ = 3,5"],
  ["c = \\frac{0,5}{2}\\,\\pu{mol/L}, \\pu{3,5 m/s}", "c = 0,5/2 mol/L, 3,5 m/s"],
  ["\\text{etwa 3,5 m} + \\verb|3,5|", "etwa 3,5 m + 3,5"],
  ["\\frac{a\\text{,}b}{c}", "a,b/c"],
  ["\\frac{1}{3} = 0,\\overline{3} = 0,\\bar{3} = 0,\\dot{3}", "1/3 = 0,3̅ = 0,3̅ = 0,3̇"],
  ["\\frac{\\frac{a}{b}}{c} - \\frac{-b}{\\frac{a}{c}}", "(a/b)/c − −b/(a/c)"],
  ["\\begin{pmatrix}1,5\\\\3{,}5\\end{pmatrix}", "(1,5; 3,5)"],
  ["\\begin{pmatrix}1\\\\2&3\\end{pmatrix}", "(1; 2 | 3)"],
  ["x = \\bigl(a + \\tfrac{b}{c}\\bigr)^2 - \\bigl(d\\bigr)", "x = (a + b/c)² − (d)"],
  ["\\ce{^{4}_{2}He^{2+}}", "⁴₂He²⁺"],
  ["\\begin{aligned}a&=b & c&=d\\end{aligned}", "a = b | c = d"],
  ["\\begin{array}{rl}1&2\\\\3&4\\end{array}", "1 | 2; 3 | 4"],
  ["\\begin{pmatrix}1&\\\\&4\\end{pmatrix}", "(1 |; | 4)"],
  ["\\overline{\\dot{\\alpha}} + 2{n \\atop k}x", "α\u0307\u0305 + 2 n über k x"],
  ["\\overline{AB} \\cdot \\underline{c}", "A̅B̅ ⋅ c"],
  ["\\frac{a,b}{c}", "(a, b)/c"],
  // KaTeX cannot read it, so the window shows it like this too.
  ["\\nicht{x}", "\\nicht{x}"],
])("writes %s as readable text", (latex, readable) => {
  expect(formula(latex).text).toBe(readable);
});

test("makes well-formed equations in which no part is empty", () => {
  const all = [
    "\\ce{H2 + SO4^2- ->[Druck] ^{14}_{6}C}",
    "\\sum_{i=1}^{n} i \\int \\prod_k",
    '\\begin{cases}1&x>0\\\\0&\\text{sonst "\\&"}\\end{cases} \\begin{aligned}a&=b\\\\&=c\\end{aligned}',
    "\\left.\\frac{}{x}\\right|_0 \\binom{n}{k} \\sqrt{x} \\sqrt[3]{} \\overline{AB} \\underline{a} \\vec{v}",
    "\\overbrace{a}^{b} \\boxed{x} \\cancel{x} \\lim_{x \\to 0} \\mathbb{R} \\mathbf{v} {}^{2}",
  ].map((latex) => formula(latex).word);
  for (const word of all) {
    const equation = new DOMParser().parseFromString(word, "application/xml");
    expect(equation.documentElement.nodeName).toBe("m:oMath");
    expect(equation.querySelector("parsererror")).toBeNull();
    const empty = [...equation.querySelectorAll("*")].filter((part) =>
      /^m:(e|num|den|lim|t)$/.test(part.nodeName) && !part.textContent
    );
    expect(empty).toEqual([]);
  }
  expect(all[0]).toContain(
    '<m:sSub><m:e><m:r><m:rPr><m:sty m:val="p"/></m:rPr><m:t>H</m:t></m:r></m:e>' +
      "<m:sub><m:r><m:t>2</m:t></m:r></m:sub></m:sSub>",
  );
  expect(all[0]).toContain("<m:sPre><m:sub><m:r><m:t>6</m:t></m:r></m:sub><m:sup>");
  expect(all[1]).toContain('<m:chr m:val="∑"/><m:limLoc m:val="subSup"/></m:naryPr>');
  // In a line of its own, the signs stand above and below.
  expect(copyOf("$$\\sum_{i=1}^{n} i$$").html).toContain('<m:limLoc m:val="undOvr"/></m:naryPr>');
  expect(all[2]).toContain('<m:begChr m:val="{"/><m:endChr m:val=""/>');
  expect(all[2]).toContain("<m:eqArr><m:e><m:r><m:t>a</m:t></m:r><m:r><m:t>&amp;</m:t></m:r>");
  expect(all[4]).toContain("<m:t>ℝ</m:t>");
  expect(all[4]).toContain('<m:strikeBLTR m:val="on"/>');
});

const run = (text: string) => `<m:r><m:t>${text}</m:t></m:r>`;
const val = (name: string, value: string) => `<m:${name} m:val="${value}"/>`;
const column = (side: string) =>
  `<m:mc><m:mcPr>${val("count", "1")}${val("mcJc", side)}</m:mcPr></m:mc>`;

test.each([
  ["\\binom{n}{k}", `<m:f><m:fPr>${val("type", "noBar")}</m:fPr><m:num>${run("n")}</m:num>`],
  ["\\sqrt{x}", `<m:radPr>${val("degHide", "on")}</m:radPr><m:deg></m:deg><m:e>${run("x")}`],
  ["\\sqrt[3]{8}", `<m:rad><m:deg>${run("3")}</m:deg><m:e>${run("8")}</m:e></m:rad>`],
  ["\\overline{x}", `<m:bar><m:barPr>${val("pos", "top")}</m:barPr><m:e>${run("x")}</m:e>`],
  ["\\underline{x}", `<m:barPr>${val("pos", "bot")}</m:barPr>`],
  ["\\vec{v}", `<m:accPr>${val("chr", "\u20d7")}</m:accPr><m:e>${run("v")}</m:e></m:acc>`],
  [
    "\\underbrace{a}_{b}",
    `<m:limLow><m:e><m:groupChr><m:groupChrPr>${val("chr", "⏟")}${val("pos", "bot")}` +
    `${val("vertJc", "top")}</m:groupChrPr><m:e>${run("a")}</m:e></m:groupChr></m:e>` +
    `<m:lim>${run("b")}</m:lim></m:limLow>`,
  ],
  [
    "\\overbrace{a}^{b}",
    `${val("chr", "⏞")}${val("pos", "top")}${val("vertJc", "bot")}</m:groupChrPr>`,
  ],
  ["\\overset{b}{a}", `<m:limUpp><m:e>${run("a")}</m:e><m:lim>${run("b")}</m:lim></m:limUpp>`],
  [
    "\\cancel{x}",
    ["hideTop", "hideBot", "hideLeft", "hideRight", "strikeBLTR"].map((name) => val(name, "on"))
      .join("") + `</m:borderBoxPr><m:e>${run("x")}`,
  ],
  ["\\boxed{x}", `<m:borderBox><m:borderBoxPr></m:borderBoxPr><m:e>${run("x")}</m:e>`],
  ["\\mathbf{v}", `<m:r><m:rPr>${val("sty", "b")}</m:rPr><m:t>v</m:t></m:r>`],
  ["x_1^2", `<m:e>${run("x")}</m:e><m:sub>${run("1")}</m:sub><m:sup>${run("2")}</m:sup>`],
  [
    "\\begin{pmatrix}1&2\\\\3&4\\end{pmatrix}",
    `<m:e><m:m><m:mPr><m:mcs>${column("center")}${column("center")}</m:mcs></m:mPr>` +
    `<m:mr><m:e>${run("1")}</m:e><m:e>${run("2")}</m:e></m:mr>` +
    `<m:mr><m:e>${run("3")}</m:e><m:e>${run("4")}</m:e></m:mr></m:m></m:e></m:d>`,
  ],
  ["\\begin{matrix}1&2\\end{matrix}", `<m:mcs>${column("center")}${column("center")}</m:mcs>`],
  ["\\begin{array}{rl}1&2\\end{array}", `<m:mcs>${column("right")}${column("left")}</m:mcs>`],
  // Every row has as many cells as the longest one.
  [
    "\\begin{pmatrix}1\\\\2&3\\end{pmatrix}",
    `<m:mcs>${column("center")}${column("center")}</m:mcs></m:mPr>` +
    `<m:mr><m:e>${run("1")}</m:e><m:e>${run("\u200b")}</m:e></m:mr>`,
  ],
  ["\\begin{aligned}a&=b\\\\\\\\c&=d\\end{aligned}", `</m:e><m:e>${run("\u200b")}</m:e><m:e>`],
  // Word cannot read a matrix without a row.
  ["\\begin{pmatrix}\\end{pmatrix}", `<m:e>${run("\u200b")}</m:e></m:d>`],
  // The charge belongs to the whole atom.
  ["\\ce{^{4}_{2}He^{2+}}", `</m:sPre></m:e><m:sup>${run("2")}${run("+")}</m:sup></m:sSup>`],
  // These brackets have a size of their own, so they stay signs, each at its place.
  ["\\bigl(a\\bigr) + b", ["(", "a", ")", "+", "b"].map(run).join("")],
])("writes %s for Word", (latex, equation) => {
  expect(formula(latex).word).toContain(equation);
});

test("other programs get small, overlined and broken lines in HTML", () => {
  const readable = (latex: string) =>
    /<!\[if !msEquation\]>(.*)<!\[endif\]>/s.exec(copyOf(`$$${latex}$$`).html)?.[1];
  expect(readable("x_1^2")).toBe("x<sub>1</sub><sup>2</sup>");
  expect(readable("\\overline{x^2 < y}"))
    .toBe("x\u0305<sup>2\u0305</sup> &lt; y\u0305");
  expect(readable("0,\\overline{3}")).toBe("0,3\u0305");
  // The line lies over the dot.
  expect(readable("\\overline{\\dot{\\alpha}}")).toBe("α\u0307\u0305");
  expect(readable("\\begin{aligned}a&=b\\\\&=c\\end{aligned}")).toBe("a = b<br>= c");
});

test("copies a formula that KaTeX cannot read as the text that the window shows", () => {
  expect(copyOf("$$\\nicht{<b>}$$")).toEqual({
    html: "<p>\\nicht{&lt;b&gt;}</p>",
    text: "\\nicht{<b>}",
  });
});

// KaTeX only takes these in a line of their own, and puts empty cells around them.
test.each([
  ["\\begin{align}a&=b\\\\&=c\\end{align}", "a = b\n= c"],
  ["\\begin{align}a&=b\\tag{1}\\end{align}", "a = b"],
  ["\\begin{alignat}{2}a&=b & c&=d\\\\e&=f & &=g\\end{alignat}", "a = b | c = d\ne = f | = g"],
  ["\\begin{gather}a\\\\b\\end{gather}", "a; b"],
  ["\\begin{equation}a=b\\end{equation}", "a = b"],
  ["a = b \\tag{1}", "a = b | (1)"],
  // KaTeX adds a row without cells at the end.
  ["\\begin{CD}A @>>> B\\\\@VVV @VVV\\\\C @>>> D\\end{CD}", "A | → | B; ↓ | | ↓; C | → | D"],
])("writes the lines of %s as readable text", (latex, readable) => {
  expect(copyOf(`$$${latex}$$`).text).toBe(readable);
});

test("a word above something is not taken for an accent", () => {
  expect(formula("\\overset{\\mathrel{constructor}}{x}").text).toBe("x^constructor");
});

test("a formula cannot end the comment in which Word finds it", () => {
  const { html } = copyOf("Es ist $$\\text{{-}{-}><b>x</b>}$$ da.");
  const shown = new DOMParser().parseFromString(html, "text/html").body;
  expect(shown.querySelector("b")).toBeNull();
  expect(shown.textContent).toBe("Es ist --><b>x</b> da.");
});

test("copies only this answer, without steps, sources and suggestions", async () => {
  const source = { url: "https://example.org", title: "Beispiel" };
  show(
    agent("Ich sehe nach."),
    { kind: "listed" },
    agent("Die **Antwort**.", [source], "<b>Suche</b>"),
  );
  expect(buttons()).toHaveLength(2);
  expect(await copy(1)).toEqual({
    html: "<p>Die <strong>Antwort</strong>.</p>",
    text: "Die Antwort.",
  });
});

test("says for a moment that it was copied", async () => {
  vi.useFakeTimers();
  show(agent("Text"));
  const said = () => screen.queryByRole("status")?.textContent;
  const wait = () => act(() => void vi.advanceTimersByTime(1_500));
  expect(said()).toBeUndefined();
  await copy();
  expect(said()).toBe("Kopiert");
  // It stays to be seen when the mouse goes away.
  expect(document.querySelector(".copy.shown")).not.toBeNull();
  wait();
  await copy();
  wait();
  expect(said()).toBe("Kopiert");
  wait();
  expect(said()).toBeUndefined();
  expect(document.querySelector(".copy.shown")).toBeNull();
});

test("shows a German number without a space behind its comma", () => {
  show(agent("$$3,5 + 1, 2$$ und $$\\ce{0,5 H2O}$$"));
  const numbers = [...document.querySelectorAll("mn")].map(({ textContent }) => textContent);
  expect(numbers).toEqual(["3,5", "1", "2", "0,5", "2"]);
});

test("says when it was not copied", async () => {
  vi.useFakeTimers();
  vi.spyOn(console, "error").mockImplementation(() => {});
  refusal = { kind: "failed" };
  show(agent("Text"));
  await copy();
  expect(screen.queryByRole("status")).toBeNull();
  const alert = screen.getByRole("alert");
  expect(alert.textContent).toBe(NOT_COPIED);
  act(() => void vi.advanceTimersByTime(5_000));
  expect(alert.isConnected).toBe(true);
  refusal = null;
  await copy();
  expect(screen.queryByRole("alert")).toBeNull();
  // Also when the answer could not even be read.
  document.querySelector(".markdown")!.className = "";
  await copy();
  expect(screen.getByRole("alert").textContent).toBe(NOT_COPIED);
});
