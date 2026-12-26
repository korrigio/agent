import katex from "katex";
import "katex/contrib/mhchem";
import "katex/dist/katex.min.css";
import { memo } from "react";

// What a macro gets from KaTeX, whose own types only call it an object. As much of it as is needed here.
type Token = { text: string; noexpand?: boolean; range: (end: Token, text: string) => Token };
type Expander = { future: () => Token };

/** A digit, or the line or dot over the digits that repeat. */
const DECIMALS = /^(\d|\\(overline|bar|dot))$/;

/**
 * Directly before its decimals, a comma belongs to a German number. KaTeX takes it for one in a list and would put a space behind it. In a
 * list, the AI writes this space itself; where it does not, as in f(1,2), there is none. The package icomma does the same for LaTeX.
 */
function germanComma(expander: object) {
  const next = (expander as Expander).future();
  const comma = next.range(next, ",");
  // Otherwise this macro would be used for it again.
  comma.noexpand = true;
  const isBeforeDecimals = DECIMALS.test(next.text);
  // The tokens of a macro are in reverse order.
  const tokens = isBeforeDecimals ? [next.range(next, "}"), comma, next.range(next, "{")] : [comma];
  return { tokens, numArgs: 0 };
}

/**
 * A formula in the notation of LaTeX. KaTeX lets it contain no links, pictures or HTML, because `trust` is off. What it
 * cannot read stays as text.
 */
export const Formula = memo(function Formula({ text, isBlock = false }: {
  text: string;
  /** It stands on a line of its own. */
  isBlock?: boolean;
}) {
  const Tag = isBlock ? "div" : "span";
  const className = isBlock ? "formula block" : "formula";
  let html;
  try {
    html = katex.renderToString(text, {
      displayMode: isBlock,
      strict: "ignore",
      trust: false,
      macros: { ",": germanComma },
      errorColor: "inherit",
    });
  } catch {
    return <Tag className={className}>{text}</Tag>;
  }
  return <Tag className={className} dangerouslySetInnerHTML={{ __html: html }} />;
});
