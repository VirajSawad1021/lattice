import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { TextSelection } from "@tiptap/pm/state";
import type { Editor } from "@tiptap/react";
import fc from "fast-check";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { VisualMarkdownEditorProps } from "../visual-editor-props";
import { LatticeVisualMarkdownEditor } from "./lattice-visual-editor";
import { foldedItems, hidingItems } from "./list-fold-model";

// Rules, in the captain's terms ("我希望列表可以收起来和展开 … 丝滑", LATT-250 outline-fold):
//  1. Folding, unfolding and moving the caret never change the document and never send a change to the host.
//  2. Enter keeps every item's text in order and Backspace every character of it; moving an item or indenting it
//     keeps every item's text (a move may reorder, never lose or duplicate).
//  3. After any key, the selection is never inside a folded subtree.

const DOC = "- a\n  - a1\n  - a2\n    - a21\n- b\n  - b1\n  - b2\n- c\n  - c1\n\n1. o\n   1. o1\n   2. o2\n\n- [ ] t\n  - [ ] t1\n";
const surface = () => screen.getByRole("textbox", { name: "Markdown document editor" }) as HTMLElement & { editor: Editor };

type Op =
  | { k: "press"; i: number }
  | { k: "fold" }
  | { k: "foldAll" }
  | { k: "caret"; i: number; end: boolean }
  | { k: "arrow"; down: boolean }
  | { k: "enter" }
  | { k: "back" }
  | { k: "move"; down: boolean }
  | { k: "tab"; shift: boolean };

const ops: fc.Arbitrary<Op> = fc.oneof(
  fc.record({ k: fc.constant("press" as const), i: fc.nat(8) }),
  fc.constant({ k: "fold" as const }),
  fc.constant({ k: "foldAll" as const }),
  fc.record({ k: fc.constant("caret" as const), i: fc.nat(8), end: fc.boolean() }),
  fc.record({ k: fc.constant("arrow" as const), down: fc.boolean() }),
  fc.constant({ k: "enter" as const }),
  fc.constant({ k: "back" as const }),
  fc.record({ k: fc.constant("move" as const), down: fc.boolean() }),
  fc.record({ k: fc.constant("tab" as const), shift: fc.boolean() }),
);

const blocks = (editor: Editor) => {
  const found: { pos: number; text: string; size: number }[] = [];
  editor.state.doc.descendants((node, pos) => {
    if (node.isTextblock) found.push({ pos, text: node.textContent, size: node.content.size });
  });
  return found;
};
const key = (name: string, extra: Record<string, unknown> = {}) => act(() => { fireEvent.keyDown(surface(), { key: name, ...extra }); });

function apply(editor: Editor, op: Op) {
  const set = (pos: number) => act(() => {
    editor.view.focus();
    editor.view.dispatch(editor.state.tr.setSelection(TextSelection.create(editor.state.doc, pos)));
  });
  const all = blocks(editor);
  switch (op.k) {
    case "press": {
      // A press on an item's fold control: a bullet, or a folded task item's "+N" chip. An open task item has neither,
      // and a press on its row places the caret, which the caret op covers and jsdom cannot lay out.
      const items = Array.from(surface().querySelectorAll('li[data-lx-fold]:not([data-type="taskItem"]), li[data-type="taskItem"][data-lx-fold="folded"]'));
      const target = items[op.i % Math.max(items.length, 1)];
      if (target) act(() => { fireEvent.mouseDown(target); });
      return;
    }
    case "fold": return key(".", { ctrlKey: true, keyCode: 190 });
    case "foldAll": return key(".", { ctrlKey: true, shiftKey: true, keyCode: 190 });
    case "caret": {
      const block = all[op.i % all.length];
      return set(block.pos + 1 + (op.end ? block.size : 0));
    }
    case "arrow": return key(op.down ? "ArrowDown" : "ArrowUp");
    case "enter": {
      const { $head } = editor.state.selection;
      set($head.end());
      return key("Enter");
    }
    case "back": {
      const { $head } = editor.state.selection;
      set($head.start());
      return key("Backspace");
    }
    case "move": return key(op.down ? "ArrowDown" : "ArrowUp", { ctrlKey: true, shiftKey: true });
    case "tab": return key("Tab", { shiftKey: op.shift });
  }
}

afterEach(() => cleanup());

describe("list folds, over sequences of keys and presses", () => {
  it("never change the text, never leave the caret in a folded subtree, and never lose an item's text", () => {
    fc.assert(
      fc.property(fc.array(ops, { minLength: 1, maxLength: 14 }), (sequence) => {
        const onChange = vi.fn<VisualMarkdownEditorProps["onChangeMarkdown"]>(() => true);
        render(
          <LatticeVisualMarkdownEditor text={DOC} activePath="notes.md" onChangeMarkdown={onChange} onUndo={() => true} onRedo={() => true} listFolds={{ folds: [], onChange: () => {} }} />,
        );
        const editor = surface().editor;
        let edits = 0;
        editor.on("transaction", ({ transaction }) => {
          if (transaction.docChanged) edits += 1;
        });
        try {
          for (const op of sequence) {
            const before = blocks(editor).map((block) => block.text);
            const docBefore = editor.state.doc;
            const editsBefore = edits;
            apply(editor, op);
            const after = blocks(editor).map((block) => block.text);
            if (["press", "fold", "foldAll", "caret", "arrow"].includes(op.k)) {
              // The document itself, not its text: a fold is no edit, so no transaction changed it and the host heard of none.
              expect(editor.state.doc.eq(docBefore)).toBe(true);
              expect(edits).toBe(editsBefore);
              expect(after).toEqual(before);
            } else if (op.k === "enter") {
              expect(after.filter(Boolean)).toEqual(before.filter(Boolean));
            } else if (op.k === "back") {
              // A join into a folded parent puts the joined text before that parent's hidden children, so order moves, characters do not.
              expect([...after.join("")].sort()).toEqual([...before.join("")].sort());
            } else {
              expect([...after].sort()).toEqual([...before].sort());
            }
            const folded = new Set(foldedItems(editor.state));
            expect(hidingItems(editor.state.doc, editor.state.selection.head, folded)).toEqual([]);
          }
        } finally {
          cleanup();
        }
      }),
      { numRuns: 200, seed: 250, verbose: false },
    );
  }, 120_000);
});
