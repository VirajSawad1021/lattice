/**
 * Several whole blocks selected together, as a box dragged over them from the
 * page's empty space selects them (chrome/block-marquee.ts): a run of sibling
 * blocks in one parent, either top-level blocks or the items of one list. A
 * run of one block is a NodeSelection, the grip's own selection, so a single
 * block keeps everything a block selected by its grip has.
 *
 * Like a NodeSelection it is drawn as boxes around its blocks
 * (drawn-selection.ts), never as text highlight. Backspace and Delete remove
 * the blocks; Enter puts the caret at the end of the last and Escape at the
 * start of the first. The blocks move together (block-moves.ts: ⌘⇧↑↓ and a
 * drag by any of their grips or bullets), indent together (list-indent.ts),
 * copy and cut as one slice, and take the selection toolbar's block type,
 * text styles, comment and source together.
 *
 * Clean implementation for Lattice; spec: docs/visual-editor-spec.md.
 */
import { Extension } from "@tiptap/core";
import type { Node as PmNode, ResolvedPos } from "@tiptap/pm/model";
import { NodeSelection, PluginKey, Selection, type EditorState, type Transaction } from "@tiptap/pm/state";
import type { Mappable } from "@tiptap/pm/transform";

type Dispatch = ((transaction: Transaction) => void) | undefined;

/** Two or more whole siblings, from the start of the first to the end of the last. */
export class BlockSelection extends Selection {
  constructor($from: ResolvedPos, $to: ResolvedPos) {
    super($from, $to);
  }

  map(doc: PmNode, mapping: Mappable): Selection {
    // The edges stay outside what was selected: content added just before or after the run is not taken in.
    const from = mapping.map(this.from, 1);
    const to = mapping.map(this.to, -1);
    return selectBlocks(doc, from, to) ?? Selection.near(doc.resolve(Math.min(from, doc.content.size)));
  }

  eq(other: Selection): boolean {
    return other instanceof BlockSelection && other.from === this.from && other.to === this.to;
  }

  toJSON(): { type: string; anchor: number; head: number } {
    return { type: "latticeBlocks", anchor: this.anchor, head: this.head };
  }
}

// The page's own highlight would paint the text inside; the blocks' boxes stand in for it.
BlockSelection.prototype.visible = false;

/**
 * The selection of the whole siblings between `from` and `to`: a NodeSelection
 * for one, a BlockSelection for more, or null where the two are not edges of
 * one run (inside text, in different parents, or nothing between them).
 */
export function selectBlocks(doc: PmNode, from: number, to: number): Selection | null {
  if (from < 0 || to > doc.content.size || to <= from) return null;
  const $from = doc.resolve(from);
  const $to = doc.resolve(to);
  if ($from.parent.inlineContent || !$from.sameParent($to)) return null;
  const first = $from.index();
  const end = $to.index();
  if (end - first > 1) return new BlockSelection($from, $to);
  const node = $from.parent.child(first);
  return NodeSelection.isSelectable(node) ? NodeSelection.create(doc, from) : null;
}

/** Each block a block selection or a selected block holds, with its position; null for any other selection. */
export function selectedBlocks(selection: Selection): { pos: number; node: PmNode }[] | null {
  if (selection instanceof NodeSelection) return selection.node.isBlock ? [{ pos: selection.from, node: selection.node }] : null;
  if (!(selection instanceof BlockSelection)) return null;
  const blocks: { pos: number; node: PmNode }[] = [];
  const parent = selection.$from.parent;
  let pos = selection.from;
  for (let index = selection.$from.index(); pos < selection.to && index < parent.childCount; index += 1) {
    const node = parent.child(index);
    blocks.push({ pos, node });
    pos += node.nodeSize;
  }
  return blocks;
}

/** What the box being dragged would select (chrome/block-marquee.ts), drawn until it is let go. */
export type MarqueeState = { active: boolean; planned: Selection | null };
export const blockMarqueeKey = new PluginKey<MarqueeState>("latticeBlockMarquee");

/** Backspace and Delete: the blocks go, an emptied list with them, and the caret ends the block before. */
export function deleteBlocks(state: EditorState, dispatch: Dispatch): boolean {
  const { selection } = state;
  if (!(selection instanceof BlockSelection)) return false;
  if (dispatch) {
    const transaction = state.tr.deleteRange(selection.from, selection.to);
    const at = transaction.mapping.map(selection.from, -1);
    transaction.setSelection(Selection.near(transaction.doc.resolve(Math.min(at, transaction.doc.content.size)), -1));
    dispatch(transaction.scrollIntoView());
  }
  return true;
}

/** Leave the blocks for a caret: at the end of the last (`1`) or the start of the first (`-1`). */
function leaveBlocks(state: EditorState, dispatch: Dispatch, side: -1 | 1): boolean {
  const { selection } = state;
  if (!(selection instanceof BlockSelection)) return false;
  if (dispatch) {
    const $edge = side > 0 ? selection.$to : selection.$from;
    // Searched from the edge into the run, so the caret lands inside the selected blocks, not a neighbour.
    const caret = Selection.findFrom($edge, -side, true) ?? Selection.near($edge, -side);
    dispatch(state.tr.setSelection(caret).scrollIntoView());
  }
  return true;
}

/**
 * The block selection's keys. They come before every other keymap and act
 * only on a block selection, where the text keys of the blocks inside would
 * read its edges as a caret between blocks.
 */
export const BlockSelectionKeymap = Extension.create({
  name: "latticeBlockSelection",
  priority: 1000,
  addKeyboardShortcuts: () => ({
    Backspace: ({ editor }) => deleteBlocks(editor.state, editor.view.dispatch),
    Delete: ({ editor }) => deleteBlocks(editor.state, editor.view.dispatch),
    Enter: ({ editor }) => !editor.view.composing && leaveBlocks(editor.state, editor.view.dispatch, 1),
    Escape: ({ editor }) => leaveBlocks(editor.state, editor.view.dispatch, -1),
  }),
});
