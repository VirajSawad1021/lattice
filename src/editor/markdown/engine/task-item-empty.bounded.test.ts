import type { Node as PmNode } from "@tiptap/pm/model";
import { Transform } from "@tiptap/pm/transform";
import { describe, expect, it } from "vitest";
import { engineSchema } from "./engine-schema";
import { openMarkdown, serializeMarkdown, type OpenedMarkdown } from "./markdown-document";

// Rules, from the bug that clearing the text of a task item saved it without its box ("-" for "- [ ] Survey plan"),
// so the file reopened with a plain item where the task was:
//  1. When the editor saves a list with any of its task items' text cleared, reopening the saved file gives back the
//     same items, at the same levels, in the same kinds of lists, each with the same box (or none) and the same text.
//  2. Typing the cleared text back in saves the file exactly as it was before it was cleared.
//
// Bounded check: every outline of up to MAX_ITEMS items, each item plain or with an unchecked, checked or uppercase
// checked box, written in each spelling below, with every set of its task items cleared. The expected items are the
// outline's own, worked out from its shape before saving, and the expected file after typing the text back is the
// file as first written; neither is the code's answer.

const MAX_ITEMS = 3;
const LABELS = ["Survey plan", "Collect papers", "Draft related work", "Run experiments"];
/** An item's box as written: none, unchecked, checked, or checked with an uppercase `X`. */
const BOXES = [null, " ", "x", "X"] as const;
type Box = (typeof BOXES)[number];
/**
 * The cases the loops make, counted from the outlines' shapes alone: each item is plain or one of three boxes, kept or
 * cleared, so 7 choices; there are Catalan(n) outlines of n items (1, 2, 5 for 1 to 3), and six spellings.
 */
const CASES = 6 * (1 * 7 + 2 * 7 ** 2 + 5 * 7 ** 3);

const SPELLINGS = [
  { name: "-", marker: "- ", indent: "  ", ordered: false, quote: "" },
  { name: "*", marker: "* ", indent: "  ", ordered: false, quote: "" },
  { name: "+", marker: "+ ", indent: "  ", ordered: false, quote: "" },
  { name: "numbered", marker: "1. ", indent: "   ", ordered: true, quote: "" },
  { name: "numbered with )", marker: "1) ", indent: "   ", ordered: true, quote: "" },
  { name: "-, in a quote", marker: "- ", indent: "  ", ordered: false, quote: "> " },
];
type Spelling = (typeof SPELLINGS)[number];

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

/** Each item of the outline in reading order: its level, and the reading-order index of the first item of its list. */
function flatten(outline: Item[], depth = 0, offset = 0): { depth: number; list: number }[] {
  const flat: { depth: number; list: number }[] = [];
  for (const children of outline) {
    flat.push({ depth, list: offset });
    flat.push(...flatten(children, depth + 1, offset + flat.length));
  }
  return flat;
}

/** Every assignment of a box to each of `count` items, in a fixed order. */
function boxings(count: number): Box[][] {
  if (count === 0) return [[]];
  return boxings(count - 1).flatMap((rest) => BOXES.map((box) => [box, ...rest]));
}

function markdown(flat: { depth: number }[], boxes: readonly Box[], spelling: Spelling): string {
  const lines = flat.map(({ depth }, index) => {
    const box = boxes[index];
    return `${spelling.quote}${spelling.indent.repeat(depth)}${spelling.marker}${box == null ? "" : `[${box}] `}${LABELS[index]}`;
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

/** The items of `doc` in reading order: where each is, and its level, list type, box and text. */
function items(doc: PmNode): { pos: number; line: string }[] {
  const found: { pos: number; line: string }[] = [];
  doc.descendants((node, pos, parent) => {
    if (node.type.name !== "listItem" && node.type.name !== "taskItem") return true;
    const $pos = doc.resolve(pos);
    let depth = -1;
    for (let level = 0; level <= $pos.depth; level += 1) if (isList($pos.node(level))) depth += 1;
    const box = node.type.name !== "taskItem" ? null : !node.attrs.checked ? " " : node.attrs.marker === "X" ? "X" : "x";
    found.push({ pos, line: `${depth} ${parent!.type.name} ${JSON.stringify(box)} ${JSON.stringify(node.firstChild?.textContent ?? "")}` });
    return true;
  });
  return found;
}

describe(`task items with their text cleared, over every outline of up to ${MAX_ITEMS} items`, () => {
  it("read back with the same boxes after save and reopen, and typed back in save the file as it was", () => {
    const failures: string[] = [];
    let cases = 0;
    for (let count = 1; count <= MAX_ITEMS; count += 1) {
      for (const outline of outlines(count)) {
        const flat = flatten(outline);
        for (const boxes of boxings(count)) {
          const tasks = flat.flatMap((_, index) => (boxes[index] == null ? [] : [index]));
          // A list is a task list exactly when it is unordered and every item in it has a box (spec R-BLK-19).
          const listType = (index: number, spelling: Spelling) => {
            if (spelling.ordered) return "orderedList";
            const siblings = flat.flatMap((entry, at) => (entry.list === flat[index]!.list && entry.depth === flat[index]!.depth ? [at] : []));
            return siblings.every((at) => boxes[at] != null) ? "taskList" : "bulletList";
          };
          for (const spelling of SPELLINGS) {
            const source = markdown(flat, boxes, spelling);
            for (let set = 0; set < 1 << tasks.length; set += 1) {
              cases += 1;
              const cleared = tasks.filter((_, bit) => set & (1 << bit));
              const label = `${JSON.stringify(source)} with ${cleared.map((index) => LABELS[index]).join(", ") || "nothing"} cleared`;
              const expected = flat.map(({ depth }, index) => (
                `${depth} ${listType(index, spelling)} ${JSON.stringify(boxes[index])} ${JSON.stringify(cleared.includes(index) ? "" : LABELS[index])}`
              ));

              // Rule 1: clear the items' text, save, reopen. An item's text starts two positions in: past the item and its paragraph.
              const opened = open(source);
              const before = items(opened.doc);
              const edit = new Transform(opened.doc);
              for (const index of [...cleared].reverse()) {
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

              // Rule 2: type the text back in and save again.
              const refill = new Transform(reopened.doc);
              for (const index of [...cleared].reverse()) refill.insert(read[index]!.pos + 2, schema.text(LABELS[index]!));
              const again = serializeMarkdown(refill.doc, reopened.baseline).text;
              if (again !== source) failures.push(`${label}: saved as ${JSON.stringify(written)}, typed back in as ${JSON.stringify(again)}`);
            }
          }
        }
      }
    }
    expect(failures.slice(0, 20)).toEqual([]);
    // Every outline, set of boxes, spelling and set of cleared items above is a case; a change that skips some fails here.
    expect(cases).toBe(CASES);
  }, 120_000);
});
