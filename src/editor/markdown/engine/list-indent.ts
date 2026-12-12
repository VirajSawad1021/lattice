/**
 * Tab and Shift-Tab on list items (R-BLK-19). A list may mix task items with
 * plain ones, and ProseMirror's list commands act on the nearest list whose
 * first item has the type they were made for: in a list that starts with a
 * task item, Shift-Tab on a plain item lifted it out of a list further out
 * (to the top level, or into a paragraph), and Tab did nothing where the item
 * before had the other type. These act on the items the selection covers in
 * the nearest list around it, whatever their types, and move them one level:
 * Tab under the item before them, Shift-Tab out to the list that holds their
 * parent, with the items after them staying below them.
 *
 * An unordered list is a task list exactly while every item in it has a box,
 * as the Markdown reads back, so each list these keys change takes the type
 * its items now give it.
 *
 * Clean implementation for Lattice; spec: docs/visual-editor-spec.md.
 */
import { Extension } from "@tiptap/core";
import { Fragment, NodeRange, Slice, type Node as PmNode, type NodeType, type ResolvedPos } from "@tiptap/pm/model";
import { liftListItem } from "@tiptap/pm/schema-list";
import type { EditorState, Transaction } from "@tiptap/pm/state";
import { ReplaceAroundStep, liftTarget } from "@tiptap/pm/transform";
import { isItem, isList } from "./list-fold-model";

type Dispatch = ((transaction: Transaction) => void) | undefined;

/** The items the selection covers in the nearest list around it: what Tab and Shift-Tab move. */
export function indentRange(state: EditorState): NodeRange | null {
  const { $from, $to } = state.selection;
  return $from.blockRange($to, isList);
}

const boxed = (items: Fragment) => {
  let every = true;
  items.forEach((item) => { every &&= item.type.name === "taskItem"; });
  return every;
};

/** The type a list of `list`'s kind (numbered or not) takes holding `items`. */
function fittingType(list: PmNode, items: Fragment): NodeType {
  const { nodes } = list.type.schema;
  if (list.type === nodes.orderedList) return list.type;
  return boxed(items) ? nodes.taskList! : nodes.bulletList!;
}

/** The list at `pos` takes the type its items give it. */
function fit(transaction: Transaction, pos: number): void {
  const list = transaction.doc.nodeAt(pos);
  if (!list || !isList(list)) return;
  const type = fittingType(list, list.content);
  if (type !== list.type) transaction.setNodeMarkup(pos, type, list.attrs);
}

/** A task list about to take items without a box becomes a plain list first: its schema holds only task items. */
function widen(transaction: Transaction, pos: number, incoming: Fragment): void {
  const list = transaction.doc.nodeAt(pos)!;
  const { bulletList, taskList } = list.type.schema.nodes;
  if (list.type === taskList && !boxed(incoming)) transaction.setNodeMarkup(pos, bulletList, list.attrs);
}

const numbered = (list: PmNode) => list.type.name === "orderedList";

/** Children `first` up to `end` of `list`; Fragment's own `cutByIndex` is internal to ProseMirror and missing from its types. */
function itemsBetween(list: PmNode, first: number, end: number): Fragment {
  const items: PmNode[] = [];
  for (let index = first; index < end; index += 1) items.push(list.child(index));
  return Fragment.fromArray(items);
}

function childStart(listPos: number, list: PmNode, index: number): number {
  let pos = listPos + 1;
  for (let child = 0; child < index; child += 1) pos += list.child(child).nodeSize;
  return pos;
}

/**
 * Items `first` up to `end` of the list at `listPos` become the last children of the item before them: in the
 * list that item ends with when it is of the same kind (both numbered or both not), else in a new list after its
 * content, made with `attrs`. One structural step moves them, so positions inside them (the caret, folds) map along.
 */
function nestUnderPrevious(transaction: Transaction, listPos: number, first: number, end: number, attrs: PmNode["attrs"] | null): void {
  const list = transaction.doc.nodeAt(listPos)!;
  const items = itemsBetween(list, first, end);
  const previous = list.child(first - 1);
  const from = childStart(listPos, list, first);
  const to = from + items.size;
  const nested = previous.lastChild;
  if (nested && isList(nested) && numbered(nested) === numbered(list)) {
    // From inside the nested list's last item: [that item's end][the items][the nested list's end][the item's end].
    const nestedPos = from - 1 - nested.nodeSize;
    widen(transaction, nestedPos, items);
    const into = transaction.doc.nodeAt(nestedPos)!;
    const shell = previous.type.create(null, into.type.create(null, into.lastChild!.type.create()));
    transaction.step(new ReplaceAroundStep(from - 3, to, from, to, new Slice(Fragment.from(shell), 3, 0), 1, true));
    return;
  }
  const shell = previous.type.create(null, fittingType(list, items).create(attrs));
  transaction.step(new ReplaceAroundStep(from - 1, to, from, to, new Slice(Fragment.from(shell), 1, 0), 1, true));
}

/** Tab: the selected items move under the item before them, the first in their list staying where it is. */
function indentItems(state: EditorState, dispatch?: Dispatch): boolean {
  const range = indentRange(state);
  if (!range || range.startIndex === 0) return false;
  if (dispatch) {
    const transaction = state.tr;
    const listPos = range.$from.before(range.depth);
    nestUnderPrevious(transaction, listPos, range.startIndex, range.endIndex, null);
    fit(transaction, listPos);
    dispatch(transaction.scrollIntoView());
  }
  return true;
}

/**
 * Shift-Tab: the selected items move out to the list that holds their parent, right after it, and the items after
 * them in their list become their children. A list no item holds (at the top level, or in a quote, callout or
 * footnote) gives its selected items back as paragraphs.
 */
function outdentItems(state: EditorState, dispatch?: Dispatch): boolean {
  const range = indentRange(state);
  if (!range) return false;
  const { depth } = range;
  if (!isItem(range.$from.node(depth - 1))) return liftOutOfList(state, dispatch, range);
  if (!dispatch) return true;
  const transaction = state.tr;
  const list = range.parent;
  const listPos = range.$from.before(depth);
  const outerPos = range.$from.before(depth - 2);
  if (range.endIndex < list.childCount) nestUnderPrevious(transaction, listPos, range.endIndex, list.childCount, list.attrs);
  widen(transaction, outerPos, itemsBetween(list, range.startIndex, range.endIndex));
  const kept = transaction.doc.nodeAt(listPos)!;
  const $first = transaction.doc.resolve(childStart(listPos, kept, range.startIndex) + 1);
  const $last = transaction.doc.resolve(childStart(listPos, kept, range.endIndex - 1) + 1);
  const lifted = new NodeRange($first, $last, depth);
  // One level out and no further: the list around the parent, which `widen` let take these items.
  if (liftTarget(lifted) !== depth - 2) return false;
  transaction.lift(lifted, depth - 2);
  if (range.startIndex > 0) fit(transaction, listPos);
  dispatch(transaction.scrollIntoView());
  return true;
}

/**
 * ProseMirror's own lift out of a list, which keeps to the types it finds. Given the type of this list's first item,
 * it takes this list (the nearest around the selection, which no list lies inside of between it and the selection),
 * and with no item around the list it lifts the items out. The parts of the list before and after them then fit
 * their items.
 */
function liftOutOfList(state: EditorState, dispatch: Dispatch, range: NodeRange): boolean {
  const list = range.parent;
  if (!dispatch) return liftListItem(list.firstChild!.type)(state);
  const listPos = range.$from.before(range.depth);
  const listEnd = range.$from.after(range.depth);
  const lifted: Transaction[] = [];
  const transaction = liftListItem(list.firstChild!.type)(state, (made) => lifted.push(made)) ? lifted[0] : undefined;
  if (!transaction) return false;
  if (range.endIndex < list.childCount) {
    const $end = transaction.doc.resolve(transaction.mapping.map(listEnd));
    const after = $end.nodeBefore;
    if (after) fit(transaction, $end.pos - after.nodeSize);
  }
  if (range.startIndex > 0) fit(transaction, listPos);
  dispatch(transaction);
  return true;
}

const inItem = ($pos: ResolvedPos) => {
  for (let depth = $pos.depth; depth > 0; depth -= 1) if (isItem($pos.node(depth))) return true;
  return false;
};

/**
 * Whether the selection starts or ends in a list item, or holds items of a list (block-selection.ts). There Tab and
 * Shift-Tab are the list's keys even where nothing moves (the first item of a list has no item to go under): a key no
 * command takes is the web view's, which moves the focus out of the editor to the next control on the page, such as a
 * code block's language field further down.
 */
const inList = (state: EditorState) => isList(state.selection.$from.parent) || inItem(state.selection.$from) || inItem(state.selection.$to);

/** Tab and Shift-Tab for every kind of list item, in place of each item type's own. */
export const ListIndent = Extension.create({
  name: "latticeListIndent",
  addKeyboardShortcuts() {
    return {
      Tab: ({ editor }) => indentItems(editor.state, editor.view.dispatch) || inList(editor.state),
      "Shift-Tab": ({ editor }) => outdentItems(editor.state, editor.view.dispatch) || inList(editor.state),
    };
  },
});
