import katex from "katex";
import "katex/contrib/mhchem";
import "katex/dist/katex.min.css";
import { memo } from "react";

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
      errorColor: "inherit",
    });
  } catch {
    return <Tag className={className}>{text}</Tag>;
  }
  return <Tag className={className} dangerouslySetInnerHTML={{ __html: html }} />;
});
