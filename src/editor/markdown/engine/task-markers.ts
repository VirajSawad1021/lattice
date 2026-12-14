/**
 * Which task items draw their list's bullet or number beside their box
 * (spec "Task lists"). A box is a style of one item, so a task item inside a
 * list keeps what marks its place there: in a bullet or numbered list, and in
 * a list of only boxed items nested under an item that draws a bullet or
 * number, the item draws that bullet or number, then its box, then its text.
 * Only a checklist of its own (a task list at the top level, or in a quote,
 * callout or footnote, with the task lists nested under its items) draws its
 * boxes alone.
 *
 * A bullet or numbered list always holds a plain item (a list of only boxed
 * items reads back as a task list), so the stylesheets tell its task items
 * by their list alone. A task list's items depend on the items around the
 * list, which a stylesheet cannot follow, so this marks each task list whose
 * items draw a marker with `data-lx-marker`.
 *
 * Clean implementation for Lattice; spec: docs/visual-editor-spec.md.
 */
import { Extension } from "@tiptap/core";
import type { Node as PmNode, ResolvedPos } from "@tiptap/pm/model";
import { Plugin, PluginKey } from "@tiptap/pm/state";
import { Decoration, DecorationSet } from "@tiptap/pm/view";
import { changedBlockRanges } from "./changed-ranges";

export const MARKER_ATTRIBUTE = "data-lx-marker";

/**
 * Whether the task items of the list at `listDepth` of `$pos` draw its bullet or number. A bullet or numbered list's
 * always do; a task list's do when an item draws a marker of its own around it: a plain item, or a task item whose
 * own list's items do.
 */
export function listMarksTasks($pos: ResolvedPos, listDepth: number): boolean {
  if ($pos.node(listDepth).type.name !== "taskList") return true;
  if (listDepth < 2) return false;
  const holder = $pos.node(listDepth - 1);
  if (holder.type.name === "listItem") return true;
  return holder.type.name === "taskItem" && listMarksTasks($pos, listDepth - 2);
}

/** Whether a task item's `<li>` draws its list's bullet or number (`listMarksTasks`), read from the editor's DOM. */
export function drawsMarker(item: Element): boolean {
  const list = item.parentElement;
  return !!list && (list.getAttribute("data-type") !== "taskList" || list.hasAttribute(MARKER_ATTRIBUTE));
}

const LISTS = new Set(["bulletList", "orderedList", "taskList"]);

/** The task lists between `from` and `to` whose items draw a marker. */
function markedBetween(doc: PmNode, from: number, to: number): Decoration[] {
  const decorations: Decoration[] = [];
  // `holderMarks`: whether the item `block` is a child of draws a marker; null where `block` is no item's child.
  const visit = (block: PmNode, pos: number, holderMarks: boolean | null) => {
    if (block.isTextblock || block.isLeaf) return;
    if (!LISTS.has(block.type.name)) {
      block.forEach((child, offset) => visit(child, pos + 1 + offset, null));
      return;
    }
    const marks = block.type.name !== "taskList" || holderMarks === true;
    if (block.type.name === "taskList" && marks) decorations.push(Decoration.node(pos, pos + block.nodeSize, { [MARKER_ATTRIBUTE]: "" }));
    block.forEach((item, offset) => {
      const itemPos = pos + 1 + offset;
      const drawn = item.type.name === "listItem" || marks;
      item.forEach((child, childOffset) => visit(child, itemPos + 1 + childOffset, drawn));
    });
  };
  doc.nodesBetween(from, to, (node, pos) => {
    visit(node, pos, null);
    return false;
  });
  return decorations;
}

const markersKey = new PluginKey<DecorationSet>("latticeTaskMarkers");

export const TaskMarkers = Extension.create({
  name: "latticeTaskMarkers",
  addProseMirrorPlugins: () => [new Plugin<DecorationSet>({
    key: markersKey,
    state: {
      init: (_config, state) => DecorationSet.create(state.doc, markedBetween(state.doc, 0, state.doc.content.size)),
      // Only the top-level blocks an edit touched are looked at again (R-PERF): each holds its lists, and what is
      // around them, whole.
      apply: (transaction, current) => {
        if (!transaction.docChanged) return current;
        const { doc } = transaction;
        let decorations = current.map(transaction.mapping, doc);
        for (const { from, to } of changedBlockRanges(transaction)) {
          decorations = decorations.remove(decorations.find(from, to)).add(doc, markedBetween(doc, from, to));
        }
        return decorations;
      },
    },
    props: { decorations: (state) => markersKey.getState(state) },
  })],
});
