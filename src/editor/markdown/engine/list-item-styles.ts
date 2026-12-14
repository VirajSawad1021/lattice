/**
 * Block styles chosen in a list item's text keep the item where it is: in its
 * list, at its level (spec "Styles in a list item"). The editor's own commands
 * act on the nearest list or textblock and, where their result does not fit
 * there, lift the text out of every list around it: Task List in a nested
 * bullet item made it a checklist of its own at the top level, a heading made
 * the item's text a paragraph at the top, and choosing the item's own list
 * kind lifted it a level out. In an item's text these take their place:
 *
 * - Task List gives the items a box, and Bullet List and Ordered List set
 *   their lists' kind and take their boxes away; none of them lifts.
 * - A heading, a quote or code turns the item's text into that block under an
 *   empty first line, as `- ## Methods` reads back; Text, or the same style
 *   from its key, gives the item its text back.
 * - Enter at the end of a boxed item that draws a bullet or number
 *   (task-markers.ts) starts a plain item: the box was that item's style, and
 *   the list goes on as it was.
 *
 * From the menus a style is set; from its key it is toggled, as the editor's
 * own keys do, so the key of a list kind the items already have, or of the box
 * in a checklist of its own, is left to the editor's command, which takes the
 * items out of their list.
 *
 * Clean implementation for Lattice; spec: docs/visual-editor-spec.md.
 */
import { Extension, type Editor, type KeyboardShortcutCommand } from "@tiptap/core";
import type { Node as PmNode, ResolvedPos } from "@tiptap/pm/model";
import { NodeSelection, TextSelection, type Command, type EditorState, type Transaction } from "@tiptap/pm/state";
import { canJoin, canSplit } from "@tiptap/pm/transform";
import { ENGINE_SHORTCUTS } from "./engine-shortcuts";
import { isItem } from "./list-fold-model";
import { listMarksTasks } from "./task-markers";

/** Set: the style is given, and choosing the one the items have changes nothing. Toggle: choosing it takes it away. */
export type StyleMode = "set" | "toggle";

/** A block style an item's text can take: a heading, a quote, code, or plain text again. */
export type TextStyle = { type: "heading"; level: number } | { type: "blockquote" } | { type: "codeBlock" } | { type: "paragraph" };

/**
 * The block holding an item's text: its first paragraph, or, in an item whose first line is empty, the heading or
 * code block under it, or the quote of one paragraph under it (`lone`).
 */
type ItemText = { itemPos: number; item: PmNode; blockPos: number; block: PmNode; lone: boolean };

const emptyFirstLine = (item: PmNode) => item.childCount > 1 && item.firstChild!.type.name === "paragraph" && !item.firstChild!.content.size;

/** The item text whose textblock starts at `pos`, or null where that textblock is no item's text. */
function itemTextAt(doc: PmNode, pos: number): ItemText | null {
  const $pos = doc.resolve(pos);
  const text = $pos.nodeAfter;
  if (!text || $pos.depth < 1) return null;
  const parent = $pos.parent;
  const index = $pos.index();
  if (isItem(parent)) {
    const itemPos = $pos.before();
    if (index === 0 && text.type.name === "paragraph") return { itemPos, item: parent, blockPos: pos, block: text, lone: false };
    if (index === 1 && emptyFirstLine(parent) && (text.type.name === "heading" || text.type.name === "codeBlock")) {
      return { itemPos, item: parent, blockPos: pos, block: text, lone: true };
    }
    return null;
  }
  if (parent.type.name !== "blockquote" || parent.childCount !== 1 || text.type.name !== "paragraph" || $pos.depth < 2) return null;
  const item = $pos.node(-1);
  if (!isItem(item) || $pos.index(-1) !== 1 || !emptyFirstLine(item)) return null;
  return { itemPos: $pos.before(-1), item, blockPos: $pos.before(), block: parent, lone: true };
}

/** The texts of the items the selection touches, one per item, when every textblock it touches is an item's text. */
function touchedItemTexts(state: EditorState): ItemText[] | null {
  const { doc, selection } = state;
  const found: ItemText[] = [];
  let outside = false;
  const take = (pos: number) => {
    const text = itemTextAt(doc, pos);
    if (!text) outside = true;
    else if (!found.some((other) => other.itemPos === text.itemPos)) found.push(text);
  };
  if (selection.empty) {
    if (!selection.$from.parent.isTextblock) return null;
    take(selection.$from.before());
  } else {
    doc.nodesBetween(selection.from, selection.to, (node, pos) => {
      if (node.isTextblock) take(pos);
      return !outside && !node.isTextblock;
    });
  }
  return outside || !found.length ? null : found;
}

/** The position of the list holding the item at `itemPos`. */
const listOf = (doc: PmNode, itemPos: number) => doc.resolve(itemPos).before();

/** Whether `other` is a list Markdown would read as one with `list`: the same kind, with the same bullet or delimiter. */
const sameList = (list: PmNode, other: PmNode | null | undefined) =>
  !!other && other.type === list.type && other.attrs.bullet === list.attrs.bullet && other.attrs.delimiter === list.attrs.delimiter;

/**
 * Join each list at `listPositions`, whose kind just changed, with a list right before or after it that its Markdown
 * would read as one with it, as the editor's own list commands do.
 */
function joinSameKind(transaction: Transaction, listPositions: Iterable<number>): void {
  // From the last: a join moves only what comes after it.
  for (const listPos of [...new Set(listPositions)].sort((left, right) => right - left)) {
    const list = transaction.doc.nodeAt(listPos);
    if (!list) continue;
    const end = listPos + list.nodeSize;
    if (sameList(list, transaction.doc.resolve(end).nodeAfter) && canJoin(transaction.doc, end)) transaction.join(end);
    if (sameList(list, transaction.doc.resolve(listPos).nodeBefore) && canJoin(transaction.doc, listPos)) transaction.join(listPos);
  }
}

/**
 * Give the items at `itemPositions` a box, or take it away. A task list holds only boxed items, so it becomes a bullet
 * list before one loses its box, and an unordered list whose items all have one becomes a task list, as its Markdown
 * reads back. Returns the positions of the lists whose kind changed.
 */
function setBoxes(transaction: Transaction, itemPositions: readonly number[], box: boolean): number[] {
  const { listItem, taskItem, bulletList, taskList } = transaction.doc.type.schema.nodes;
  const lists = new Set(itemPositions.map((pos) => listOf(transaction.doc, pos)));
  const changed: number[] = [];
  if (!box) {
    for (const listPos of lists) {
      const list = transaction.doc.nodeAt(listPos)!;
      if (list.type !== taskList) continue;
      transaction.setNodeMarkup(listPos, bulletList, list.attrs);
      changed.push(listPos);
    }
  }
  for (const pos of itemPositions) {
    const item = transaction.doc.nodeAt(pos)!;
    if (box && item.type === listItem) transaction.setNodeMarkup(pos, taskItem, { ...item.attrs, checked: false });
    else if (!box && item.type === taskItem) transaction.setNodeMarkup(pos, listItem, item.attrs);
  }
  if (box) {
    for (const listPos of lists) {
      const list = transaction.doc.nodeAt(listPos)!;
      let boxed = true;
      list.forEach((item) => { boxed &&= item.type === taskItem; });
      if (list.type !== bulletList || !boxed) continue;
      transaction.setNodeMarkup(listPos, taskList!, list.attrs);
      changed.push(listPos);
    }
  }
  return changed;
}

/**
 * Task List in items' text: each item gets a box where it stands. Toggled off, the boxes of items that draw their
 * list's bullet or number go; a checklist of its own is left to the editor's command.
 */
export function boxItems(mode: StyleMode): Command {
  return (state, dispatch) => {
    const texts = touchedItemTexts(state);
    if (!texts) return false;
    const boxed = texts.every((text) => text.item.type.name === "taskItem");
    if (boxed && mode === "set") return true;
    if (boxed && !texts.every((text) => {
      const $item = state.doc.resolve(text.itemPos);
      return listMarksTasks($item, $item.depth);
    })) return false;
    if (dispatch) {
      const transaction = state.tr;
      joinSameKind(transaction, setBoxes(transaction, texts.map((text) => text.itemPos), !boxed));
      dispatch(transaction.scrollIntoView());
    }
    return true;
  };
}

/**
 * Bullet List or Ordered List in items' text: the items lose their boxes, at the level they are, and the lists of the
 * outermost of them take that kind, as the editor's own command changes the list around a selection and not the lists
 * nested in it. Items that already are plain items of that kind are left to the editor's command when toggled.
 */
export function setItemsList(kind: "bulletList" | "orderedList", mode: StyleMode): Command {
  return (state, dispatch) => {
    const texts = touchedItemTexts(state);
    if (!texts) return false;
    const { doc, schema } = state;
    const type = schema.nodes[kind]!;
    const depths = texts.map((text) => doc.resolve(text.itemPos).depth);
    const outermost = Math.min(...depths);
    const lists = new Set(texts.filter((_text, index) => depths[index] === outermost).map((text) => listOf(doc, text.itemPos)));
    const plain = texts.every((text) => text.item.type === schema.nodes.listItem);
    if (plain && [...lists].every((listPos) => doc.nodeAt(listPos)!.type === type)) return mode === "set";
    if (dispatch) {
      const transaction = state.tr;
      const changed: number[] = [];
      for (const listPos of lists) {
        const list = transaction.doc.nodeAt(listPos)!;
        if (list.type === type) continue;
        transaction.setNodeMarkup(listPos, type, list.attrs);
        changed.push(listPos);
      }
      changed.push(...setBoxes(transaction, texts.map((text) => text.itemPos), false));
      joinSameKind(transaction, changed);
      dispatch(transaction.scrollIntoView());
    }
    return true;
  };
}

/** Whether `block`, an item's lone text block, has `style`. */
function hasStyle(block: PmNode, style: TextStyle): boolean {
  if (style.type === "heading") return block.type.name === "heading" && block.attrs.level === style.level;
  return block.type.name === style.type;
}

/**
 * Give the item text `text` the style `style` in `transaction`, where nothing before it has moved; Text (`paragraph`)
 * on a lone block gives the item its own text back.
 */
function restyle(transaction: Transaction, text: ItemText, style: TextStyle): void {
  const { schema } = transaction.doc.type;
  const paragraph = schema.nodes.paragraph!;
  let blockPos = text.blockPos;
  if (text.block.type.name === "blockquote") {
    // Its one paragraph takes the quote's place.
    const range = transaction.doc.resolve(blockPos + 2).blockRange()!;
    transaction.lift(range, range.depth - 1);
  }
  if (style.type === "paragraph") {
    // The text goes up into the item's empty first line, in its place.
    transaction.setBlockType(blockPos + 1, blockPos + 1, paragraph);
    transaction.delete(text.itemPos + 1, text.itemPos + 3);
    return;
  }
  if (!text.lone) {
    // An item opens with a paragraph, so its text, made a heading or code or quoted, goes under an empty one.
    transaction.insert(blockPos, paragraph.create());
    blockPos += 2;
  }
  if (style.type === "blockquote") {
    transaction.setBlockType(blockPos + 1, blockPos + 1, paragraph);
    transaction.wrap(transaction.doc.resolve(blockPos + 1).blockRange()!, [{ type: schema.nodes.blockquote! }]);
    return;
  }
  transaction.setBlockType(blockPos + 1, blockPos + 1, schema.nodes[style.type]!, style.type === "heading" ? { level: style.level } : null);
}

/**
 * A heading, a quote, code or Text in items' text. An item's own text becomes that block under an empty first line,
 * where the item keeps it as its text (`- ## Methods`); a block already there takes the new style, or, chosen as Text
 * or toggled off, goes back up to be the item's own text. Text on an item's own text is left to the editor's command,
 * which takes it out of the list.
 */
export function styleItemText(style: TextStyle, mode: StyleMode): Command {
  return (state, dispatch) => {
    const texts = touchedItemTexts(state);
    if (!texts) return false;
    if (style.type === "paragraph" && !texts.every((text) => text.lone)) return false;
    const same = texts.every((text) => text.lone && hasStyle(text.block, style));
    if (same && mode === "set") return true;
    if (dispatch) {
      const transaction = state.tr;
      const target: TextStyle = same ? { type: "paragraph" } : style;
      // From the last item: a change moves only what comes after it, and an item's text comes before its children.
      for (const text of [...texts].sort((left, right) => right.itemPos - left.itemPos)) {
        if (same || !(text.lone && hasStyle(text.block, style))) restyle(transaction, text, target);
      }
      dispatch(transaction.scrollIntoView());
    }
    return true;
  };
}

/**
 * Enter at the end of the text of a boxed item that draws its list's bullet or number: a plain item after it, the
 * blocks under its text going with the new item as the editor's own split hands them on. Enter elsewhere in such an
 * item, or in an empty one, is left to the outline keys (outline-keys.ts) and the editor's own.
 */
export function continueAfterBox(state: EditorState, dispatch?: (transaction: Transaction) => void): boolean {
  const { selection } = state;
  const { $from } = selection;
  if (!selection.empty || $from.depth < 3 || $from.parent.type.name !== "paragraph") return false;
  if (!$from.parent.content.size || $from.parentOffset !== $from.parent.content.size) return false;
  const depth = $from.depth - 1;
  const item = $from.node(depth);
  if (item.type.name !== "taskItem" || $from.index(depth) !== 0 || !listMarksTasks($from, depth - 1)) return false;
  const transaction = state.tr;
  const { listItem, paragraph } = state.schema.nodes;
  const types = [{ type: listItem!, attrs: { spread: item.attrs.spread } }, { type: paragraph! }];
  // Widened first: the split puts a plain item in the list, which a task list cannot hold.
  widenFor(transaction, $from, depth - 1);
  if (!canSplit(transaction.doc, $from.pos, 2, types)) return false;
  if (dispatch) dispatch(transaction.split($from.pos, 2, types).scrollIntoView());
  return true;
}

/** A task list at `listDepth` of `$pos` about to take a plain item becomes a bullet list: it holds only boxed items. */
function widenFor(transaction: Transaction, $pos: ResolvedPos, listDepth: number): void {
  const list = $pos.node(listDepth);
  const { bulletList, taskList } = list.type.schema.nodes;
  if (list.type === taskList) transaction.setNodeMarkup($pos.before(listDepth), bulletList!, list.attrs);
}

/**
 * An empty item for Enter to put right after the item at `depth` of `$pos` (outline-keys.ts): a plain one after a
 * boxed item that draws its list's bullet or number, its list made to take it in `transaction`; else one of the
 * item's own type.
 */
export function itemAfter(transaction: Transaction, $pos: ResolvedPos, depth: number): PmNode | null {
  const item = $pos.node(depth);
  if (item.type.name !== "taskItem" || !listMarksTasks($pos, depth - 1)) return item.type.createAndFill();
  widenFor(transaction, $pos, depth - 1);
  return item.type.schema.nodes.listItem!.createAndFill({ spread: item.attrs.spread });
}

/** The list kind of the item at the selection, for the toolbar's block menu; undefined outside any item. */
export function itemListKind(state: EditorState): "bulletList" | "orderedList" | "taskList" | undefined {
  const { selection } = state;
  const kindOf = (item: PmNode, list: PmNode) => (item.type.name === "taskItem" ? "taskList" : list.type.name === "orderedList" ? "orderedList" : "bulletList");
  if (selection instanceof NodeSelection && isItem(selection.node)) return kindOf(selection.node, selection.$from.parent);
  // A selected list, or blocks selected together, start outside their items: the menu reads them as the editor does.
  if (!(selection instanceof TextSelection)) return undefined;
  const { $from } = selection;
  for (let depth = $from.depth; depth > 0; depth -= 1) {
    if (isItem($from.node(depth))) return kindOf($from.node(depth), $from.node(depth - 1));
  }
  return undefined;
}

const headingKeys = ENGINE_SHORTCUTS.heading.keys;

/** The style keys and Enter, ahead of the item and block types' own (priority 100) and behind the folds' (950). */
export const ListItemStyles = Extension.create({
  name: "latticeListItemStyles",
  priority: 900,
  addKeyboardShortcuts() {
    const run = (command: Command): KeyboardShortcutCommand => ({ editor }: { editor: Editor }) => command(editor.state, editor.view.dispatch);
    return {
      [ENGINE_SHORTCUTS.paragraph.keys[0]!]: run(styleItemText({ type: "paragraph" }, "set")),
      ...Object.fromEntries(headingKeys.map((key, index) => [key, run(styleItemText({ type: "heading", level: index + 1 }, "toggle"))])),
      [ENGINE_SHORTCUTS.bulletList.keys[0]!]: run(setItemsList("bulletList", "toggle")),
      [ENGINE_SHORTCUTS.orderedList.keys[0]!]: run(setItemsList("orderedList", "toggle")),
      [ENGINE_SHORTCUTS.taskList.keys[0]!]: run(boxItems("toggle")),
      [ENGINE_SHORTCUTS.blockquote.keys[0]!]: run(styleItemText({ type: "blockquote" }, "toggle")),
      [ENGINE_SHORTCUTS.codeBlock.keys[0]!]: run(styleItemText({ type: "codeBlock" }, "toggle")),
      // A typeahead menu (slash, wiki link, citation) takes Enter to accept its item.
      Enter: ({ editor }) => !editor.view.dom.hasAttribute("aria-controls") && continueAfterBox(editor.state, editor.view.dispatch),
    };
  },
});
