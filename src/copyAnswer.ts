import { escaped, formulaForOffice, readableFormula } from "./copyFormula.ts";

/** An answer for other programs: with its headings, lists and tables, and for a plain text field. */
type Copied = { html: string; text: string };

export const BLOCKS =
  "p, h1, h2, h3, h4, h5, h6, ul, ol, table, pre, blockquote, hr, .formula.block";
/** What is copied as it is. Of everything else only the content counts. */
const KEPT = /^(p|h[1-6]|ul|li|strong|em|del|code|pre|blockquote|thead|tbody|tr|sup|sub)$/;

/** Reads an answer from the window. `answer` is what `Markdown` in `Items.tsx` has shown. */
export function copied(answer: Element): Copied {
  return { html: contentAsHtml(answer), text: blocksAsText(answer).join("\n\n") };
}

const mathOf = (formula: Element) => formula.querySelector("math");
const boxOf = (input: Element) => (input as HTMLInputElement).checked ? "☑" : "☐";

function contentAsHtml(node: Node): string {
  return [...node.childNodes].map(asHtml).join("");
}

function asHtml(node: Node): string {
  if (!(node instanceof Element)) return escaped(node.textContent ?? "");
  const name = node.localName;
  const content = () => contentAsHtml(node);
  if (node.matches(".formula")) {
    const math = mathOf(node);
    const isBlock = node.matches(".block");
    const formula = math ? formulaForOffice(math, isBlock) : escaped(node.textContent);
    return isBlock ? `<p>${formula}</p>` : formula;
  }
  // The address of a source is only opened by the app, so it is a button there.
  if (node.matches("button.link")) {
    return `<a href="${escaped(node.getAttribute("title") ?? "")}">${content()}</a>`;
  }
  switch (name) {
    case "br":
    case "hr":
      return `<${name}>`;
    case "input":
      return boxOf(node);
    case "ol":
      return `<ol start="${(node as HTMLOListElement).start}">${content()}</ol>`;
    case "table":
      // Word shows no lines without this.
      return `<table border="1" cellspacing="0" cellpadding="4" style="border-collapse:collapse">${content()}</table>`;
    case "th":
    case "td": {
      const side = (node as HTMLElement).style.textAlign || "left";
      return `<${name} align="${side}">${content()}</${name}>`;
    }
  }
  return KEPT.test(name) ? `<${name}>${content()}</${name}>` : content();
}

/** Every paragraph, list, table and so on by itself. */
function blocksAsText(container: Element): string[] {
  const blocks: string[] = [];
  let line = "";
  const endLine = () => {
    if (line.trim()) blocks.push(line.trim());
    line = "";
  };
  for (const node of container.childNodes) {
    if (node instanceof Element && node.matches(BLOCKS)) {
      endLine();
      const block = blockAsText(node);
      if (block) blocks.push(block);
    } else line += lineAsText(node);
  }
  endLine();
  return blocks;
}

function blockAsText(block: Element): string {
  switch (block.localName) {
    case "ul":
    case "ol":
      return listAsText(block);
    case "table": {
      const rows = [...block.querySelectorAll("tr")];
      const cells = (row: Element) =>
        [...row.children].map((cell) => textIn(cell).replaceAll("\n", " "));
      // Between two tabs, a table calculation takes each cell as one.
      return rows.map((row) => cells(row).join("\t")).join("\n");
    }
    case "pre":
      return block.textContent.trimEnd();
    case "blockquote":
      return blocksAsText(block).join("\n\n");
    default:
      return block.matches(".formula") ? lineAsText(block) : textIn(block);
  }
}

function listAsText(list: Element): string {
  const first = list instanceof HTMLOListElement ? list.start : null;
  const items = [...list.children].map((item, index) => {
    const mark = first === null ? "• " : `${first + index}. `;
    const content = blocksAsText(item).join("\n");
    return mark + content.replaceAll("\n", `\n${" ".repeat(mark.length)}`);
  });
  return items.join("\n");
}

const textIn = (node: Node) =>
  [...node.childNodes].map(lineAsText).join("").replace(/ *\n */g, "\n").trim();

function lineAsText(node: Node): string {
  if (!(node instanceof Element)) return (node.textContent ?? "").replace(/[ \t\n]+/g, " ");
  if (node.matches(".formula")) {
    const math = mathOf(node);
    return math ? readableFormula(math) : node.textContent;
  }
  if (node.localName === "br") return "\n";
  if (node.localName === "input") return boxOf(node);
  const content = [...node.childNodes].map(lineAsText).join("");
  const address = node.matches("button.link") ? node.getAttribute("title") : null;
  return address && address !== content ? `${content} (${address})` : content;
}
