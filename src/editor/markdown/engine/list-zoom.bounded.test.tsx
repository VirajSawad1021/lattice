import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { Fragment, Slice, type Node as PmNode } from "@tiptap/pm/model";
import { TextSelection } from "@tiptap/pm/state";
import type { Editor } from "@tiptap/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { LatticeVisualMarkdownEditor } from "./lattice-visual-editor";
import { hasNestedList, isHidden, isItem, listFoldsKey, type FoldMeta } from "./list-fold-model";
import { zoomTo, zoomedPos } from "./list-zoom";

// Rule, from a reported bug (a zoomed item's children vanished on Backspace or Shift-Tab and the caret jumped to the
// title): while an item is zoomed, Tab, Shift-Tab, Backspace at the start of a line and ⌘⇧↑↓ leave everything outside
// the zoomed item as it was, keep the zoom on that item, and keep every character that was in it.
//
// Bounded check: every outline of up to four items, zoomed into each item in turn, with no item empty or each item of
// the zoom emptied, with nothing folded or every parent inside the zoom folded, and each key pressed with the caret at
// the start of each line drawn in the zoom (Tab, Shift-Tab and ⌘⇧↑↓ also over a selection from the title to the end of
// that line). The expected document is the one before the key with the zoomed item cut out, never the code's answer.

const MAX_ITEMS = 4;
const LABELS = ["a", "b", "c", "d"];
/**
 * The cases the loops below make, counted from the outlines' shapes alone: a zoom of an item with `s` items in its
 * subtree and `c` children has `s + 1` emptied choices; open, it draws `s` lines, folded `1 + c`; the title takes the
 * five keys, every other line the five plus four over a selection.
 */
const CASES = 4814;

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

function markdown(outline: Item[]): string {
  const lines: string[] = [];
  const write = (items: Item[], depth: number) => {
    for (const children of items) {
      lines.push(`${"  ".repeat(depth)}- ${LABELS[lines.length]}`);
      write(children, depth + 1);
    }
  };
  write(outline, 0);
  return `${lines.join("\n")}\n`;
}

/** The items of `doc` in reading order. */
function items(doc: PmNode): { pos: number; node: PmNode }[] {
  const found: { pos: number; node: PmNode }[] = [];
  doc.descendants((node, pos) => {
    if (isItem(node)) found.push({ pos, node });
  });
  return found;
}

const KEYS = [
  { name: "Backspace", init: { key: "Backspace" }, overSelection: false },
  { name: "Tab", init: { key: "Tab" }, overSelection: true },
  { name: "Shift-Tab", init: { key: "Tab", shiftKey: true }, overSelection: true },
  // jsdom is not a Mac, so the engine's Mod is Control.
  { name: "⌘⇧↑", init: { key: "ArrowUp", ctrlKey: true, shiftKey: true }, overSelection: true },
  { name: "⌘⇧↓", init: { key: "ArrowDown", ctrlKey: true, shiftKey: true }, overSelection: true },
];

const surface = () => screen.getByRole("textbox", { name: "Markdown document editor" }) as HTMLElement & { editor: Editor };

afterEach(() => cleanup());

describe("list zoom, over every outline of up to four items", () => {
  it("never changes anything outside the zoomed item, moves the zoom or loses a character on Tab, Shift-Tab, Backspace or ⌘⇧↑↓", () => {
    const failures: string[] = [];
    let cases = 0;
    for (let count = 1; count <= MAX_ITEMS; count += 1) {
      for (const outline of outlines(count)) {
        const text = markdown(outline);
        render(
          <LatticeVisualMarkdownEditor
            text={text} activePath="notes.md" onChangeMarkdown={vi.fn(() => true)} onUndo={() => true} onRedo={() => true} editable
            listFolds={{ folds: [], onChange: () => {}, zoom: null, onZoom: () => {}, fileName: "notes.md" }}
          />,
        );
        const editor = surface().editor;
        const original = editor.state.doc;
        const dispatch = (build: (state: Editor["state"]) => Editor["state"]["tr"]) => act(() => { editor.view.dispatch(build(editor.state)); });
        for (let zoomedIndex = 0; zoomedIndex < count; zoomedIndex += 1) {
          const size = items(original.nodeAt(items(original)[zoomedIndex]!.pos)!).length + 1;
          const inZoom = Array.from({ length: size }, (_, offset) => zoomedIndex + offset);
          for (const emptied of [null, ...inZoom]) {
            for (const fold of [false, true]) {
              const setUp = () => {
                dispatch((state) => state.tr.replaceWith(0, state.doc.content.size, original.content).setMeta("addToHistory", false));
                if (emptied !== null) {
                  const { pos, node } = items(editor.state.doc)[emptied]!;
                  dispatch((state) => state.tr.delete(pos + 2, pos + 2 + node.firstChild!.content.size));
                }
                act(() => { zoomTo(editor.view, items(editor.state.doc)[zoomedIndex]!.pos); });
                const all = items(editor.state.doc);
                const folded = fold ? inZoom.slice(1).filter((index) => hasNestedList(all[index]!.node)).map((index) => all[index]!.pos) : [];
                dispatch((state) => state.tr.setMeta(listFoldsKey, { folded } satisfies FoldMeta));
                return new Set(folded);
              };
              for (const line of inZoom) {
                for (const key of KEYS) {
                  for (const overSelection of key.overSelection && line !== zoomedIndex ? [false, true] : [false]) {
                    const folded = setUp();
                    const all = items(editor.state.doc);
                    const target = all[line]!;
                    if (isHidden(editor.state.doc, target.pos + 2, folded)) continue;
                    const lineEnd = target.pos + 2 + target.node.firstChild!.content.size;
                    const anchor = overSelection ? all[zoomedIndex]!.pos + 2 : target.pos + 2;
                    dispatch((state) => state.tr.setSelection(TextSelection.create(state.doc, anchor, overSelection ? lineEnd : anchor)));
                    const before = editor.state.doc;
                    const zoomed = zoomedPos(editor.state)!;
                    const zoomedBefore = before.nodeAt(zoomed)!;
                    act(() => { fireEvent.keyDown(surface(), key.init); });
                    cases += 1;
                    const after = editor.state.doc;
                    const zoomedAfter = after.nodeAt(zoomed);
                    const label = `${JSON.stringify(text)} zoomed into ${LABELS[zoomedIndex]}, ${emptied === null ? "none" : LABELS[emptied]} emptied, ${fold ? "folded" : "open"}: ${key.name} ${overSelection ? "over the title to" : "at"} ${LABELS[line]}`;
                    if (zoomedPos(editor.state) !== zoomed || !zoomedAfter || !isItem(zoomedAfter)) {
                      failures.push(`${label}: the zoom moved`);
                      continue;
                    }
                    // The document with the zoomed item swapped for one placeholder item: what is around the zoom.
                    const placeholder = new Slice(Fragment.from(zoomedBefore.type.createAndFill()!), 0, 0);
                    const outside = (doc: PmNode, node: PmNode) => doc.replace(zoomed, zoomed + node.nodeSize, placeholder);
                    if (!outside(after, zoomedAfter).eq(outside(before, zoomedBefore))) failures.push(`${label}: changed outside the zoom`);
                    const characters = (node: PmNode) => [...node.textContent].sort().join("");
                    if (characters(zoomedAfter) !== characters(zoomedBefore)) failures.push(`${label}: lost or gained characters`);
                  }
                }
              }
            }
          }
        }
        cleanup();
      }
    }
    expect(failures.slice(0, 20)).toEqual([]);
    // Every outline, zoom, emptied item, fold state, line and key above is a case; a change that skips some fails here.
    expect(cases).toBe(CASES);
  }, 240_000);
});

// Rule, from a reported bug (a folded item zoomed into was unfolded once the zoom was left): zooming into an item and
// stepping back out to the whole file leaves every item folded or open as it was and tells the host of no fold change;
// while zoomed, the zoomed item and the items it is in are drawn open; and once out, the caret is in no text a fold
// hides: where it was, or at the end of the text of the outermost folded item that hides that place.
//
// Bounded check: every outline of up to four items, with each set of its items with children folded, zoomed into each
// item with the caret at the end of the last line the zoom draws, then ⌘[ until the whole file shows. The folds
// expected are the ones set before the zoom, and the caret expected is worked out from the outline, never the code's.

/**
 * The cases, counted from the outlines' shapes alone: an outline of `n` items, `p` of them with children, gives `n`
 * zooms times 2^p fold sets. Summed over the outlines of each size, 2^p gives 1, 3, 11 and 45 for one to four items.
 */
const FOLD_CASES = 1 * 1 + 2 * 3 + 3 * 11 + 4 * 45;

describe("list zoom over folded items, over every outline of up to four items", () => {
  it("keeps every fold, draws the zoom open and puts the caret in no hidden text, zoomed in and back out", () => {
    const failures: string[] = [];
    let cases = 0;
    for (let count = 1; count <= MAX_ITEMS; count += 1) {
      for (const outline of outlines(count)) {
        const text = markdown(outline);
        const onFolds = vi.fn();
        render(
          <LatticeVisualMarkdownEditor
            text={text} activePath="notes.md" onChangeMarkdown={vi.fn(() => true)} onUndo={() => true} onRedo={() => true} editable
            listFolds={{ folds: [], onChange: onFolds, zoom: null, onZoom: () => {}, fileName: "notes.md" }}
          />,
        );
        const editor = surface().editor;
        const all = items(editor.state.doc);
        const labelOf = (pos: number) => LABELS[all.findIndex((entry) => entry.pos === pos)];
        /** Whether `at` lies in the nested lists of `item`: inside it, past its first line. */
        const under = (item: { pos: number; node: PmNode }, at: number) =>
          at > item.pos + 1 + item.node.firstChild!.nodeSize && at < item.pos + item.node.nodeSize;
        const lineEnd = (item: { pos: number; node: PmNode }) => item.pos + 2 + item.node.firstChild!.content.size;
        const parents = all.filter((entry) => hasNestedList(entry.node));
        for (let mask = 0; mask < 1 << parents.length; mask += 1) {
          const folded = parents.filter((_, index) => mask & (1 << index));
          const foldedAt = folded.map((entry) => entry.pos);
          for (const zoomed of all) {
            const label = `${JSON.stringify(text)}, ${folded.length ? folded.map((entry) => labelOf(entry.pos)).join("+") : "nothing"} folded, zoomed into ${labelOf(zoomed.pos)}`;
            act(() => { zoomTo(editor.view, null); });
            act(() => { editor.view.dispatch(editor.state.tr.setMeta(listFoldsKey, { folded: foldedAt } satisfies FoldMeta)); });
            const told = onFolds.mock.calls.length;
            act(() => { zoomTo(editor.view, zoomed.pos); });
            cases += 1;
            // The zoomed item and the items it is in, which the zoom draws open; every other fold still hides.
            const chain = all.filter((entry) => entry.pos <= zoomed.pos && zoomed.pos < entry.pos + entry.node.nodeSize);
            const hiding = folded.filter((entry) => !chain.includes(entry));
            const drawn = all.filter((entry) => entry.pos >= zoomed.pos && entry.pos < zoomed.pos + zoomed.node.nodeSize && !hiding.some((fold) => under(fold, entry.pos)));
            const caretBefore = lineEnd(drawn[drawn.length - 1]!);
            act(() => { editor.view.dispatch(editor.state.tr.setSelection(TextSelection.create(editor.state.doc, caretBefore))); });
            if (JSON.stringify(listFoldsKey.getState(editor.state)?.folded) !== JSON.stringify(foldedAt)) failures.push(`${label}: the folds changed while zoomed`);
            for (const entry of chain.filter((item) => hasNestedList(item.node))) {
              const element = editor.view.nodeDOM(entry.pos);
              const drawnAs = element instanceof HTMLElement ? element.getAttribute("data-lx-fold") : null;
              if (drawnAs !== "open") failures.push(`${label}: ${labelOf(entry.pos)} drawn ${drawnAs ?? "without a fold state"} while zoomed`);
            }
            for (let presses = 0; zoomedPos(editor.state) !== null && presses <= count; presses += 1) {
              act(() => { fireEvent.keyDown(surface(), { key: "[", keyCode: 219, ctrlKey: true }); });
            }
            if (zoomedPos(editor.state) !== null) {
              failures.push(`${label}: still zoomed after ⌘[`);
              continue;
            }
            if (JSON.stringify(listFoldsKey.getState(editor.state)?.folded) !== JSON.stringify(foldedAt)) failures.push(`${label}: the folds changed once out`);
            if (onFolds.mock.calls.length !== told) failures.push(`${label}: the host was told of a fold change`);
            const outermost = folded.find((fold) => under(fold, caretBefore));
            const expected = outermost ? lineEnd(outermost) : caretBefore;
            const { selection } = editor.state;
            if (!selection.empty || selection.head !== expected) failures.push(`${label}: caret ${selection.from}-${selection.to}, expected ${expected}`);
          }
        }
        cleanup();
      }
    }
    expect(failures.slice(0, 20)).toEqual([]);
    // Every outline, fold set and zoom above is a case; a change that skips some fails here.
    expect(cases).toBe(FOLD_CASES);
  }, 240_000);
});
