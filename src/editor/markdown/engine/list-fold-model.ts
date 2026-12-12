/**
 * What list-folds.ts knows of a document's list items: which have nested
 * lists, how the host names them (their signature), where the folded ones sit
 * after an edit, and what a fold hides.
 *
 * A zoom (list-zoom.ts) draws the zoomed item and the items it is in open,
 * folded or not: their folds are kept, hide nothing while the zoom shows them,
 * and hide their lists again once it is left. So the folds kept
 * ({@link keptFolds}, what the host saves) and the folds that hide something
 * now ({@link foldedItems}) differ while a zoom is in a folded item.
 */
import type { Node as PmNode } from "@tiptap/pm/model";
import { PluginKey, type EditorState, type Transaction } from "@tiptap/pm/state";
import { AddMarkStep, RemoveMarkStep, ReplaceStep } from "@tiptap/pm/transform";
import { DecorationSet } from "@tiptap/pm/view";

/** One folded item as the host keeps it: see {@link signaturesOf}. */
export type ListFold = { text: string; ancestors: string; n: number };

/** What the host keeps of the open file's folds. */
export type ListFolds = {
  folds: readonly ListFold[];
  /** The file's folded items after a change: the whole list, to keep as it is. */
  onChange: (folds: ListFold[]) => void;
  /**
   * The item the file is zoomed into (list-zoom.ts), named like a fold but among all the items, not only
   * the parents; `onZoom` is given the one it is zoomed into after a change, or null. Without `onZoom` the
   * editor does not zoom.
   */
  zoom?: ListFold | null;
  onZoom?: (zoom: ListFold | null) => void;
  /** The file's name, the first of the zoom's breadcrumbs. */
  fileName?: string;
};

/** The most characters of an item's first line a signature keeps. */
const MAX_TEXT = 200;
/** The most folds a file keeps (the host keeps no more). */
export const MAX_FOLDS = 2000;
const SEPARATOR = "\u001f";

const ITEMS = new Set(["listItem", "taskItem"]);
const LISTS = new Set(["bulletList", "orderedList", "taskList"]);
export const isItem = (node: PmNode | null | undefined): boolean => !!node && ITEMS.has(node.type.name);
export const isList = (node: PmNode | null | undefined): boolean => !!node && LISTS.has(node.type.name);

/** A block move's folds travel with it: positions in `[from, to)` of the old text now start at `insertAt`. */
export type Moved = { from: number; to: number; insertAt: number };
export type FoldMeta = {
  /** The folded items' positions in the document the transaction ends with. */
  folded?: readonly number[];
  anim?: readonly (readonly [number, "in" | "out"])[] | "clear";
  hover?: number | null;
  moved?: Moved;
};

export const listFoldsKey = new PluginKey<FoldState>("latticeListFolds");

/** What list-zoom.ts keeps: whether the host asked for zoom, the zoomed item's position, and what hides the rest. */
export type ZoomState = {
  active: boolean;
  zoomed: number | null;
  decorations: DecorationSet;
};

/** list-zoom.ts's key, here so the folds can read the zoom: list-zoom.ts imports the folds' modules, never the reverse. */
export const listZoomKey = new PluginKey<ZoomState>("latticeListZoom");

export type FoldState = {
  active: boolean;
  /** Folded items, ascending; each has a nested list. */
  folded: readonly number[];
  /** The host's list these were resolved from, or null before a document came. */
  seen: readonly ListFold[] | null;
  /** The item whose bullet is under the pointer. */
  hover: number | null;
  /** Items whose nested lists are moving, by direction. */
  anim: ReadonlyMap<number, "in" | "out">;
  decorations: DecorationSet;
};

export const INACTIVE: FoldState = { active: false, folded: [], seen: null, hover: null, anim: new Map(), decorations: DecorationSet.empty };

/** Whether the host asked for folds in this editor. */
export const listFoldsActive = (state: EditorState): boolean => listFoldsKey.getState(state)?.active === true;

/** Every folded item the host keeps, those a zoom draws open included. */
export const keptFolds = (state: EditorState): readonly number[] => listFoldsKey.getState(state)?.folded ?? [];

/** The positions of the items `pos` is in, outermost first, `pos` itself last. */
export function chainOf(doc: PmNode, pos: number): number[] {
  const $inside = doc.resolve(pos + 1);
  const chain: number[] = [];
  for (let depth = 1; depth <= $inside.depth; depth += 1) {
    if (isItem($inside.node(depth))) chain.push($inside.before(depth));
  }
  return chain;
}

/** The items `state`'s zoom draws open: the zoomed item and the items it is in, outermost first; none when not zoomed. */
export function zoomChain(state: EditorState): number[] {
  const zoomed = listZoomKey.getState(state)?.zoomed ?? null;
  if (zoomed === null || zoomed >= state.doc.content.size || !isItem(state.doc.nodeAt(zoomed))) return [];
  return chainOf(state.doc, zoomed);
}

/** `folded` without the items `state`'s zoom draws open: of those folds, the ones that hide their lists now. */
export function effectiveFolds(state: EditorState, folded: readonly number[]): readonly number[] {
  const open = zoomChain(state);
  return open.length ? folded.filter((pos) => !open.includes(pos)) : folded;
}

/** The folded items whose lists are hidden now: the kept folds without those a zoom draws open. */
export const foldedItems = (state: EditorState): readonly number[] => effectiveFolds(state, keptFolds(state));

/** FNV-1a over UTF-16 units, as eight hex digits. */
function hash(text: string): string {
  let value = 0x811c9dc5;
  for (let index = 0; index < text.length; index += 1) {
    value ^= text.charCodeAt(index);
    value = Math.imul(value, 0x01000193) >>> 0;
  }
  return value.toString(16).padStart(8, "0");
}

/** An item's first line of text, which names it. */
export function firstLine(item: PmNode): string {
  const first = item.firstChild;
  const text = first?.isTextblock ? first.textContent.replace(/\s+/g, " ").trim() : "";
  const characters = Array.from(text);
  return characters.length > MAX_TEXT ? characters.slice(0, MAX_TEXT).join("") : text;
}

/** An item that has nested lists, with what names it. */
export type Parent = { pos: number; node: PmNode; descendants: number; signature: ListFold };

export function hasNestedList(item: PmNode): boolean {
  let found = false;
  item.forEach((child) => {
    if (isList(child)) found = true;
  });
  return found;
}

/** Every item with nested lists, in reading order, each with its descendants' count and its signature. */
export function scan(doc: PmNode): Parent[] {
  const parents: Parent[] = [];
  const occurrences = new Map<string, number>();
  const walk = (container: PmNode, start: number, chain: readonly string[]): number => {
    let items = 0;
    container.forEach((child, offset) => {
      const pos = start + offset;
      if (isItem(child)) {
        items += 1;
        const line = firstLine(child);
        let parent: Parent | null = null;
        if (hasNestedList(child)) {
          const ancestors = hash(chain.join(SEPARATOR));
          const key = `${ancestors}${SEPARATOR}${line}`;
          const n = occurrences.get(key) ?? 0;
          occurrences.set(key, n + 1);
          parent = { pos, node: child, descendants: 0, signature: { text: line, ancestors, n } };
          parents.push(parent);
        }
        const inner = walk(child, pos + 1, [...chain, line]);
        items += inner;
        if (parent) parent.descendants = inner;
      } else if (!child.isTextblock && !child.isAtom) {
        items += walk(child, pos + 1, chain);
      }
    });
    return items;
  };
  walk(doc, 0, []);
  return parents;
}

export const same = (left: readonly ListFold[], right: readonly ListFold[]) =>
  left.length === right.length && left.every((fold, index) => fold.text === right[index]!.text && fold.ancestors === right[index]!.ancestors && fold.n === right[index]!.n);

/** The host's folds as positions of the items they name; one no item matches is dropped. */
export function resolveFolds(parents: readonly Parent[], folds: readonly ListFold[]): number[] {
  const wanted = new Set(folds.map((fold) => `${fold.ancestors}${SEPARATOR}${fold.n}${SEPARATOR}${fold.text}`));
  return parents
    .filter((parent) => wanted.has(`${parent.signature.ancestors}${SEPARATOR}${parent.signature.n}${SEPARATOR}${parent.signature.text}`))
    .map((parent) => parent.pos);
}

/** The signatures of the folded items, in reading order. */
export function signaturesOf(parents: readonly Parent[], folded: ReadonlySet<number>): ListFold[] {
  return parents.filter((parent) => folded.has(parent.pos)).map((parent) => parent.signature).slice(0, MAX_FOLDS);
}

/** Whether an edit changed only text inside one textblock, so no item or list was added, moved or removed. */
export function textOnly(transaction: Transaction): boolean {
  return transaction.steps.every((step, index) => {
    if (step instanceof AddMarkStep || step instanceof RemoveMarkStep) return true;
    if (!(step instanceof ReplaceStep)) return false;
    const { from, to, slice } = step as unknown as { from: number; to: number; slice: { content: PmNode["content"]; openStart: number; openEnd: number } };
    const doc = transaction.docs[index]!;
    const $from = doc.resolve(from);
    let inline = true;
    slice.content.forEach((child) => {
      if (!child.isInline) inline = false;
    });
    return inline && slice.openStart === 0 && slice.openEnd === 0 && $from.parent.isTextblock && $from.sameParent(doc.resolve(to));
  });
}

/**
 * The positions after the transaction: each moved block's own go with it, the rest are mapped.
 * An item the edit deleted does not fold whatever now sits at its place (its next sibling): a
 * position mapped out of a deletion stays only where the same item (by its first line) is there.
 */
export function mapFolded(folded: readonly number[], transaction: Transaction, moved: Moved | undefined): number[] {
  const out: number[] = [];
  for (const pos of folded) {
    if (moved && pos >= moved.from && pos < moved.to) {
      out.push(moved.insertAt + (pos - moved.from));
      continue;
    }
    const result = transaction.mapping.mapResult(pos, 1);
    if (result.deleted) {
      const was = transaction.before.nodeAt(pos);
      const now = transaction.doc.nodeAt(result.pos);
      if (!was || !now || firstLine(was) !== firstLine(now)) continue;
    }
    out.push(result.pos);
  }
  return out.sort((left, right) => left - right);
}

/** The positions that are still an item with a nested list. */
export function stillParents(doc: PmNode, folded: readonly number[]): number[] {
  const out: number[] = [];
  for (const pos of folded) {
    if (pos < 0 || pos > doc.content.size) continue;
    const node = doc.nodeAt(pos);
    if (node && isItem(node) && hasNestedList(node) && out[out.length - 1] !== pos) out.push(pos);
  }
  return out;
}

/** The item a position is in whose fold hides it, outermost first: an item folded with a nested list on the way to `$pos`. */
export function hidingItems(doc: PmNode, pos: number, folded: ReadonlySet<number>): number[] {
  const $pos = doc.resolve(pos);
  const hiding: number[] = [];
  for (let depth = 1; depth < $pos.depth; depth += 1) {
    if (isItem($pos.node(depth)) && folded.has($pos.before(depth)) && isList($pos.node(depth + 1))) hiding.push($pos.before(depth));
  }
  return hiding;
}

export const isHidden = (doc: PmNode, pos: number, folded: ReadonlySet<number>) => folded.size > 0 && hidingItems(doc, pos, folded).length > 0;

/**
 * Where the caret goes when `folded` hides it: the end of the text of the outermost item hiding it. Null when it
 * stays: nothing hides it, or a selection whose anchor is drawn reaches into the hidden text.
 */
export function caretOutOfFolds(state: EditorState, folded: ReadonlySet<number>): number | null {
  const { selection } = state;
  const hider = hidingItems(state.doc, selection.head, folded)[0];
  if (hider === undefined || (!selection.empty && !isHidden(state.doc, selection.anchor, folded))) return null;
  return endOfText(state.doc, hider);
}

/** The offset of `child` among the children of `parent`. */
export function childOffset(parent: PmNode, index: number): number {
  let offset = 0;
  for (let at = 0; at < index; at += 1) offset += parent.child(at).nodeSize;
  return offset;
}

/** The item at the caret (the innermost) and the position it starts at. */
export function itemAt(state: EditorState, pos = state.selection.$from.pos): { node: PmNode; pos: number; depth: number } | null {
  const $pos = state.doc.resolve(pos);
  for (let depth = $pos.depth; depth > 0; depth -= 1) {
    if (isItem($pos.node(depth))) return { node: $pos.node(depth), pos: $pos.before(depth), depth };
  }
  return null;
}

/** The items under `item` that have nested lists, with the item itself when it has one. */
export function parentsWithin(parents: readonly Parent[], item: Parent): number[] {
  const end = item.pos + item.node.nodeSize;
  return parents.filter((parent) => parent.pos >= item.pos && parent.pos < end).map((parent) => parent.pos);
}

/** The caret at the end of `item`'s own text, where a folded item's caret goes. */
export function endOfText(doc: PmNode, itemPos: number): number | null {
  const item = doc.nodeAt(itemPos);
  const first = item?.firstChild;
  return first?.isTextblock ? itemPos + 1 + first.nodeSize - 1 : null;
}


/** An item, wherever it sits, with what names it among all the items (the parents' own signature counts only parents). */
export type NamedItem = { pos: number; node: PmNode; signature: ListFold; chain: readonly number[] };

/** Every item in reading order; `chain` holds the positions of the items it sits in, outermost first. */
export function namedItems(doc: PmNode): NamedItem[] {
  const items: NamedItem[] = [];
  const occurrences = new Map<string, number>();
  const walk = (container: PmNode, start: number, lines: readonly string[], chain: readonly number[]) => {
    container.forEach((child, offset) => {
      const pos = start + offset;
      if (isItem(child)) {
        const line = firstLine(child);
        const ancestors = hash(lines.join(SEPARATOR));
        const key = `${ancestors}${SEPARATOR}${line}`;
        const n = occurrences.get(key) ?? 0;
        occurrences.set(key, n + 1);
        items.push({ pos, node: child, signature: { text: line, ancestors, n }, chain });
        walk(child, pos + 1, [...lines, line], [...chain, pos]);
      } else if (!child.isTextblock && !child.isAtom) {
        walk(child, pos + 1, lines, chain);
      }
    });
  };
  walk(doc, 0, [], []);
  return items;
}

export const sameFold = (left: ListFold | null | undefined, right: ListFold | null | undefined) =>
  left === right || (!!left && !!right && left.text === right.text && left.ancestors === right.ancestors && left.n === right.n);
