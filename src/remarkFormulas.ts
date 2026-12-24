import remarkMath from "remark-math";

// As much of the types of unified, micromark and mdast as is needed here. The app gets these packages only through
// others, so their own types cannot be imported.
type Node = {
  type: string;
  children?: Node[];
  position?: { start: { offset?: number } };
  /** What stands beside the signs at the beginning of a block. */
  meta?: string | null;
  value?: string;
  /** How many lines with the signs a block has. Counted below, and not a part of mdast. */
  fences?: number;
};
type Tokenizer = (this: { now: () => { offset: number } }, ...states: unknown[]) => unknown;
type Extensions = {
  micromarkExtensions: { flow: Record<number, { tokenize: Tokenizer }> }[];
  fromMarkdownExtensions: unknown[];
};
type Processor = {
  parser?: (text: string, file: never) => Node;
  data: () => object;
};

const DOLLAR = 36;

/** Where the first block begins that is not exactly one formula between two lines with only the signs. */
function brokenBlock({ type, children = [], position, meta, value, fences }: Node): number | null {
  if (type === "math") {
    const isWhole = fences === 2 && !meta && !value?.includes("$$");
    return isWhole ? null : position?.start.offset ?? null;
  }
  for (const child of children) {
    const found = brokenBlock(child);
    if (found !== null) return found;
  }
  return null;
}

/**
 * Finds formulas between two dollar signs on each side, see `src-tauri/src/agent/instructions.md`. A single sign
 * belongs to a price.
 *
 * `$$` at the beginning of a line opens a block, which only ends at a line with nothing but `$$`. While a formula
 * still arrives, or when more stands beside its signs, the block would lose a part of the formula or swallow the rest
 * of the message. Then the text is read again without this block: its formula ends at its signs like one in a sentence,
 * and without an end it stays text.
 */
export function remarkFormulas(this: Processor) {
  remarkMath.call(this as never, { singleDollarTextMath: false });
  const { micromarkExtensions, fromMarkdownExtensions } = this.data() as Extensions;
  const { flow } = micromarkExtensions.at(-1)!;
  const block = flow[DOLLAR];
  // Only for one text: react-markdown makes a new processor each time.
  const refused = new Set<number>();
  flow[DOLLAR] = {
    ...block,
    tokenize(effects, ok, nok) {
      return refused.has(this.now().offset) ? nok : block.tokenize.call(this, effects, ok, nok);
    },
  };
  fromMarkdownExtensions.push({
    enter: {
      mathFlowFence(this: { stack: Node[] }) {
        const node = this.stack.findLast(({ type }) => type === "math")!;
        node.fences = (node.fences ?? 0) + 1;
      },
    },
  });

  const parse = this.parser!;
  const parseWithoutBroken: typeof parse = (text, file) => {
    const tree = parse(text, file);
    const broken = brokenBlock(tree);
    if (broken === null) return tree;
    refused.add(broken);
    return parseWithoutBroken(text, file);
  };
  this.parser = parseWithoutBroken;
}
