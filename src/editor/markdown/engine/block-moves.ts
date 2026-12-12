/**
 * Moving blocks in the visual engine (spec R-FMT-15, R-FMT-16, R-BLK-19):
 * the block around the caret, the selected list items, or the blocks a box
 * selected together (block-selection.ts), move one step up or down, or to a
 * dropped position. A list item moves among its siblings, never
 * taking the whole list along at an edge and never joining two lists; where
 * the host folds lists (list-folds.ts), at the edge of a nested list it steps
 * into the neighbouring parent's nested list, staying within its top-level
 * list. A moved block keeps its bytes (the round-trip core writes an
 * unchanged node from its source) and stays selected when it was.
 *
 * Clean implementation for Lattice; spec: docs/visual-editor-spec.md.
 */
import type { Node as PmNode, ResolvedPos } from "@tiptap/pm/model";
import { NodeSelection, Selection, TextSelection, type EditorState, type Transaction } from "@tiptap/pm/state";
import { BlockSelection, selectBlocks } from "./block-selection";
import { listFoldsKey, type FoldMeta } from "./list-folds";

type Dispatch = ((transaction: Transaction) => void) | undefined;

const LIST_ITEMS = new Set(["listItem", "taskItem"]);

/** The run of siblings to move: list items the selection touches, or the top-level block around it. */
type Group = { parent: PmNode; parentStart: number; first: number; last: number; depth: number };

function listItemDepth($position: ResolvedPos): number {
  for (let depth = $position.depth; depth > 0; depth -= 1) {
    if (LIST_ITEMS.has($position.node(depth).type.name)) return depth;
  }
  return -1;
}

export function selectedGroup(state: EditorState): Group | null {
  const { selection } = state;
  if (selection instanceof BlockSelection) {
    const { $from, $to } = selection;
    return { parent: $from.parent, parentStart: $from.start(), first: $from.index(), last: $to.index() - 1, depth: $from.depth };
  }
  if (selection instanceof NodeSelection && selection.node.isBlock) {
    const $at = state.doc.resolve(selection.from);
    const index = $at.index();
    return { parent: $at.parent, parentStart: $at.start(), first: index, last: index, depth: $at.depth };
  }
  const itemDepth = listItemDepth(selection.$from);
  if (itemDepth > 0) {
    const listDepth = itemDepth - 1;
    const $from = selection.$from;
    const $to = selection.$to;
    // A selection that leaves the list moves nothing: lists never move whole at their edges.
    if ($to.depth < itemDepth || $to.node(listDepth) !== $from.node(listDepth)) return null;
    return { parent: $from.node(listDepth), parentStart: $from.start(listDepth), first: $from.index(listDepth), last: $to.index(listDepth), depth: listDepth };
  }
  const $from = selection.$from;
  if ($from.depth < 1) return null;
  const index = $from.index(0);
  return { parent: state.doc, parentStart: 0, first: index, last: index, depth: 0 };
}

const offsetOf = (parent: PmNode, index: number) => {
  let offset = 0;
  for (let child = 0; child < index; child += 1) offset += parent.child(child).nodeSize;
  return offset;
};

/**
 * Move children `first`…`last` of the parent at `parentStart` so they sit
 * before child `target` (or at the end when `target` is the child count),
 * keeping the selection on what moved.
 */
function moveChildren(state: EditorState, group: Group, target: number, selectMoved = false): Transaction | null {
  const { parent, parentStart, first, last } = group;
  if (target >= first && target <= last + 1) return null;
  const from = parentStart + offsetOf(parent, first);
  const to = parentStart + offsetOf(parent, last + 1);
  const moved = parent.slice(from - parentStart, to - parentStart).content;
  const transaction = state.tr.delete(from, to);
  const insertAt = target > last ? parentStart + offsetOf(parent, target) - (to - from) : parentStart + offsetOf(parent, target);
  transaction.insert(insertAt, moved);
  // A moved item keeps its fold (list-folds.ts).
  transaction.setMeta(listFoldsKey, { moved: { from, to, insertAt } } satisfies FoldMeta);
  const selection = state.selection;
  if (selectMoved && first === last) {
    transaction.setSelection(NodeSelection.create(transaction.doc, insertAt));
  } else if (selection instanceof BlockSelection) {
    transaction.setSelection(movedBlocks(transaction, selection, from, insertAt));
  } else if (selection instanceof NodeSelection) {
    transaction.setSelection(NodeSelection.create(transaction.doc, insertAt + (selection.from - from)));
  } else {
    const shift = insertAt - from;
    const inside = (position: number) => position >= from && position <= to;
    const anchor = inside(selection.anchor) ? selection.anchor + shift : transaction.mapping.map(selection.anchor);
    const head = inside(selection.head) ? selection.head + shift : transaction.mapping.map(selection.head);
    transaction.setSelection(TextSelection.create(transaction.doc, anchor, head));
  }
  return transaction.scrollIntoView();
}

/** The blocks a block selection held, selected again where the run starting at `from` now starts, at `start`. */
function movedBlocks(transaction: Transaction, selection: BlockSelection, from: number, start: number): Selection {
  const at = start + (selection.from - from);
  return selectBlocks(transaction.doc, at, at + (selection.to - selection.from)) ?? Selection.near(transaction.doc.resolve(at));
}

const LISTS = new Set(["bulletList", "orderedList", "taskList"]);

/**
 * Past the edge of a nested list, the items move to the same depth in the
 * neighbouring parent (the outline's own step): up, they become the last
 * children of the previous sibling of their parent; down, the first children
 * of its next sibling. A parent with no neighbour, or a top-level list, moves
 * nothing, so an item never leaves its top-level list (R-BLK-19).
 */
function moveToNeighbouringParent(state: EditorState, dispatch: Dispatch, group: Group, direction: -1 | 1): boolean {
  const { $from } = state.selection;
  const { parent: list, parentStart, first, last, depth } = group;
  if (!LISTS.has(list.type.name) || depth < 2 || !LIST_ITEMS.has($from.node(depth - 1).type.name)) return false;
  if (direction < 0 ? first !== 0 : last !== list.childCount - 1) return false;
  const outer = $from.node(depth - 2);
  const neighbourIndex = $from.index(depth - 2) + direction;
  if (neighbourIndex < 0 || neighbourIndex >= outer.childCount) return false;
  const neighbour = outer.child(neighbourIndex);
  if (!LIST_ITEMS.has(neighbour.type.name)) return false;
  const neighbourPos = $from.start(depth - 2) + offsetOf(outer, neighbourIndex);
  let nested: { pos: number; node: PmNode } | null = null;
  neighbour.forEach((child, offset) => {
    if (!LISTS.has(child.type.name)) return;
    if (direction > 0 ? !nested : true) nested = { pos: neighbourPos + 1 + offset, node: child };
  });
  const from = parentStart + offsetOf(list, first);
  const to = parentStart + offsetOf(list, last + 1);
  const moved = list.slice(from - parentStart, to - parentStart).content;
  const transaction = state.tr;
  const whole = first === 0 && last === list.childCount - 1;
  if (whole) transaction.delete(parentStart - 1, parentStart + list.content.size + 1);
  else transaction.delete(from, to);
  const target = nested as { pos: number; node: PmNode } | null;
  const insertOriginal = target ? (direction < 0 ? target.pos + target.node.nodeSize - 1 : target.pos + 1) : neighbourPos + neighbour.nodeSize - 1;
  const insertAt = transaction.mapping.map(insertOriginal, direction < 0 ? -1 : 1);
  const wrapped = !target;
  transaction.insert(insertAt, wrapped ? list.type.create(list.attrs, moved) : moved);
  const start = insertAt + (wrapped ? 1 : 0);
  const shift = start - from;
  const selection = state.selection;
  const inside = (position: number) => position >= from && position <= to;
  if (selection instanceof BlockSelection) {
    transaction.setSelection(movedBlocks(transaction, selection, from, start));
  } else if (selection instanceof NodeSelection) {
    transaction.setSelection(NodeSelection.create(transaction.doc, selection.from + shift));
  } else {
    const anchor = inside(selection.anchor) ? selection.anchor + shift : transaction.mapping.map(selection.anchor);
    const head = inside(selection.head) ? selection.head + shift : transaction.mapping.map(selection.head);
    transaction.setSelection(TextSelection.create(transaction.doc, anchor, head));
  }
  transaction.setMeta(listFoldsKey, { moved: { from, to, insertAt: start } } satisfies FoldMeta);
  dispatch?.(transaction.scrollIntoView());
  return true;
}

/** Move the current block (or the selected list items) one step up or down; `outline` lets list items cross into the neighbouring parent. */
function moveBlock(state: EditorState, dispatch: Dispatch, direction: -1 | 1, outline: boolean): boolean {
  const group = selectedGroup(state);
  if (!group) return false;
  const target = direction < 0 ? group.first - 1 : group.last + 2;
  if (target < 0 || target > group.parent.childCount) return outline && moveToNeighbouringParent(state, dispatch, group, direction);
  const transaction = moveChildren(state, group, target);
  if (!transaction) return false;
  dispatch?.(transaction);
  return true;
}

export const moveBlockUp = (state: EditorState, dispatch: Dispatch, outline = false) => moveBlock(state, dispatch, -1, outline);
export const moveBlockDown = (state: EditorState, dispatch: Dispatch, outline = false) => moveBlock(state, dispatch, 1, outline);

/**
 * Move the block (or list item) at `position` so it sits before the sibling at
 * `targetPosition`, or after it when `after`. Both must share a parent: a
 * list item never leaves its list. When the selection spans several siblings
 * including this one (list items selected together), they all move.
 */
export function moveBlockTo(state: EditorState, dispatch: Dispatch, position: number, targetPosition: number, after: boolean): boolean {
  const $at = state.doc.resolve(position);
  const $target = state.doc.resolve(targetPosition);
  if ($at.parent !== $target.parent || $at.depth !== $target.depth) return false;
  const index = $at.index();
  const selected = selectedGroup(state);
  const group: Group = selected && selected.parent === $at.parent && selected.first <= index && index <= selected.last
    ? selected
    : { parent: $at.parent, parentStart: $at.start(), first: index, last: index, depth: $at.depth };
  const transaction = moveChildren(state, group, $target.index() + (after ? 1 : 0), true);
  if (!transaction) return false;
  dispatch?.(transaction);
  return true;
}
