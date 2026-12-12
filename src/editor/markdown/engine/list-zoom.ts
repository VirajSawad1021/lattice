/**
 * Zooming into a list item (the native app's editor asks for it through
 * `listFolds.onZoom`, visual-editor-props.ts), as Dynalist's ⌘] does: the
 * page shows only the item and its subtree, the item's own text as a title
 * that stays editable, under breadcrumbs (file › ancestors › item) that step
 * back out. Folding keeps working inside; zooming into a folded item opens it.
 *
 * Zoom is the host's to keep, never the document's, like the folds: nothing
 * in the Markdown carries it and entering or leaving it sends nothing to
 * `onChangeMarkdown`. The host keeps the zoomed item by signature (the item's
 * first line, a hash of its ancestors' text and which of the items sharing
 * both it is); while the file is open it is a position, moved through each
 * transaction. An item that is deleted gives the zoom to its nearest
 * ancestor that is left, and a caret taken outside the zoom by a jump leaves
 * the zoom: what the caret lands on is shown rather than hidden.
 *
 * The outside is hidden by node decorations: items on the way to the zoomed
 * one are dissolved (`display: contents`) so the zoomed item stands at the
 * top of the page, everything else outside it is not drawn.
 *
 * Entering or leaving a zoom is a cut: the page is drawn zoomed in the frame
 * after the press. A fade in from nothing kept the new page's text faint for
 * the fade's whole length, which read as the text arriving late.
 */
import { t } from "@lingui/core/macro";
import { Extension, type Editor } from "@tiptap/core";
import type { Node as PmNode } from "@tiptap/pm/model";
import { Plugin, PluginKey, TextSelection, type EditorState, type Transaction } from "@tiptap/pm/state";
import { Decoration, DecorationSet, type EditorView } from "@tiptap/pm/view";
import { selectedGroup } from "./block-moves";
import { CANONICAL } from "./canonical-meta";
import { ENGINE_SHORTCUTS } from "./engine-shortcuts";
import { indentRange } from "./list-indent";
import {
  endOfText, firstLine, foldedItems, hasNestedList, isItem, isList, itemAt, listFoldsKey, namedItems, sameFold,
  textOnly, type FoldMeta, type ListFold, type ListFolds,
} from "./list-fold-model";
import { joinItemBackward } from "./outline-keys";

export type ZoomState = {
  active: boolean;
  zoomed: number | null;
  decorations: DecorationSet;
};
type ZoomMeta = { zoomed: number | null };

export const listZoomKey = new PluginKey<ZoomState>("latticeListZoom");
const INACTIVE: ZoomState = { active: false, zoomed: null, decorations: DecorationSet.empty };

/** How long after the last change to the zoomed item's own text the host is told its new name. */
const NAME_AFTER = 500;

/** Whether the host asked for zoom in this editor. */
const listZoomActive = (state: EditorState): boolean => listZoomKey.getState(state)?.active === true;

/** The zoomed item's position, or null. */
export const zoomedPos = (state: EditorState): number | null => listZoomKey.getState(state)?.zoomed ?? null;

/** The span of the document the zoom shows, or null when it is not zoomed. */
export function zoomRange(state: EditorState): { from: number; to: number } | null {
  const pos = zoomedPos(state);
  const node = pos === null ? null : state.doc.nodeAt(pos);
  return pos === null || !node ? null : { from: pos, to: pos + node.nodeSize };
}

/** The positions of the items `pos` is in, outermost first, `pos` itself last. */
function chainOf(doc: PmNode, pos: number): number[] {
  const $inside = doc.resolve(pos + 1);
  const chain: number[] = [];
  for (let depth = 1; depth <= $inside.depth; depth += 1) {
    if (isItem($inside.node(depth))) chain.push($inside.before(depth));
  }
  return chain;
}

function buildDecorations(doc: PmNode, zoomed: number | null): DecorationSet {
  if (zoomed === null) return DecorationSet.empty;
  const decorations: Decoration[] = [];
  const visit = (parent: PmNode, start: number) => {
    parent.forEach((child, offset) => {
      const pos = start + offset;
      const end = pos + child.nodeSize;
      if (pos === zoomed) {
        decorations.push(Decoration.node(pos, end, { class: "lx-zoom-root" }));
        const first = child.firstChild;
        if (first?.isTextblock) decorations.push(Decoration.node(pos + 1, pos + 1 + first.nodeSize, { class: "lx-zoom-title" }));
      } else if (pos < zoomed && zoomed < end) {
        decorations.push(Decoration.node(pos, end, { class: "lx-zoom-path" }));
        visit(child, pos + 1);
      } else {
        decorations.push(Decoration.node(pos, end, { class: "lx-zoom-hidden" }));
      }
    });
  };
  visit(doc, 0);
  return DecorationSet.create(doc, decorations);
}

/** The zoomed item after an edit: itself, or the nearest of the items it was in that is left. */
function mapZoomed(zoomed: number, transaction: Transaction): number | null {
  const moved = (transaction.getMeta(listFoldsKey) as FoldMeta | undefined)?.moved;
  const chain = chainOf(transaction.before, zoomed);
  for (let index = chain.length - 1; index >= 0; index -= 1) {
    let pos = chain[index]!;
    if (moved && pos >= moved.from && pos < moved.to) {
      pos = moved.insertAt + (pos - moved.from);
    } else {
      const result = transaction.mapping.mapResult(pos, 1);
      if (result.deleted) continue;
      pos = result.pos;
    }
    if (isItem(transaction.doc.nodeAt(pos))) return pos;
  }
  return null;
}

/** Whether `doc` has any text at all: a document the host has not handed over yet has none, and its zoom waits for it. */
const hasText = (doc: PmNode) => doc.textContent.length > 0 || doc.childCount > 1;

/**
 * Zoom into the item at `pos` (null: out of the zoom). The caret goes to the end of the item's title when `caret`
 * is set or it would rest outside the zoom. An item folded, and those it is in, open.
 */
export function zoomTo(view: EditorView, pos: number | null, options: { caret?: boolean } = {}): boolean {
  const { state } = view;
  if (!listZoomActive(state)) return false;
  if (pos !== null && !isItem(state.doc.nodeAt(pos))) return false;
  const transaction = state.tr.setMeta(listZoomKey, { zoomed: pos } satisfies ZoomMeta).setMeta("addToHistory", false);
  if (pos !== null) {
    const node = state.doc.nodeAt(pos)!;
    const inside = state.selection.from > pos && state.selection.to < pos + node.nodeSize;
    if (options.caret || !inside) {
      const at = endOfText(state.doc, pos);
      if (at !== null) transaction.setSelection(TextSelection.create(state.doc, at));
    }
  }
  view.dispatch(transaction.scrollIntoView());
  return true;
}

/** ⌘]: into the item at the caret (a caret in the title of the zoom has nowhere further to go). */
function zoomIntoCaret(view: EditorView): boolean {
  const { state } = view;
  if (!listZoomActive(state)) return false;
  const own = itemAt(state);
  if (!own) return false;
  if (own.pos === zoomedPos(state)) return true;
  return zoomTo(view, own.pos);
}

/** ⌘[ while zoomed: out one level, to the item the zoom is in or the whole file. */
function zoomOut(view: EditorView): boolean {
  const { state } = view;
  const zoomed = zoomedPos(state);
  if (zoomed === null) return false;
  const chain = chainOf(state.doc, zoomed);
  return zoomTo(view, chain.length > 1 ? chain[chain.length - 2]! : null);
}

/** The zoomed item when the caret is in its title, where Enter and Backspace at its start are the title's own. */
function onTitle(state: EditorState): { pos: number; node: PmNode } | null {
  const zoomed = zoomedPos(state);
  if (zoomed === null || !state.selection.empty) return null;
  const node = state.doc.nodeAt(zoomed);
  const first = node?.firstChild;
  if (!node || !first?.isTextblock) return null;
  const { $from } = state.selection;
  return $from.parent === first && $from.before() === zoomed + 1 ? { pos: zoomed, node } : null;
}

/** The depth of the zoomed item, which holds the selection while zoomed; null when not zoomed. */
function zoomDepth(state: EditorState): number | null {
  const zoomed = zoomedPos(state);
  if (zoomed === null) return null;
  const { $from } = state.selection;
  for (let depth = $from.depth; depth > 0; depth -= 1) {
    if ($from.before(depth) === zoomed) return depth;
  }
  return null;
}

/**
 * Whether Tab (`outdent` false) or Shift-Tab would move items across the zoom's edge. Both act in the list
 * list-indent.ts's `indentRange` names, and Shift-Tab moves its items out to the list that holds their parent: from the
 * zoomed item's own list, they and the children after them would leave the zoom. Either key acting in a list the zoomed
 * item is in (a selection from its title) would move the zoomed item.
 */
function indentLeavesZoom(state: EditorState, outdent: boolean): boolean {
  const zoomed = zoomDepth(state);
  const list = zoomed === null ? null : indentRange(state)?.depth ?? null;
  if (zoomed === null || list === null) return false;
  return outdent ? list <= zoomed + 1 : list < zoomed;
}

/**
 * Whether ⌘⇧↑ (`direction` -1) or ⌘⇧↓ would move items across the zoom's edge: past either end of a nested list,
 * block-moves.ts steps them into the item beside the one that holds the list, which for the zoomed item's own children
 * is outside the zoom; and a selection from the title would move the zoomed item.
 */
function moveLeavesZoom(state: EditorState, direction: -1 | 1): boolean {
  const zoomed = zoomDepth(state);
  const group = zoomed === null ? null : selectedGroup(state);
  if (zoomed === null || !group || group.depth > zoomed + 1) return false;
  if (group.depth < zoomed + 1) return true;
  return direction < 0 ? group.first === 0 : group.last === group.parent.childCount - 1;
}

/**
 * Backspace at the start of a child of the zoomed item. The editor's own Backspace lifts the child a level out with
 * the children after it as its own, which takes them all out of the zoom (the page shows them gone and the caret goes
 * to the title), so the child joins the line above it instead, as an item with children does anywhere. A task item's
 * input rule still takes the Backspace right after it first, to give the typed text back.
 */
function joinAtZoomEdge(editor: Editor): boolean {
  const zoomed = zoomDepth(editor.state);
  if (zoomed === null) return false;
  const { $from } = editor.state.selection;
  const child = $from.depth === zoomed + 3 && $from.parentOffset === 0 && $from.index(zoomed + 2) === 0;
  if (!child || !isItem($from.node(zoomed + 2))) return false;
  return editor.commands.undoInputRule() || joinItemBackward(editor, () => true);
}

/** Enter at the end of the title: a first child, with a nested list made when the item has none. */
function enterInTitle(editor: Editor): boolean {
  const { state } = editor;
  const title = onTitle(state);
  if (!title) return false;
  if (state.selection.$from.parentOffset !== state.selection.$from.parent.content.size) return true;
  if (hasNestedList(title.node)) return false;
  const parent = state.doc.resolve(title.pos).parent;
  const listType = isList(parent) ? parent.type : state.schema.nodes.bulletList;
  const child = title.node.type.createAndFill();
  const list = child && listType?.createAndFill(null, child);
  if (!list) return true;
  const at = title.pos + title.node.nodeSize - 1;
  const transaction = state.tr.insert(at, list);
  transaction.setSelection(TextSelection.create(transaction.doc, at + 3));
  editor.view.dispatch(transaction.scrollIntoView());
  return true;
}

/**
 * A press on the empty page below the zoomed item's last child: the caret goes into that child when it is empty
 * (the last one drawn, folded children's hidden ones left out), else a new empty child ends the item's list, and an
 * item with no children gets its first. One transaction, so one undo takes the new child away.
 */
function appendChild(view: EditorView): boolean {
  const { state } = view;
  const zoomed = zoomedPos(state);
  const node = zoomed === null ? null : state.doc.nodeAt(zoomed);
  if (zoomed === null || !node || !node.firstChild?.isTextblock) return false;
  const list = node.lastChild;
  if (!list || !isList(list) || list.childCount === 0) {
    const parent = state.doc.resolve(zoomed).parent;
    const listType = isList(parent) ? parent.type : state.schema.nodes.bulletList;
    const child = node.type.createAndFill();
    const created = child && listType?.createAndFill(null, child);
    if (!created) return false;
    const at = zoomed + node.nodeSize - 1;
    const transaction = state.tr.insert(at, created);
    transaction.setSelection(TextSelection.create(transaction.doc, at + 3));
    view.dispatch(transaction.scrollIntoView());
    return true;
  }
  const folded = foldedItems(state);
  // The last item drawn: the last child, then the last of its own children while it is open.
  let last = zoomed + node.nodeSize - 2 - list.lastChild!.nodeSize;
  for (;;) {
    const item = state.doc.nodeAt(last)!;
    const nested = item.lastChild;
    if (folded.includes(last) || !nested || !isList(nested) || nested.childCount === 0) break;
    last = last + item.nodeSize - 1 - nested.lastChild!.nodeSize - 1;
  }
  const lastItem = state.doc.nodeAt(last)!;
  if (lastItem.childCount === 1 && lastItem.firstChild!.isTextblock && lastItem.textContent === "") {
    view.dispatch(state.tr.setSelection(TextSelection.create(state.doc, last + 2)).scrollIntoView());
    return true;
  }
  const child = list.lastChild!.type.createAndFill();
  if (!child) return false;
  const at = zoomed + node.nodeSize - 2;
  const transaction = state.tr.insert(at, child);
  transaction.setSelection(TextSelection.create(transaction.doc, at + 2));
  view.dispatch(transaction.scrollIntoView());
  return true;
}

function setFrameAttribute(view: EditorView, name: string, on: boolean) {
  view.dom.closest<HTMLElement>(".lx-md-editor")?.toggleAttribute(name, on);
}

/** The breadcrumbs above the zoomed item: the file, the items it is in, and the item. */
function drawCrumbs(view: EditorView, nav: HTMLElement, host: ListFolds | undefined, last: { key: string }) {
  const zoomed = zoomedPos(view.state);
  if (zoomed === null) {
    nav.hidden = true;
    last.key = "";
    return;
  }
  const frame = view.dom.closest<HTMLElement>(".lx-md-editor");
  if (!nav.isConnected && frame) {
    let anchor: HTMLElement = view.dom;
    while (anchor.parentElement && anchor.parentElement !== frame) anchor = anchor.parentElement;
    frame.insertBefore(nav, anchor.parentElement === frame ? anchor : frame.firstChild);
  }
  const chain = chainOf(view.state.doc, zoomed);
  const labels = chain.map((pos) => firstLine(view.state.doc.nodeAt(pos)!) || t`Untitled item`);
  const name = host?.fileName ?? t`File`;
  const key = JSON.stringify([name, labels, chain]);
  nav.hidden = false;
  if (key === last.key) return;
  last.key = key;
  const ownerDocument = nav.ownerDocument;
  const part = (label: string, step: (() => void) | null) => {
    const element = ownerDocument.createElement(step ? "button" : "span");
    element.className = "lx-md-zoom-crumb";
    element.textContent = label;
    element.title = label;
    if (step) {
      (element as HTMLButtonElement).type = "button";
      element.addEventListener("mousedown", (event) => event.preventDefault());
      element.addEventListener("click", () => {
        step();
        view.focus();
      });
    } else {
      element.setAttribute("aria-current", "location");
    }
    return element;
  };
  const separator = () => {
    const element = ownerDocument.createElement("span");
    element.className = "lx-md-zoom-separator";
    element.setAttribute("aria-hidden", "true");
    element.textContent = "›";
    return element;
  };
  const parts: HTMLElement[] = [part(name, () => zoomTo(view, null))];
  labels.forEach((label, index) => {
    parts.push(separator(), part(label, index === labels.length - 1 ? null : () => zoomTo(view, chain[index]!)));
  });
  nav.replaceChildren(...parts);
}

export const ListZoomExtension = Extension.create<{ source: () => ListFolds | undefined }>({
  name: "latticeListZoom",
  // Above the folds' keys (Enter and Backspace, 950): the zoom's title takes its own first.
  priority: 960,
  addOptions: () => ({ source: () => undefined }),
  addKeyboardShortcuts() {
    const live = () => !!this.options.source()?.onZoom;
    const guarded = (run: (editor: Editor) => boolean) => ({ editor }: { editor: Editor }) =>
      live() && editor.isEditable && !editor.view.composing && run(editor);
    // The keys that would move the zoomed item, or carry items out of it, are the zoom's own and do nothing.
    return {
      [ENGINE_SHORTCUTS.zoomIn.keys[0]]: ({ editor }) => live() && zoomIntoCaret(editor.view),
      [ENGINE_SHORTCUTS.zoomOut.keys[0]]: ({ editor }) => live() && zoomOut(editor.view),
      Enter: guarded((editor) => !editor.view.dom.hasAttribute("aria-controls") && enterInTitle(editor)),
      // Backspace at the start of the title would join it to the hidden item before it.
      Backspace: guarded((editor) => (!!onTitle(editor.state) && editor.state.selection.$from.parentOffset === 0) || joinAtZoomEdge(editor)),
      Tab: guarded((editor) => indentLeavesZoom(editor.state, false)),
      "Shift-Tab": guarded((editor) => indentLeavesZoom(editor.state, true)),
      "Mod-Shift-ArrowUp": guarded((editor) => moveLeavesZoom(editor.state, -1)),
      "Mod-Shift-ArrowDown": guarded((editor) => moveLeavesZoom(editor.state, 1)),
    };
  },
  addProseMirrorPlugins() {
    const { source } = this.options;
    // The zoom the host last had from this editor or took from it: a different one is the host's own (another file).
    let taken: ListFold | null | undefined;
    const told = new WeakMap<EditorView, ListFold | null>();
    const signatureAt = (doc: PmNode, pos: number | null) =>
      pos === null ? null : namedItems(doc).find((item) => item.pos === pos)?.signature ?? null;
    const find = (doc: PmNode, wanted: ListFold | null) =>
      wanted ? namedItems(doc).find((item) => sameFold(item.signature, wanted))?.pos ?? null : null;
    return [new Plugin<ZoomState>({
      key: listZoomKey,
      state: {
        init: (_config, state) => {
          const host = source();
          if (!host?.onZoom) return INACTIVE;
          const wanted = host.zoom ?? null;
          const zoomed = find(state.doc, wanted);
          taken = hasText(state.doc) ? wanted : undefined;
          return { active: true, zoomed, decorations: buildDecorations(state.doc, zoomed) };
        },
        apply: (transaction, value, previous, state) => {
          const host = source();
          if (!host?.onZoom) return INACTIVE;
          const meta = transaction.getMeta(listZoomKey) as ZoomMeta | undefined;
          let { zoomed } = value;
          let rebuild = !value.active || meta !== undefined;
          if (!value.active || transaction.getMeta(CANONICAL)) {
            // A document the host handed over: the zoom it sent when that is new (another file), else the one this text had.
            const wanted = value.active && taken === (host.zoom ?? null) ? signatureAt(previous.doc, value.zoomed) : host.zoom ?? null;
            zoomed = find(state.doc, wanted);
            if (hasText(state.doc)) taken = host.zoom ?? null;
            rebuild = true;
          } else if (transaction.docChanged && zoomed !== null) {
            const mapped = mapZoomed(zoomed, transaction);
            if (!textOnly(transaction) || mapped !== zoomed) rebuild = true;
            zoomed = mapped;
          }
          if (meta) zoomed = meta.zoomed;
          if (!rebuild) {
            return transaction.docChanged ? { ...value, decorations: value.decorations.map(transaction.mapping, transaction.doc) } : value;
          }
          return { active: true, zoomed, decorations: buildDecorations(state.doc, zoomed) };
        },
      },
      appendTransaction(transactions, _before, state) {
        const current = listZoomKey.getState(state);
        const zoomed = current?.zoomed ?? null;
        if (!current?.active || zoomed === null) return null;
        const node = state.doc.nodeAt(zoomed);
        if (!node) return null;
        const { selection } = state;
        const outside = selection.from < zoomed || selection.to > zoomed + node.nodeSize;
        const chain = chainOf(state.doc, zoomed);
        const folded = foldedItems(state);
        const closed = folded.some((pos) => chain.includes(pos));
        if (!outside && !closed) return null;
        const transaction = state.tr.setMeta("addToHistory", false);
        if (closed) transaction.setMeta(listFoldsKey, { folded: folded.filter((pos) => !chain.includes(pos)) } satisfies FoldMeta);
        if (outside) {
          // A jump to somewhere hidden (find, a link, an arrow key) leaves the zoom; a document change or a first
          // draw only brings the caret back into the title.
          const jumped = transactions.some((tr) => tr.selectionSet && !tr.docChanged && !tr.getMeta(CANONICAL) && tr.getMeta(listZoomKey) === undefined);
          const at = endOfText(state.doc, zoomed);
          if (jumped) transaction.setMeta(listZoomKey, { zoomed: null } satisfies ZoomMeta);
          else if (at !== null) transaction.setSelection(TextSelection.create(state.doc, at));
        }
        return transaction;
      },
      props: {
        decorations: (state) => listZoomKey.getState(state)?.decorations,
        handleDOMEvents: {
          // The page's empty space under the zoomed item is the surface itself; a press there is a press "below the last child".
          mousedown: (view, event) => {
            const root = view.dom.querySelector<HTMLElement>(":scope .lx-zoom-root");
            if (!source()?.onZoom || !view.editable || event.button !== 0 || event.target !== view.dom || !root) return false;
            if (event.clientY < root.getBoundingClientRect().bottom) return false;
            event.preventDefault();
            view.focus();
            return appendChild(view);
          },
        },
      },
      view: (view) => {
        const nav = view.dom.ownerDocument.createElement("nav");
        nav.className = "lx-md-zoom-crumbs";
        nav.hidden = true;
        nav.setAttribute("aria-label", t`Zoom path`);
        const crumbs = { key: "" };
        let timer: ReturnType<typeof setTimeout> | undefined;
        const tell = (current: EditorView) => {
          const host = source();
          if (!host?.onZoom || current.isDestroyed) return;
          const signature = signatureAt(current.state.doc, zoomedPos(current.state));
          if (sameFold(signature, told.has(current) ? told.get(current) : host.zoom ?? null)) return;
          told.set(current, signature);
          taken = signature;
          host.onZoom(signature);
        };
        const refresh = (current: EditorView, before: EditorState | null) => {
          const host = source();
          setFrameAttribute(current, "data-list-zoom", !!host?.onZoom);
          const now = listZoomKey.getState(current.state);
          const was = before ? listZoomKey.getState(before) : null;
          setFrameAttribute(current, "data-list-zoomed", now?.zoomed != null);
          drawCrumbs(current, nav, host, crumbs);
          if (!host?.onZoom || !now?.active || now === was) return;
          if (now.zoomed !== (was?.zoomed ?? null)) {
            // The zoom moved: entered, left, or carried by an edit above it. The host hears it by name, so an
            // item that only moved tells it the same name again, which it ignores.
            clearTimeout(timer);
            tell(current);
          } else if (now.zoomed !== null && current.state.doc !== before?.doc) {
            clearTimeout(timer);
            const tellWhenSettled = () => {
              // The host re-renders the page on a new name, which would cut an open composition in two.
              if (current.composing) timer = setTimeout(tellWhenSettled, NAME_AFTER);
              else tell(current);
            };
            timer = setTimeout(tellWhenSettled, NAME_AFTER);
          }
        };
        refresh(view, null);
        return {
          update: (updated, before) => refresh(updated, before),
          destroy: () => {
            if (timer !== undefined) {
              clearTimeout(timer);
              tell(view);
            }
            nav.remove();
            setFrameAttribute(view, "data-list-zoom", false);
            setFrameAttribute(view, "data-list-zoomed", false);
          },
        };
      },
    })];
  },
});
