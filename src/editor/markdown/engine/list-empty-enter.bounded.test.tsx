import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import type { Node as PmNode } from "@tiptap/pm/model";
import { TextSelection } from "@tiptap/pm/state";
import type { Editor } from "@tiptap/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { LatticeVisualMarkdownEditor } from "./lattice-visual-editor";
import { hasNestedList, isItem, isList } from "./list-fold-model";
import { zoomTo, zoomedPos } from "./list-zoom";
import { openMarkdown, serializeMarkdown } from "./markdown-document";

// Rules, from the ask (Enter in an empty list item adds another empty item at the same level, as Dynalist does, so
// several empty items can stand in a row, where it turned the item into a paragraph):
//  1. Enter in an empty item with nothing nested adds one empty item of the same type right after it, at the same
//     level, puts the caret in that new item, and leaves every other item and the zoom as they were. (After a boxed
//     item in a bullet or numbered list the new item is a plain one, list-item-styles.ts; no outline here has one.)
//  2. The Markdown the editor then writes reads back as the same items, at the same levels, with the same text, in the
//     same kind of list (bulleted or numbered).
//
// Rule 2 holds for an empty first child only in a "-" list: CommonMark lets no empty item, and no numbered list that
// starts past 1, interrupt the parent's text, so "1." or "*" lines under it read back as that text. That was so before
// Enter could add empty items, for the one empty first child Enter at the end of a parent makes; it is not checked here.
//
// Bounded check: every outline of up to five items, written as a "-" list, a "*" list, a numbered list and a
// checklist, with each item that has nothing nested emptied in turn, not zoomed or zoomed into each item above it, and
// Enter pressed once and twice. The expected items are the outline's own with the new empty ones after the emptied
// item, worked out from the outline before the key, never the code's answer.

const MAX_ITEMS = 5;
const LABELS = ["a", "b", "c", "d", "e"];
/**
 * The cases the loops below make, counted from the outlines' shapes alone: each of the four kinds of list, each item
 * with nothing nested at depth `d` (`d + 1` zoom choices: none or each item above it), two presses.
 */
const CASES = 2728;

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

const KINDS = [
  { name: "bulleted", marker: "- ", indent: "  ", emptyFirstChild: true },
  { name: "starred", marker: "* ", indent: "  ", emptyFirstChild: false },
  { name: "numbered", marker: "1. ", indent: "   ", emptyFirstChild: false },
  { name: "checklist", marker: "- [ ] ", indent: "  ", emptyFirstChild: true },
];

function markdown(outline: Item[], kind: (typeof KINDS)[number]): string {
  const lines: string[] = [];
  const write = (items: Item[], depth: number) => {
    for (const children of items) {
      lines.push(`${kind.indent.repeat(depth)}${kind.marker}${LABELS[lines.length]}`);
      write(children, depth + 1);
    }
  };
  write(outline, 0);
  return `${lines.join("\n")}\n`;
}

/** An item as it reads: its level, the types of its list and of itself, and its first line's text. */
type Line = { depth: number; list: string; item: string; text: string };

/** The items of `doc` in reading order. */
function items(doc: PmNode): { pos: number; node: PmNode; line: Line }[] {
  const found: { pos: number; node: PmNode; line: Line }[] = [];
  doc.descendants((node, pos) => {
    if (!isItem(node)) return true;
    const $pos = doc.resolve(pos);
    let depth = -1;
    for (let level = 0; level <= $pos.depth; level += 1) if (isList($pos.node(level))) depth += 1;
    found.push({ pos, node, line: { depth, list: $pos.parent.type.name, item: node.type.name, text: node.firstChild?.textContent ?? "" } });
    return true;
  });
  return found;
}

/** What Markdown keeps of a line. An empty checklist item has no box in Markdown, which writes it as a plain empty item. */
const kept = (line: Line) => `${line.depth} ${line.list === "orderedList" ? "numbered" : "bulleted"} ${JSON.stringify(line.text)}`;

const surface = () => screen.getByRole("textbox", { name: "Markdown document editor" }) as HTMLElement & { editor: Editor };

afterEach(() => cleanup());

describe("Enter in an empty item, over every outline of up to five items", () => {
  it("adds empty items of its type after it at its level, the caret in the last, and the Markdown reads back the same", () => {
    const failures: string[] = [];
    let cases = 0;
    for (let count = 1; count <= MAX_ITEMS; count += 1) {
      for (const outline of outlines(count)) {
        for (const kind of KINDS) {
          const text = markdown(outline, kind);
          render(
            <LatticeVisualMarkdownEditor
              text={text} activePath="notes.md" onChangeMarkdown={vi.fn(() => true)} onUndo={() => true} onRedo={() => true} editable
              listFolds={{ folds: [], onChange: () => {}, zoom: null, onZoom: () => {}, fileName: "notes.md" }}
            />,
          );
          const editor = surface().editor;
          const original = editor.state.doc;
          const opened = openMarkdown(text, editor.schema);
          if ("unavailable" in opened) throw new Error(`${JSON.stringify(text)} did not open`);
          const before = items(original);
          expect(before.map((entry) => entry.line.text)).toEqual(LABELS.slice(0, count));
          const dispatch = (build: (state: Editor["state"]) => Editor["state"]["tr"]) => act(() => { editor.view.dispatch(build(editor.state)); });
          for (let emptied = 0; emptied < count; emptied += 1) {
            if (hasNestedList(before[emptied]!.node)) continue;
            const above = before.slice(0, emptied).filter((entry) => entry.pos < before[emptied]!.pos && entry.pos + entry.node.nodeSize > before[emptied]!.pos);
            for (const zoom of [null, ...above.map((entry) => entry.pos)]) {
              for (const presses of [1, 2]) {
                act(() => { zoomTo(editor.view, null); });
                dispatch((state) => state.tr.replaceWith(0, state.doc.content.size, original.content).setMeta("addToHistory", false));
                const target = items(editor.state.doc)[emptied]!;
                dispatch((state) => state.tr.delete(target.pos + 2, target.pos + 2 + target.node.firstChild!.content.size));
                if (zoom !== null) act(() => { zoomTo(editor.view, zoom); });
                dispatch((state) => state.tr.setSelection(TextSelection.create(state.doc, target.pos + 2)));
                for (let press = 0; press < presses; press += 1) act(() => { fireEvent.keyDown(surface(), { key: "Enter" }); });
                cases += 1;
                const label = `${JSON.stringify(text)}, ${LABELS[emptied]} emptied, zoomed into ${zoom === null ? "nothing" : LABELS[before.findIndex((entry) => entry.pos === zoom)]}, Enter ×${presses}`;

                const emptiedLine = { ...before[emptied]!.line, text: "" };
                const expected = before.map((entry) => entry.line);
                expected.splice(emptied, 1, emptiedLine, ...Array.from({ length: presses }, () => emptiedLine));
                const after = items(editor.state.doc);
                const got = after.map((entry) => entry.line);
                if (JSON.stringify(got) !== JSON.stringify(expected)) failures.push(`${label}: items ${JSON.stringify(got)}`);
                const { selection } = editor.state;
                const caretItem = after.findIndex((entry) => entry.pos + 2 === selection.from);
                if (!selection.empty || caretItem !== emptied + presses) failures.push(`${label}: caret at ${selection.from}, in item ${caretItem}`);
                if (zoomedPos(editor.state) !== zoom) failures.push(`${label}: zoom moved to ${zoomedPos(editor.state)}`);

                const firstChild = before[emptied]!.line.depth > 0 && before[emptied - 1]!.line.depth < before[emptied]!.line.depth;
                if (firstChild && !kind.emptyFirstChild) continue;
                const written = serializeMarkdown(editor.state.doc, opened.baseline).text;
                const reopened = openMarkdown(written, editor.schema);
                const read = "unavailable" in reopened ? [reopened.unavailable] : items(reopened.doc).map((entry) => kept(entry.line));
                if (JSON.stringify(read) !== JSON.stringify(expected.map(kept))) failures.push(`${label}: ${JSON.stringify(written)} reads back as ${JSON.stringify(read)}`);
              }
            }
          }
          cleanup();
        }
      }
    }
    expect(failures.slice(0, 20)).toEqual([]);
    // Every outline, kind, emptied item, zoom and press count above is a case; a change that skips some fails here.
    expect(cases).toBe(CASES);
  }, 240_000);
});
