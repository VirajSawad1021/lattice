import { act, cleanup, createEvent, fireEvent, render, screen } from "@testing-library/react";
import type { Node as PmNode } from "@tiptap/pm/model";
import { TextSelection } from "@tiptap/pm/state";
import type { Editor } from "@tiptap/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { LatticeVisualMarkdownEditor } from "./lattice-visual-editor";
import { openMarkdown, serializeMarkdown } from "./markdown-document";

// Rules, from two reported bugs (Shift-Tab on a plain item nested in a list that starts with a task item sent it to the
// top level; Tab on an item already as deep as it can go moved the focus to a code block's language field further down
// the page) and the spec's R-BLK-19 (a list may mix task and plain items, and is a task list only while every item has
// a box):
//  1. Tab moves the items the selection covers, in the nearest list around it, to the end of the children of the item
//     before them; Shift-Tab moves them out to the list that holds their parent, right after it, and the items after
//     them become their children; at the top level Shift-Tab gives them back as paragraphs. Whether each item has a
//     box changes none of this.
//  2. The file the editor writes reads back as the lists the editor shows, each list of the same type.
//  3. Neither key leaves the editor, whether or not it moved anything: its default, the web view moving the focus to
//     the next control on the page, never runs.
//
// Bounded check: every outline of up to four items, each item a task item or a plain one, with each key pressed over
// every selection from the start of one item's text to the end of the same or a later item's. The expected outline is
// worked out below from rule 1 on a plain tree, never by the editor.

const MAX_ITEMS = 4;
const LABELS = ["a", "b", "c", "d"];
/** For each count n: shapes (the Catalan number) x 2^n box choices x n(n+1)/2 selections x 2 keys. */
const CASES = 1 * 2 * 1 * 2 + 2 * 4 * 3 * 2 + 5 * 8 * 6 * 2 + 14 * 16 * 10 * 2;

type Item = { label: string; task: boolean; children: Item[] };
/** What a document shows: its top-level lists and paragraphs, each item with its text, its box and its nested lists. */
type Shown = { list: string; items: ShownItem[] } | { paragraph: string };
type ShownItem = { label: string; task: boolean; lists: Shown[] };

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

/** The shape's items labelled in reading order, item `i` boxed where bit `i` of `boxes` is set. */
function outline(shape: unknown[][], boxes: number): Item[] {
  let next = 0;
  const build = (items: unknown[][]): Item[] => items.map((children) => {
    const index = next++;
    return { label: LABELS[index]!, task: (boxes & (1 << index)) !== 0, children: build(children as unknown[][]) };
  });
  return build(shape);
}

function markdown(items: Item[]): string {
  const lines: string[] = [];
  const write = (list: Item[], depth: number) => {
    for (const item of list) {
      lines.push(`${"  ".repeat(depth)}- ${item.task ? "[ ] " : ""}${item.label}`);
      write(item.children, depth + 1);
    }
  };
  write(items, 0);
  return `${lines.join("\n")}\n`;
}

/** The sibling indices from the top level down to the item labelled `label`. */
function pathTo(items: Item[], label: string): number[] {
  for (const [index, item] of items.entries()) {
    if (item.label === label) return [index];
    const below = pathTo(item.children, label);
    if (below.length) return [index, ...below];
  }
  return [];
}

const listAt = (items: Item[], path: number[]) => path.reduce((list, index) => list[index]!.children, items);

/** Rule 1 on a copy of the outline, the selection running from item `from` to item `to`. */
function expected(items: Item[], from: string, to: string, outdent: boolean): Shown[] {
  const tree = structuredClone(items);
  const start = pathTo(tree, from);
  const end = pathTo(tree, to);
  let common = 0;
  while (common < start.length && common < end.length && start[common] === end[common]) common += 1;
  // The nearest list holding both ends: the one holding `from` when `to` is `from` or below it.
  const depth = Math.min(common, start.length - 1);
  const siblings = listAt(tree, start.slice(0, depth));
  const first = start[depth]!;
  const last = end[depth]!;
  const shown = (list: Item[]): Shown => ({ list: "list", items: list.map(item) });
  const item = (entry: Item): ShownItem => ({ label: entry.label, task: entry.task, lists: entry.children.length ? [shown(entry.children)] : [] });
  if (!outdent) {
    if (first > 0) siblings[first - 1]!.children.push(...siblings.splice(first, last - first + 1));
    return [shown(tree)];
  }
  if (depth === 0) {
    return [
      ...(first > 0 ? [shown(tree.slice(0, first))] : []),
      ...tree.slice(first, last + 1).flatMap((entry) => [{ paragraph: entry.label }, ...(entry.children.length ? [shown(entry.children)] : [])]),
      ...(last + 1 < tree.length ? [shown(tree.slice(last + 1))] : []),
    ];
  }
  const moved = siblings.splice(first, last - first + 1);
  moved[moved.length - 1]!.children.push(...siblings.splice(first));
  listAt(tree, start.slice(0, depth - 1)).splice(start[depth - 1]! + 1, 0, ...moved);
  return [shown(tree)];
}

/** What `doc` shows, its lists named by type, or by `list` alone where `typed` is false. */
function shownIn(doc: PmNode, typed: boolean): Shown[] {
  const block = (node: PmNode): Shown => {
    if (node.type.name === "paragraph") return { paragraph: node.textContent };
    const items: ShownItem[] = [];
    node.forEach((entry) => {
      const lists: Shown[] = [];
      entry.forEach((child, _offset, index) => { if (index > 0) lists.push(block(child)); });
      items.push({ label: entry.firstChild!.textContent, task: entry.type.name === "taskItem", lists });
    });
    return { list: typed ? node.type.name : "list", items };
  };
  const blocks: Shown[] = [];
  doc.forEach((node) => blocks.push(block(node)));
  return blocks;
}

function textBounds(doc: PmNode, label: string): { start: number; end: number } {
  let found = { start: -1, end: -1 };
  doc.descendants((node, pos) => {
    if (found.start < 0 && node.type.name === "paragraph" && node.textContent === label) found = { start: pos + 1, end: pos + 1 + node.content.size };
    return found.start < 0;
  });
  return found;
}

const surface = () => screen.getByRole("textbox", { name: "Markdown document editor" }) as HTMLElement & { editor: Editor };

afterEach(() => cleanup());

describe("Tab and Shift-Tab, over every outline of up to four items with any mix of task and plain items", () => {
  it("move the selected items one level, write lists that read back as shown, and keep the focus in the editor", () => {
    const failures: string[] = [];
    let cases = 0;
    for (let count = 1; count <= MAX_ITEMS; count += 1) {
      for (const shape of shapes(count)) {
        for (let boxes = 0; boxes < 1 << count; boxes += 1) {
          const items = outline(shape, boxes);
          const text = markdown(items);
          render(
            <LatticeVisualMarkdownEditor
              text={text} activePath="notes.md" onChangeMarkdown={vi.fn(() => true)} onUndo={() => true} onRedo={() => true} editable
              listFolds={{ folds: [], onChange: () => {} }}
            />,
          );
          const editor = surface().editor;
          const original = editor.state.doc;
          const opened = openMarkdown(text, editor.schema);
          if ("unavailable" in opened) throw new Error(`${JSON.stringify(text)} did not open: ${opened.unavailable}`);
          for (let from = 0; from < count; from += 1) {
            for (let to = from; to < count; to += 1) {
              for (const outdent of [false, true]) {
                act(() => { editor.view.dispatch(editor.state.tr.replaceWith(0, editor.state.doc.content.size, original.content).setMeta("addToHistory", false)); });
                const anchor = textBounds(editor.state.doc, LABELS[from]!).start;
                const head = textBounds(editor.state.doc, LABELS[to]!).end;
                act(() => {
                  editor.view.focus();
                  editor.view.dispatch(editor.state.tr.setSelection(TextSelection.create(editor.state.doc, anchor, head)));
                });
                const key = createEvent.keyDown(surface(), { key: "Tab", shiftKey: outdent });
                act(() => { fireEvent(surface(), key); });
                cases += 1;
                const label = `${JSON.stringify(text)}: ${outdent ? "Shift-Tab" : "Tab"} from ${LABELS[from]} to ${LABELS[to]}`;
                if (!key.defaultPrevented) failures.push(`${label}: the key was left to the web view, which moves the focus out of the editor`);
                const doc = editor.state.doc;
                const want = expected(items, LABELS[from]!, LABELS[to]!, outdent);
                if (JSON.stringify(shownIn(doc, false)) !== JSON.stringify(want)) {
                  failures.push(`${label}: showed ${JSON.stringify(shownIn(doc, false))}, expected ${JSON.stringify(want)}`);
                  continue;
                }
                const written = serializeMarkdown(doc, opened.baseline).text;
                const reread = openMarkdown(written, editor.schema);
                if ("unavailable" in reread || JSON.stringify(shownIn(reread.doc, true)) !== JSON.stringify(shownIn(doc, true))) {
                  failures.push(`${label}: wrote ${JSON.stringify(written)}, which reads back otherwise than ${JSON.stringify(shownIn(doc, true))}`);
                  continue;
                }
                const { selection } = editor.state;
                if (selection.from !== textBounds(doc, LABELS[from]!).start || selection.to !== textBounds(doc, LABELS[to]!).end) {
                  failures.push(`${label}: the selection did not stay on the moved text`);
                }
              }
            }
          }
          cleanup();
        }
      }
    }
    expect(failures.slice(0, 10)).toEqual([]);
    // Every outline, box choice, selection and key above is a case; a change that skips some fails here.
    expect(cases).toBe(CASES);
  }, 240_000);
});
