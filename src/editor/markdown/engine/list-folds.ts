/**
 * Folding for the visual engine's lists (the native app's editor asks for it
 * through `listFolds`, visual-editor-props.ts): an item that has nested lists
 * folds to hide them, so a long list reads as an outline. A click on the
 * bullet or number of such an item folds or unfolds it (with Alt, with all
 * its descendants). The bullet or number of any item is also its handle: a
 * drag from it moves the item (chrome/item-drag.ts), a click on a leaf's does
 * nothing, and none selects the item. A click on the thin line under an unfolded parent folds
 * it, and the keys fold the item at the caret (⌘.) or every item (⌘⇧.).
 * Folding hides only nested lists; continuation paragraphs stay.
 *
 * Folds are the host's to keep, never the document's: no attribute and no
 * Markdown carries them, folding is no edit and sends nothing to
 * `onChangeMarkdown`. The host keeps each file's folded items by signature
 * (the item's first line of text, a hash of its ancestors' text, and which of
 * the items sharing both it is), so a fold survives edits made elsewhere; one
 * whose item no longer matches is dropped. While the file is open the folded
 * items are positions, moved through each transaction, so typing in a folded
 * item's own text keeps it folded; a block move carries its folds along.
 *
 * The caret never rests in hidden text: folding the item that holds it puts
 * it at the end of that item's text, arrow keys step over folded subtrees,
 * and anything else that lands it inside (find, a jump, undo, Split's sync)
 * unfolds the items that hide it.
 *
 * A zoom (list-zoom.ts) draws the zoomed item and the items it is in open
 * whatever their folds, which it never changes: they hide nothing while the
 * zoom shows them, no key or press changes them from inside it, and they hide
 * their lists again when the zoom is left.
 *
 * The outline keys live here too, since an outline is what folding is for,
 * and only run where the host asks for folds: Enter at the end of an
 * unfolded parent starts its first child (of a folded one, a sibling after
 * the subtree), Enter in an empty item adds another empty item after it at
 * the same level, Backspace at the start of an item with children joins it to
 * the previous visible item and the children follow, Backspace in an empty
 * item removes only that item and puts the caret at the end of the line
 * above it, and Tab under a folded sibling unfolds it (the caret lands inside
 * it, which unfolds it).
 *
 */
import { t } from "@lingui/core/macro";
import { Extension, type Editor } from "@tiptap/core";
import type { Node as PmNode } from "@tiptap/pm/model";
import { Plugin, TextSelection, type EditorState } from "@tiptap/pm/state";
import { Decoration, DecorationSet, type EditorView } from "@tiptap/pm/view";
import { animationTiming, springExit } from "../../../components/ui/motion-values";
import { CANONICAL } from "./canonical-meta";
import { ENGINE_SHORTCUTS } from "./engine-shortcuts";
import {
  INACTIVE, MAX_FOLDS, caretOutOfFolds, effectiveFolds, endOfText, foldedItems, hidingItems, isHidden, isItem, itemAt, listFoldsActive, listFoldsKey,
  listZoomKey, mapFolded, parentsWithin, resolveFolds, same, scan, signaturesOf, stillParents, textOnly, zoomChain, type FoldMeta, type FoldState,
  type ListFold, type ListFolds,
} from "./list-fold-model";
import { beginItemDrag } from "./chrome/item-drag";
import { enterAboveItemBlocks, enterAtParentEnd, enterInEmptyItem, joinIntoPrevious, removeEmptyItem } from "./outline-keys";
import { drawsMarker } from "./task-markers";

export { listFoldsActive, listFoldsKey, type FoldMeta, type ListFold, type ListFolds };

/** Expanding takes the design system's moderate tier, collapsing its exit duration: the eye follows what appears. */
function motion(direction: "in" | "out"): { duration: number; easing: string } {
  const timing = animationTiming("moderate");
  return direction === "in" ? timing : { ...timing, duration: springExit.moderate.duration * 1000 };
}

function foldTag(): HTMLElement {
  const tag = document.createElement("span");
  tag.className = "lx-fold-tag";
  tag.contentEditable = "false";
  tag.textContent = "⋯";
  tag.title = t`Expand`;
  tag.setAttribute("role", "button");
  tag.setAttribute("aria-label", t`Collapsed, expand`);
  return tag;
}

function buildDecorations(doc: PmNode, folded: ReadonlySet<number>, hover: number | null, anim: ReadonlyMap<number, "in" | "out">): DecorationSet {
  const decorations = scan(doc).map((parent) => {
    const closed = folded.has(parent.pos);
    const attributes: Record<string, string> = {
      "data-lx-fold": closed ? "folded" : "open",
      "data-lx-fold-n": String(parent.descendants),
      "aria-expanded": String(!closed),
    };
    if (closed) attributes.class = "lx-folded";
    const motion = anim.get(parent.pos);
    if (motion) attributes["data-lx-fold-anim"] = motion;
    if (hover === parent.pos) {
      attributes["data-lx-fold-hover"] = "";
      attributes.title = closed ? t`Expand · ${parent.descendants} items` : t`Collapse`;
    }
    return Decoration.node(parent.pos, parent.pos + parent.node.nodeSize, attributes);
  });
  // A folded numbered item has no ring: a "⋯" tag ends its first line and unfolds it. A widget, so it is never document text, copied or exported.
  // A task item among the numbers draws its number too (task-markers.ts), so it gets the tag as well.
  for (const parent of scan(doc)) {
    if (!folded.has(parent.pos) || doc.resolve(parent.pos).parent.type.name !== "orderedList") continue;
    const at = endOfText(doc, parent.pos);
    if (at === null) continue;
    decorations.push(Decoration.widget(at, foldTag, { side: 10, key: `lx-fold-tag-${parent.pos}`, ignoreSelection: true, stopEvent: () => false }));
  }
  return DecorationSet.create(doc, decorations);
}

/** Fold or unfold the item at `pos`, with its descendants when `deep`; the caret in what folds goes to the item's text. */
function toggleFold(view: EditorView, pos: number, deep = false): boolean {
  const { state } = view;
  const current = listFoldsKey.getState(state);
  if (!current?.active) return false;
  // An item a zoom draws open would fold or unfold where nothing shows it: its fold waits for the zoom to be left.
  if (zoomChain(state).includes(pos)) return true;
  const parents = scan(state.doc);
  const target = parents.find((parent) => parent.pos === pos);
  if (!target) return false;
  const folded = new Set(current.folded);
  const closing = !folded.has(pos);
  const affected = deep ? parentsWithin(parents, target) : [pos];
  for (const at of affected) {
    if (closing) folded.add(at);
    else folded.delete(at);
  }
  return dispatchFolds(view, folded, [[pos, closing ? "out" : "in"]]);
}

/** Dispatch a new set of folds; a caret the folds would hide goes to the end of the text of the item that hides it. */
function dispatchFolds(view: EditorView, folded: ReadonlySet<number>, anim: FoldMeta["anim"]): boolean {
  const { state } = view;
  const sorted = [...folded].sort((left, right) => left - right);
  const transaction = state.tr.setMeta(listFoldsKey, { folded: sorted, anim } satisfies FoldMeta).setMeta("addToHistory", false);
  const at = caretOutOfFolds(state, new Set(effectiveFolds(state, sorted)));
  if (at !== null) transaction.setSelection(TextSelection.create(state.doc, at));
  view.dispatch(transaction);
  return true;
}

/** ⌘.: the item at the caret, or its parent when it has nothing nested. */
function toggleAtCaret(view: EditorView): boolean {
  const { state } = view;
  if (!listFoldsActive(state)) return false;
  const parents = scan(state.doc);
  const own = itemAt(state);
  if (!own) return false;
  const direct = parents.find((parent) => parent.pos === own.pos);
  if (direct) return toggleFold(view, direct.pos);
  const $pos = state.doc.resolve(own.pos);
  for (let depth = $pos.depth; depth > 0; depth -= 1) {
    if (isItem($pos.node(depth))) return toggleFold(view, $pos.before(depth));
  }
  return false;
}

/** ⌘⇧.: fold every item with children when any is open, else unfold them all; those a zoom draws open keep their folds. */
function toggleAll(view: EditorView): boolean {
  const { state } = view;
  const current = listFoldsKey.getState(state);
  if (!current?.active) return false;
  const parents = scan(state.doc);
  if (!parents.length) return false;
  const open = new Set(zoomChain(state));
  const folded = new Set(current.folded);
  const others = parents.filter((parent) => !open.has(parent.pos));
  const anyOpen = others.some((parent) => !folded.has(parent.pos));
  const next = new Set(current.folded.filter((pos) => open.has(pos)));
  if (anyOpen) for (const parent of others) next.add(parent.pos);
  return dispatchFolds(view, next, "clear");
}

/**
 * What the pointer is on: the bullet or number of an item (`parent` when it has nested lists to fold), the "+N"
 * chip of a folded task item, or the guide line under an unfolded parent.
 */
type Hit = { pos: number; kind: "bullet" | "chip" | "guide"; parent: boolean };

function pseudoBox(element: Element, pseudo: "::before" | "::after"): { left: number; right: number; top: number; bottom: number } | null {
  const style = getComputedStyle(element, pseudo);
  const rect = element.getBoundingClientRect();
  const left = parseFloat(style.left);
  const top = parseFloat(style.top);
  const width = parseFloat(style.width);
  const height = parseFloat(style.height);
  if (![left, top, width, height].every(Number.isFinite)) return null;
  return { left: rect.left + left, right: rect.left + left + width, top: rect.top + top, bottom: rect.top + top + height };
}

function itemPosOf(view: EditorView, element: HTMLElement): number | null {
  try {
    const inside = view.posAtDOM(element, 0);
    const $inside = view.state.doc.resolve(inside);
    return isItem($inside.parent) ? $inside.before() : null;
  } catch {
    return null;
  }
}

/**
 * Items with a bullet or number of their own: not a task item of a checklist of its own (its checkbox ticks it; one in
 * a bullet or numbered list draws its list's marker, task-markers.ts), not the zoomed title or the items dissolved on
 * the way to it.
 */
function hasBullet(item: HTMLElement): boolean {
  return (item.getAttribute("data-type") !== "taskItem" || drawsMarker(item)) && !item.classList.contains("lx-zoom-root") && !item.classList.contains("lx-zoom-path");
}

function hitAt(view: EditorView, event: MouseEvent): Hit | null {
  const target = event.target instanceof HTMLElement ? event.target : null;
  if (!target || !view.dom.contains(target)) return null;
  const x = event.clientX;
  const y = event.clientY;
  const insideBox = (box: { left: number; right: number; top: number; bottom: number }) => x >= box.left && x <= box.right && y >= box.top && y <= box.bottom;
  const asItem = (element: HTMLElement | null): HTMLElement | null => (element?.tagName === "LI" ? element : null);
  /** A bullet hit on `item`, or null where a press there does nothing: a leaf's bullet only drags, so a read-only page has none. */
  const bulletOf = (item: HTMLElement): Hit | null => {
    const parent = item.hasAttribute("data-lx-fold");
    if (!parent && !view.editable) return null;
    const pos = itemPosOf(view, item);
    return pos === null ? null : { pos, kind: "bullet", parent };
  };

  // A task item of a checklist of its own has no bullet: a folded one shows a "+N" chip at the end of its row.
  const row = asItem(target);
  if (row?.getAttribute("data-type") === "taskItem" && !drawsMarker(row) && row.getAttribute("data-lx-fold") === "folded") {
    const content = row.querySelector(":scope > div");
    const box = content?.getBoundingClientRect();
    // The chip sits past the end of the row's text: right of it in left-to-right text, left of it in right-to-left.
    const rtl = getComputedStyle(row).direction === "rtl";
    const edge = (rtl ? box?.left : box?.right) ?? 0;
    const measured = edge > 0;
    if (!measured || (rtl ? x <= edge : x >= edge)) {
      const pos = itemPosOf(view, row);
      return pos === null ? null : { pos, kind: "chip", parent: true };
    }
    return null;
  }

  if (target.tagName === "UL" || target.tagName === "OL" || row) {
    const list = row ? row.parentElement : target;
    if (!list) return null;
    // The guide: the thin line drawn under an unfolded parent.
    const owner = asItem(list.parentElement) ?? asItem(list.parentElement?.parentElement ?? null);
    if (owner && owner.getAttribute("data-lx-fold") === "open") {
      const box = pseudoBox(list, "::before");
      if (box && insideBox(box)) {
        const pos = itemPosOf(view, owner);
        if (pos !== null) return { pos, kind: "guide", parent: true };
      }
    }
    // The bullet or number of an item, in the list margin.
    // No layout to measure (a test's DOM): a press on an item's own box is its bullet.
    if (row && row.getBoundingClientRect().height === 0) return hasBullet(row) ? bulletOf(row) : null;
    const children = Array.from(list.children).filter((child): child is HTMLElement => child instanceof HTMLElement && child.tagName === "LI");
    let low = 0;
    let high = children.length - 1;
    // The items run down the page, so the one at this height is found by halving.
    while (low <= high) {
      const middle = (low + high) >> 1;
      const rect = children[middle]!.getBoundingClientRect();
      if (y < rect.top) high = middle - 1;
      else if (y > rect.bottom) low = middle + 1;
      else {
        const child = children[middle]!;
        if (!hasBullet(child)) return null;
        const box = pseudoBox(child, "::before");
        return (box ? insideBox(box) : row === child) ? bulletOf(child) : null;
      }
    }
  }
  return null;
}

/** Clear the finished motion so the folded subtree hides. */
function settle(view: EditorView) {
  if (view.isDestroyed) return;
  const current = listFoldsKey.getState(view.state);
  if (!current?.anim.size) return;
  view.dispatch(view.state.tr.setMeta(listFoldsKey, { anim: "clear" } satisfies FoldMeta).setMeta("addToHistory", false));
}

function motionAllowed(view: EditorView): boolean {
  if (typeof window.matchMedia === "function" && window.matchMedia("(prefers-reduced-motion: reduce)").matches) return false;
  const frame = view.dom.closest<HTMLElement>(".lx-md-editor");
  const duration = frame ? getComputedStyle(frame).getPropertyValue("--dur-med").trim() : "";
  return !(duration && parseFloat(duration) === 0);
}

/**
 * Clips the list to its own height (and a margin on the sides, where the guide line is drawn) without making it a
 * block formatting context, which overflow: hidden does: the first item's top margin would then stop collapsing
 * through the list at the first frame and the text below would jump.
 */
// eslint-disable-next-line lingui/no-unlocalized-strings -- a CSS clip-path value
const CLIP = "inset(0 -3em)";

/** Run the nested lists' height and fade for the items that just began to move. */
function animate(view: EditorView, previous: FoldState, now: FoldState) {
  const starting = [...now.anim].filter(([pos, direction]) => previous.anim.get(pos) !== direction);
  if (!starting.length) return;
  const allowed = motionAllowed(view);
  for (const [pos, direction] of starting) {
    const element = view.nodeDOM(pos);
    const timing = motion(direction);
    const lists = element instanceof HTMLElement ? Array.from(element.querySelectorAll<HTMLElement>(":scope > :is(ul, ol), :scope > div > :is(ul, ol)")) : [];
    if (!allowed || typeof lists[0]?.animate !== "function") {
      queueMicrotask(() => settle(view));
      continue;
    }
    for (const list of lists) {
      const height = list.offsetHeight;
      const frames = direction === "in"
        ? [{ height: "0px", opacity: 0, clipPath: CLIP }, { height: `${height}px`, opacity: 1, clipPath: CLIP }]
        : [{ height: `${height}px`, opacity: 1, clipPath: CLIP }, { height: "0px", opacity: 0, clipPath: CLIP }];
      list.animate(frames, timing);
    }
    window.setTimeout(() => settle(view), timing.duration);
  }
}

/** The textblock before or after the caret's own that a step in `direction` would reach, and the visible one past any folded subtrees. */
function visibleNeighbour(state: EditorState, direction: 1 | -1): { first: number; next: number } | null {
  const folded = new Set(foldedItems(state));
  const blocks: { start: number; end: number }[] = [];
  state.doc.descendants((node, pos) => {
    if (node.isTextblock) blocks.push({ start: pos + 1, end: pos + node.nodeSize - 1 });
    return !node.isTextblock;
  });
  const here = blocks.findIndex((block) => state.selection.head >= block.start && state.selection.head <= block.end);
  if (here < 0) return null;
  const nearest = blocks[here + direction];
  if (!nearest || !isHidden(state.doc, nearest.start, folded)) return null;
  for (let at = here + direction; at >= 0 && at < blocks.length; at += direction) {
    if (!isHidden(state.doc, blocks[at]!.start, folded)) return { first: direction > 0 ? blocks[at]!.start : blocks[at]!.end, next: at };
  }
  return null;
}

/** Arrow keys over a folded subtree: the caret goes to the next visible line, keeping its column where the view can tell. */
function stepOver(view: EditorView, event: KeyboardEvent): boolean {
  if (event.shiftKey || event.altKey || event.metaKey || event.ctrlKey || !view.state.selection.empty) return false;
  const vertical = event.key === "ArrowDown" || event.key === "ArrowUp";
  const horizontal = event.key === "ArrowRight" || event.key === "ArrowLeft";
  if (!vertical && !horizontal) return false;
  if (!foldedItems(view.state).length) return false;
  const direction = event.key === "ArrowDown" || event.key === "ArrowRight" ? 1 : -1;
  const edge = vertical ? (direction > 0 ? "down" : "up") : (direction > 0 ? "forward" : "backward");
  if (!view.endOfTextblock(edge)) return false;
  const found = visibleNeighbour(view.state, direction);
  if (!found) return false;
  let target = found.first;
  if (vertical) {
    try {
      const from = view.coordsAtPos(view.state.selection.head);
      const there = view.coordsAtPos(found.first);
      const hit = view.posAtCoords({ left: from.left, top: (there.top + there.bottom) / 2 });
      if (hit && view.state.doc.resolve(hit.pos).parent.isTextblock && !isHidden(view.state.doc, hit.pos, new Set(foldedItems(view.state)))) target = hit.pos;
    } catch {
      target = found.first;
    }
  }
  event.preventDefault();
  view.dispatch(view.state.tr.setSelection(TextSelection.create(view.state.doc, target)).scrollIntoView());
  return true;
}

function setFrameAttribute(view: EditorView, name: string, on: boolean) {
  view.dom.closest<HTMLElement>(".lx-md-editor")?.toggleAttribute(name, on);
}

function setFrameValue(view: EditorView, name: string, value: string | null) {
  const frame = view.dom.closest<HTMLElement>(".lx-md-editor");
  if (!frame) return;
  if (value === null) frame.removeAttribute(name);
  else if (frame.getAttribute(name) !== value) frame.setAttribute(name, value);
}

export const ListFoldsExtension = Extension.create<{ source: () => ListFolds | undefined }>({
  name: "latticeListFolds",
  priority: 950,
  addOptions: () => ({ source: () => undefined }),
  addKeyboardShortcuts() {
    const gated = (run: (editor: Editor) => boolean) => ({ editor }: { editor: Editor }) =>
      !!this.options.source() && editor.isEditable && !editor.view.composing && run(editor);
    const fold = ({ editor }: { editor: Editor }) => !!this.options.source() && toggleAtCaret(editor.view);
    const foldAll = ({ editor }: { editor: Editor }) => !!this.options.source() && toggleAll(editor.view);
    return {
      [ENGINE_SHORTCUTS.foldItem.keys[0]]: fold,
      [ENGINE_SHORTCUTS.foldAll.keys[0]]: foldAll,
      "Mod->": foldAll,
      // A typeahead menu (slash, wiki link, citation) takes Enter to accept its item; a task item's input rule
      // takes the Backspace right after it to give the typed text back.
      Enter: gated((editor) => !editor.view.dom.hasAttribute("aria-controls") && (enterAtParentEnd(editor) || enterAboveItemBlocks(editor) || enterInEmptyItem(editor))),
      Backspace: gated((editor) => editor.commands.undoInputRule() || joinIntoPrevious(editor) || removeEmptyItem(editor)),
    };
  },
  addProseMirrorPlugins() {
    const { source } = this.options;
    const emitted = new WeakMap<EditorView, readonly ListFold[]>();
    return [new Plugin<FoldState>({
      key: listFoldsKey,
      state: {
        init: (_config, state) => {
          const host = source();
          if (!host) return INACTIVE;
          // A document the editor was made with takes the host's folds now; an empty one waits for its text.
          const parents = scan(state.doc);
          const folded = resolveFolds(parents, host.folds).slice(0, MAX_FOLDS);
          return {
            active: true, folded, seen: parents.length || state.doc.textContent ? host.folds : null, hover: null, anim: new Map(),
            decorations: buildDecorations(state.doc, new Set(effectiveFolds(state, folded)), null, new Map()),
          };
        },
        apply: (transaction, value, previous, state) => {
          const host = source();
          if (!host) return INACTIVE;
          const meta = transaction.getMeta(listFoldsKey) as FoldMeta | undefined;
          let { folded, seen, hover, anim } = value;
          let rebuild = !value.active || meta !== undefined;
          // A zoom draws the items it is in open, so the folds are drawn again whenever it moves. The zoom's plugin
          // comes before this one (its extension's priority is higher): `state` already holds the zoom this
          // transaction ends with, here and in `init`.
          if ((listZoomKey.getState(previous)?.zoomed ?? null) !== (listZoomKey.getState(state)?.zoomed ?? null)) rebuild = true;
          if (transaction.getMeta(CANONICAL) || !value.active) {
            // A document the host handed over: the host's folds when it sent new ones (another file),
            // else the folds this text had, found again in the new text.
            const wanted = value.active && seen === host.folds ? signaturesOf(scan(previous.doc), new Set(folded)) : host.folds;
            folded = resolveFolds(scan(state.doc), wanted).slice(0, MAX_FOLDS);
            seen = host.folds;
            anim = new Map();
            hover = null;
            rebuild = true;
          } else if (transaction.docChanged) {
            // Typing into a document that never had text (a new file) is the first the host's folds can be told of.
            if (seen === null) seen = host.folds;
            folded = mapFolded(folded, transaction, meta?.moved);
            if (hover !== null) hover = transaction.mapping.map(hover, 1);
            if (anim.size) anim = new Map([...anim].map(([pos, direction]) => [transaction.mapping.map(pos, 1), direction]));
            if (!textOnly(transaction)) {
              folded = stillParents(state.doc, folded);
              rebuild = true;
            }
          }
          if (meta?.folded) folded = meta.folded;
          if (meta?.anim === "clear") anim = new Map();
          else if (meta?.anim) anim = new Map(meta.anim);
          if (meta && "hover" in meta) hover = meta.hover ?? null;
          if (!rebuild && !transaction.docChanged) return value;
          const decorations = rebuild
            ? buildDecorations(state.doc, new Set(effectiveFolds(state, folded)), hover, anim)
            : value.decorations.map(transaction.mapping, transaction.doc);
          return { active: true, folded, seen, hover, anim, decorations };
        },
      },
      appendTransaction(transactions, _before, state) {
        const current = listFoldsKey.getState(state);
        if (!current?.active || !current.folded.length) return null;
        if (!transactions.some((transaction) => transaction.docChanged || transaction.selectionSet)) return null;
        const { selection } = state;
        const folded = new Set(foldedItems(state));
        const head = isHidden(state.doc, selection.head, folded);
        const anchor = isHidden(state.doc, selection.anchor, folded);
        if (!head || (!selection.empty && !anchor)) return null;
        const hiding = new Set(hidingItems(state.doc, selection.head, folded));
        const open = current.folded.filter((pos) => !hiding.has(pos));
        return state.tr.setMeta(listFoldsKey, { folded: open } satisfies FoldMeta).setMeta("addToHistory", false);
      },
      props: {
        decorations: (state) => listFoldsKey.getState(state)?.decorations,
        handleKeyDown: (view, event) => (source() ? stepOver(view, event) : false),
        handleDOMEvents: {
          mousedown: (view, event) => {
            if (!source() || event.button !== 0) return false;
            const tag = event.target instanceof HTMLElement ? event.target.closest(".lx-fold-tag") : null;
            if (tag && view.dom.contains(tag)) {
              event.preventDefault();
              const owner = tag.closest("li");
              const at = owner ? itemPosOf(view, owner) : null;
              if (at !== null) toggleFold(view, at);
              return true;
            }
            const hit = hitAt(view, event);
            if (!hit) return false;
            event.preventDefault();
            if (hit.kind !== "bullet") {
              toggleFold(view, hit.pos);
              return true;
            }
            // A bullet drags its item; pressed and released where it was, it folds one with nested lists (with
            // Alt, with all its descendants) and does nothing for a leaf. It never selects the item.
            const element = view.nodeDOM(hit.pos);
            if (!(element instanceof HTMLElement) || !view.editable) {
              if (hit.parent) toggleFold(view, hit.pos, event.altKey);
              return true;
            }
            const deep = event.altKey;
            beginItemDrag(view, { element, position: hit.pos, kind: "item" }, event, (dragged) => {
              if (!dragged && hit.parent && !view.isDestroyed) toggleFold(view, hit.pos, deep);
            });
            return true;
          },
          mousemove: (view, event) => {
            if (!source()) return false;
            const hit = hitAt(view, event);
            const pos = hit?.kind === "bullet" && hit.parent ? hit.pos : null;
            // The cursor: a hand for a bullet that drags its item, a pointer for what only presses.
            setFrameValue(view, "data-lx-fold-hit", hit === null ? null : hit.kind === "bullet" && view.editable ? "bullet" : "press");
            if (pos !== (listFoldsKey.getState(view.state)?.hover ?? null)) {
              view.dispatch(view.state.tr.setMeta(listFoldsKey, { hover: pos } satisfies FoldMeta).setMeta("addToHistory", false));
            }
            return false;
          },
          mouseleave: (view) => {
            setFrameValue(view, "data-lx-fold-hit", null);
            if (listFoldsKey.getState(view.state)?.hover != null) {
              view.dispatch(view.state.tr.setMeta(listFoldsKey, { hover: null } satisfies FoldMeta).setMeta("addToHistory", false));
            }
            return false;
          },
        },
      },
      view: (view) => {
        setFrameAttribute(view, "data-list-folds", !!source());
        // A read-only surface is never focused (it has no tabindex), so its fold keys go to the page: they are
        // read on the document, for a key pressed on the page itself or inside this editor's frame.
        const onKey = (event: KeyboardEvent) => {
          if (!source() || view.editable || view.isDestroyed || !(event.metaKey || event.ctrlKey) || event.altKey || (event.key !== "." && event.key !== ">")) return;
          const frame = view.dom.closest(".lx-md-editor");
          const target = event.target instanceof Node ? event.target : null;
          if (target !== view.dom.ownerDocument.body && !(frame && target && frame.contains(target))) return;
          event.preventDefault();
          if (event.shiftKey || event.key === ">") toggleAll(view);
          else toggleAtCaret(view);
        };
        view.dom.ownerDocument.addEventListener("keydown", onKey);
        return {
          update: (updated, before) => {
            const host = source();
            setFrameAttribute(updated, "data-list-folds", !!host);
            const now = listFoldsKey.getState(updated.state);
            const was = listFoldsKey.getState(before);
            if (!host || !now?.active || now === was) return;
            if (was) animate(updated, was, now);
            if (now.seen !== host.folds && emitted.get(updated) !== host.folds) return;
            const last = emitted.get(updated) ?? host.folds;
            if (!now.folded.length && !last.length) return;
            const signatures = signaturesOf(scan(updated.state.doc), new Set(now.folded));
            if (same(signatures, last)) return;
            emitted.set(updated, signatures);
            host.onChange(signatures);
          },
          destroy: () => {
            view.dom.ownerDocument.removeEventListener("keydown", onKey);
            setFrameAttribute(view, "data-list-folds", false);
          },
        };
      },
    })];
  },
});
