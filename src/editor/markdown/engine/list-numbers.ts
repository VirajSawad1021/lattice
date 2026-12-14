/**
 * The number of every item in a numbered list that holds a task item, set on
 * the item's `<li>` as `value`.
 *
 * A task item in an ordinary list draws as a row of its box and its text
 * (lattice-visual-chrome.css), and a row is no list item to a browser: it gets
 * no marker and no count, so every item after it would read one short
 * ("1. intro, [ ] methods, 2. results"). CSS cannot count it back in, because
 * WebKit's markers ignore `counter-increment: list-item`, but every engine's
 * markers follow `value`, and the task item's own number is drawn from it
 * (lattice-visual-editor.css).
 *
 * Clean implementation for Lattice; spec: docs/visual-editor-spec.md.
 */
import { Extension } from "@tiptap/core";
import type { Node as PmNode } from "@tiptap/pm/model";
import { Plugin, PluginKey } from "@tiptap/pm/state";
import { Decoration, DecorationSet } from "@tiptap/pm/view";
import { changedBlockRanges } from "./changed-ranges";

/** The `value` of each item of the numbered lists between `from` and `to` that hold a task item. */
function numbersBetween(doc: PmNode, from: number, to: number): Decoration[] {
  const decorations: Decoration[] = [];
  doc.nodesBetween(from, to, (node, pos) => {
    if (node.isTextblock) return false;
    if (node.type.name !== "orderedList") return true;
    let holdsTask = false;
    node.forEach((item) => {
      if (item.type.name === "taskItem") holdsTask = true;
    });
    if (!holdsTask) return true;
    // A Markdown list may start at 0.
    const start = typeof node.attrs.start === "number" ? node.attrs.start : 1;
    node.forEach((item, offset, index) => {
      const at = pos + 1 + offset;
      decorations.push(Decoration.node(at, at + item.nodeSize, { value: String(start + index) }));
    });
    return true;
  });
  return decorations;
}

const numbersKey = new PluginKey<DecorationSet>("latticeListNumbers");

export const ListNumbers = Extension.create({
  name: "latticeListNumbers",
  addProseMirrorPlugins: () => [new Plugin<DecorationSet>({
    key: numbersKey,
    state: {
      init: (_config, state) => DecorationSet.create(state.doc, numbersBetween(state.doc, 0, state.doc.content.size)),
      // Only the top-level blocks an edit touched are numbered again (R-PERF): each holds its lists whole.
      apply: (transaction, current) => {
        if (!transaction.docChanged) return current;
        const { doc } = transaction;
        let decorations = current.map(transaction.mapping, doc);
        for (const { from, to } of changedBlockRanges(transaction)) {
          decorations = decorations.remove(decorations.find(from, to)).add(doc, numbersBetween(doc, from, to));
        }
        return decorations;
      },
    },
    props: { decorations: (state) => numbersKey.getState(state) },
  })],
});
