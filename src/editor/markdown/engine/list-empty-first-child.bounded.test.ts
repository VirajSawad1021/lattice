import type { Node as PmNode } from "@tiptap/pm/model";
import { Transform } from "@tiptap/pm/transform";
import type { Nodes } from "mdast";
import { describe, expect, it } from "vitest";
import { engineSchema } from "./engine-schema";
import { openMarkdown, serializeMarkdown, type OpenedMarkdown } from "./markdown-document";
import { parseMarkdownTree } from "./markdown-syntax";

// Rules, from the bugs that an empty first child under a numbered, "*" or "+" item came back as the parent's text
// (CommonMark lets no empty item interrupt a paragraph), and that one under a "-" item, saved as a lone "-" under the
// text, showed in other Markdown tools as a heading with the empty item gone; and the spec's Saving rules (what the
// editor writes reads back as what it shows):
//  1. When the editor saves such a list with any of its items that have nothing nested left empty, the saved file reads
//     back as the same items, at the same levels, in the same kinds of lists, with the same text, both in the editor
//     and in a plain CommonMark reader, which is how other Markdown tools read it.
//  2. Typing the emptied items' text back in saves the file exactly as it was before they were emptied: the blank line
//     the editor keeps above an empty first item makes no item and no list loose.
//  3. A "-" list saved by earlier versions, each emptied item a lone "-" tight under the line before it, still opens in
//     the editor as those same items.
//
// Bounded check: every outline of up to five items, written in each spelling below, with every set of its items that
// have nothing nested emptied. The expected items are the outline's own, worked out from its shape before saving, and
// the expected file after typing the text back is the file as first written; neither is the code's answer.

const MAX_ITEMS = 5;
const LABELS = ["Survey plan", "Collect papers", "Draft related work", "Run experiments", "Write up"];
/**
 * The cases the loops make, counted from the outlines' shapes alone: an outline of n items with k items that have
 * nothing nested has 2^k sets to empty, and summed over every outline of 1 to 5 items that is 2 + 6 + 22 + 90 + 394
 * (the large Schröder numbers), for each of the seven spellings.
 */
const CASES = 7 * 514;
/** Rule 3's cases: the same outlines and sets, in the two "-" spellings. */
const OLD_FORM_CASES = 2 * 514;

const SPELLINGS = [
  { name: "numbered", marker: "1. ", indent: "   ", list: "orderedList", quote: "" },
  { name: "numbered with )", marker: "1) ", indent: "   ", list: "orderedList", quote: "" },
  { name: "*", marker: "* ", indent: "  ", list: "bulletList", quote: "" },
  { name: "+", marker: "+ ", indent: "  ", list: "bulletList", quote: "" },
  { name: "numbered, in a quote", marker: "1. ", indent: "   ", list: "orderedList", quote: "> " },
  { name: "-", marker: "- ", indent: "  ", list: "bulletList", quote: "" },
  { name: "-, in a quote", marker: "- ", indent: "  ", list: "bulletList", quote: "> " },
];

/** An item is the list of its children; an outline is a list of items. */
type Item = Item[];

/** Every outline of exactly `count` items, in a fixed order. */
function outlines(count: number): Item[][] {
  if (count === 0) return [[]];
  const all: Item[][] = [];
  for (let first = 1; first <= count; first += 1) {
    for (const children of outlines(first - 1)) {
      for (const rest of outlines(count - first)) all.push([children, ...rest]);
    }
  }
  return all;
}

/** Each item of the outline in reading order: its level and whether it has nothing nested. */
function flatten(outline: Item[], depth = 0): { depth: number; leaf: boolean }[] {
  return outline.flatMap((children) => [{ depth, leaf: children.length === 0 }, ...flatten(children, depth + 1)]);
}

/** The outline as Markdown; each item in `bare` is its marker alone, as earlier versions saved an emptied item. */
function markdown(outline: Item[], spelling: (typeof SPELLINGS)[number], bare: number[] = []): string {
  const lines = flatten(outline).map(({ depth }, index) => {
    const prefix = `${spelling.quote}${spelling.indent.repeat(depth)}`;
    return bare.includes(index) ? `${prefix}${spelling.marker.trimEnd()}` : `${prefix}${spelling.marker}${LABELS[index]}`;
  });
  return `${lines.join("\n")}\n`;
}

const schema = engineSchema();
const open = (text: string): OpenedMarkdown => {
  const opened = openMarkdown(text, schema);
  if ("unavailable" in opened) throw new Error(`${JSON.stringify(text)} did not open`);
  return opened;
};
const isList = (node: PmNode) => ["bulletList", "orderedList", "taskList"].includes(node.type.name);

/** The items of `doc` in reading order: where each is, and its level, list type and text. */
function items(doc: PmNode): { pos: number; node: PmNode; line: string }[] {
  const found: { pos: number; node: PmNode; line: string }[] = [];
  doc.descendants((node, pos, parent) => {
    if (node.type.name !== "listItem" && node.type.name !== "taskItem") return true;
    const $pos = doc.resolve(pos);
    let depth = -1;
    for (let level = 0; level <= $pos.depth; level += 1) if (isList($pos.node(level))) depth += 1;
    found.push({ pos, node, line: `${depth} ${parent!.type.name} ${JSON.stringify(node.firstChild?.textContent ?? "")}` });
    return true;
  });
  return found;
}

/** The items a plain CommonMark reader finds in `text`, in reading order, as `items` writes them. */
function commonMarkItems(text: string): string[] {
  const lines: string[] = [];
  const walk = (node: Nodes, depth: number) => {
    if (node.type === "list") {
      for (const item of node.children) {
        const head = item.children[0];
        const words = head?.type === "paragraph" ? head.children.map((child) => ("value" in child ? child.value : `<${child.type}>`)).join("") : "";
        lines.push(`${depth} ${node.ordered ? "orderedList" : "bulletList"} ${JSON.stringify(words)}`);
        for (const child of item.children) walk(child, depth + 1);
      }
    } else if ("children" in node) {
      for (const child of node.children) walk(child, depth);
    }
  };
  walk(parseMarkdownTree(text), 0);
  return lines;
}

describe("empty items in a list, over every outline of up to five items", () => {
  it("read back as the same items in the editor and in CommonMark, and typed back in save the file as it was", () => {
    const failures: string[] = [];
    let cases = 0;
    for (let count = 1; count <= MAX_ITEMS; count += 1) {
      for (const outline of outlines(count)) {
        const flat = flatten(outline);
        const leaves = flat.flatMap((entry, index) => (entry.leaf ? [index] : []));
        for (const spelling of SPELLINGS) {
          const source = markdown(outline, spelling);
          for (let set = 0; set < 1 << leaves.length; set += 1) {
            cases += 1;
            const emptied = leaves.filter((_, bit) => set & (1 << bit));
            const label = `${JSON.stringify(source)} with ${emptied.map((index) => LABELS[index]).join(", ") || "nothing"} emptied`;
            const expected = flat.map(({ depth }, index) => `${depth} ${spelling.list} ${JSON.stringify(emptied.includes(index) ? "" : LABELS[index])}`);

            // Rule 1: empty the items, save, reopen.
            const opened = open(source);
            const edit = new Transform(opened.doc);
            const before = items(opened.doc);
            for (const index of [...emptied].reverse()) {
              const text = before[index]!.pos + 2;
              edit.delete(text, text + LABELS[index]!.length);
            }
            const written = serializeMarkdown(edit.doc, opened.baseline).text;
            const reopened = open(written);
            const read = items(reopened.doc);
            if (JSON.stringify(read.map((entry) => entry.line)) !== JSON.stringify(expected)) {
              failures.push(`${label}: ${JSON.stringify(written)} reads back as ${JSON.stringify(read.map((entry) => entry.line))}`);
              continue;
            }
            const elsewhere = commonMarkItems(written);
            if (JSON.stringify(elsewhere) !== JSON.stringify(expected)) {
              failures.push(`${label}: ${JSON.stringify(written)} reads in CommonMark as ${JSON.stringify(elsewhere)}`);
              continue;
            }

            // Rule 2: type the text back in and save again.
            const refill = new Transform(reopened.doc);
            for (const index of [...emptied].reverse()) refill.insert(read[index]!.pos + 2, schema.text(LABELS[index]!));
            const again = serializeMarkdown(refill.doc, reopened.baseline).text;
            if (again !== source) failures.push(`${label}: saved as ${JSON.stringify(written)}, typed back in as ${JSON.stringify(again)}`);
          }
        }
      }
    }
    expect(failures.slice(0, 20)).toEqual([]);
    // Every outline, spelling and set of emptied items above is a case; a change that skips some fails here.
    expect(cases).toBe(CASES);
  }, 120_000);

  it("open as the same items from a - list saved by earlier versions, a lone - for each emptied item", () => {
    const failures: string[] = [];
    let cases = 0;
    for (let count = 1; count <= MAX_ITEMS; count += 1) {
      for (const outline of outlines(count)) {
        const flat = flatten(outline);
        const leaves = flat.flatMap((entry, index) => (entry.leaf ? [index] : []));
        for (const spelling of SPELLINGS.filter((entry) => entry.marker === "- ")) {
          for (let set = 0; set < 1 << leaves.length; set += 1) {
            cases += 1;
            const emptied = leaves.filter((_, bit) => set & (1 << bit));
            const saved = markdown(outline, spelling, emptied);
            const expected = flat.map(({ depth }, index) => `${depth} ${spelling.list} ${JSON.stringify(emptied.includes(index) ? "" : LABELS[index])}`);
            const read = items(open(saved).doc).map((entry) => entry.line);
            if (JSON.stringify(read) !== JSON.stringify(expected)) failures.push(`${JSON.stringify(saved)} opens as ${JSON.stringify(read)}`);
          }
        }
      }
    }
    expect(failures.slice(0, 20)).toEqual([]);
    expect(cases).toBe(OLD_FORM_CASES);
  }, 120_000);
});
