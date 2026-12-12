import { Slice, type Node as PmNode } from "@tiptap/pm/model";
import { describe, expect, it } from "vitest";
import { engineSchema } from "./engine-schema";
import { openMarkdown, serializeMarkdown } from "./markdown-document";

// Rule, from a reported bug (a list whose items hold styled text turned into a "Markdown source" block after an empty
// item was added under one of them) and the spec's Saving rules (what the editor writes reads back as what it
// shows): the file the visual editor writes for an outline of lists, with any of its items left empty and the rest
// holding styled text, opens again as the same lists, with the same items in the same nesting, each with its text
// (none where it was left empty), its box and its spacing, and nothing kept as Markdown source.
//
// Bounded check: every outline shape of up to five items, with every choice of which items are left empty, in a
// bullet, a numbered and a task outline. In the task outline the items holding text are task items and the emptied
// ones plain items; task-item-empty.bounded.test.ts checks emptied task items. The expected outline is the one the
// document was built from, never read from the engine.

const MAX_ITEMS = 5;
const LABELS = ["a", "b", "c", "d", "e"];
const KINDS = ["bullet", "ordered", "task"] as const;
type Kind = (typeof KINDS)[number];
/** Shapes (the Catalan number) x 2^n choices of emptied items x the three kinds, for n from 1 to MAX_ITEMS. */
const CASES = (1 * 2 + 2 * 4 + 5 * 8 + 14 * 16 + 42 * 32) * KINDS.length;

type Item = { label: string; empty: boolean; children: Item[] };
/** What a document shows: its lists, items and paragraphs, each item with its text, its box, its spacing and its nested blocks. */
type Shown = { list: string; spread: boolean; items: ShownItem[] } | { paragraph: string } | { source: string };
type ShownItem = { task: boolean; spread: boolean; text: string; blocks: Shown[] };

/** Every outline shape of exactly `count` items, in a fixed order; an item is the list of its children. */
function shapes(count: number): unknown[][][] {
  if (count === 0) return [[]];
  const all: unknown[][][] = [];
  for (let first = 1; first <= count; first += 1) {
    for (const children of shapes(first - 1)) {
      for (const rest of shapes(count - first)) all.push([children, ...rest]);
    }
  }
  return all;
}

/** The shape's items labelled in reading order, item `i` left empty where bit `i` of `empties` is set. */
function outline(shape: unknown[][], empties: number): Item[] {
  let next = 0;
  const build = (items: unknown[][]): Item[] => items.map((children) => {
    const index = next++;
    return { label: LABELS[index]!, empty: (empties & (1 << index)) !== 0, children: build(children as unknown[][]) };
  });
  return build(shape);
}

/** An item's text before it is emptied: a link around italics, CJK text and bold, as in the reported list. */
const styled = (label: string) => `[*${label}*](https://example.com/${label}) 指出 **${label}**`;
/** The same text as `show` sums it up. */
const shownStyled = (label: string) => `italic+link:${label}| 指出 |bold:${label}`;

/** The outline written by hand, every item with its text; the items to be emptied are plain items in a task outline. */
function markdown(items: Item[], kind: Kind): string {
  const lines: string[] = [];
  const write = (list: Item[], depth: number) => {
    list.forEach((item, index) => {
      const marker = kind === "ordered" ? `${"   ".repeat(depth)}${index + 1}. ` : `${"  ".repeat(depth)}- `;
      lines.push(`${marker}${kind === "task" && !item.empty ? "[ ] " : ""}${styled(item.label)}`);
      write(item.children, depth + 1);
    });
  };
  write(items, 0);
  return `${lines.join("\n")}\n`;
}

function expected(items: Item[], kind: Kind): Shown {
  const list = kind === "ordered" ? "orderedList" : kind === "task" && items.every((item) => !item.empty) ? "taskList" : "bulletList";
  // The outline is written tight, every list and item with no blank line in it.
  return {
    list,
    spread: false,
    items: items.map((item) => ({
      task: kind === "task" && !item.empty,
      spread: false,
      text: item.empty ? "" : shownStyled(item.label),
      blocks: item.children.length ? [expected(item.children, kind)] : [],
    })),
  };
}

function inlineText(paragraph: PmNode): string {
  const parts: string[] = [];
  paragraph.forEach((child) => {
    const marks = child.marks.map((mark) => mark.type.name).sort().join("+");
    parts.push(`${marks ? `${marks}:` : ""}${child.text ?? child.type.name}`);
  });
  return parts.join("|");
}

function show(node: PmNode): Shown {
  if (node.type.name === "paragraph") return { paragraph: inlineText(node) };
  if (!/List$/.test(node.type.name)) return { source: node.textContent };
  const items: ShownItem[] = [];
  node.forEach((item) => {
    const blocks: Shown[] = [];
    item.forEach((child, _offset, index) => { if (index > 0) blocks.push(show(child)); });
    items.push({ task: item.type.name === "taskItem", spread: Boolean(item.attrs.spread), text: item.firstChild ? inlineText(item.firstChild) : "", blocks });
  });
  return { list: node.type.name, spread: Boolean(node.attrs.spread), items };
}

function emptied(doc: PmNode, items: Item[]): PmNode {
  const labels = new Set<string>();
  const walk = (list: Item[]) => list.forEach((item) => { if (item.empty) labels.add(item.label); walk(item.children); });
  walk(items);
  const ranges: [number, number][] = [];
  doc.descendants((node, pos) => {
    const label = [...labels].find((each) => node.type.name === "paragraph" && inlineText(node) === shownStyled(each));
    if (label) ranges.push([pos + 1, pos + node.nodeSize - 1]);
    return node.type.name !== "paragraph";
  });
  expect(ranges).toHaveLength(labels.size);
  return ranges.reverse().reduce((current, [from, to]) => current.replace(from, to, Slice.empty), doc);
}

describe("lists with empty items", () => {
  it(`read back as written, in every outline of up to ${MAX_ITEMS} items with any of them empty`, () => {
    const schema = engineSchema();
    let cases = 0;
    const failures: string[] = [];
    for (let count = 1; count <= MAX_ITEMS; count += 1) {
      for (const shape of shapes(count)) {
        for (let empties = 0; empties < 1 << count; empties += 1) {
          for (const kind of KINDS) {
            cases += 1;
            const items = outline(shape, empties);
            const opened = openMarkdown(markdown(items, kind), schema);
            if ("unavailable" in opened) throw new Error(opened.unavailable);
            const written = serializeMarkdown(emptied(opened.doc, items), opened.baseline);
            const reopened = openMarkdown(written.text, schema);
            const shown = "unavailable" in reopened ? reopened.unavailable : reopened.doc.children.map(show);
            const want = [expected(items, kind)];
            if (!written.verified || JSON.stringify(shown) !== JSON.stringify(want)) {
              failures.push(`${kind} ${JSON.stringify(written.text)} verified=${written.verified}\n  shown ${JSON.stringify(shown)}\n  want  ${JSON.stringify(want)}`);
            }
          }
        }
      }
    }
    expect(cases).toBe(CASES);
    expect(failures.slice(0, 5)).toEqual([]);
    // About five thousand cases: a few seconds on a laptop, several times that on a busy runner.
  }, 120_000);
});
