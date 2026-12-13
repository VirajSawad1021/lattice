/**
 * Selecting blocks with a box, as Notion does: a press in the page's empty
 * space (the margins either side of the text column, above the first block or
 * below the last, out to the pane's edges, the pane under a short page
 * included) followed by a drag draws a box, and the blocks and list items it
 * touches become one selection (block-selection.ts), drawn as the box moves
 * and set when it is let go. Near the top or bottom of the pane the page
 * scrolls under the box. Escape drops the box and selects nothing.
 *
 * The box selects whole siblings: where it touches blocks at different depths
 * (an item and a child of the item after it, a paragraph and the list below
 * it), the selection is the shortest run of siblings holding all of them. An
 * item is touched by its own lines, not by its nested lists, so a box over
 * two children selects those two and not their parent.
 *
 * Pressed and let go without a drag, the press puts the caret on the nearest
 * line, as the page did before a press there began a box. Zoomed into a list
 * item (list-zoom.ts), a click below its last child starts a new child
 * instead, so that press changes nothing until it is let go without a drag. A
 * press between two blocks inside the text column is still the text's, and so
 * are a press with a modifier key and a double click. A bullet's press
 * (list-folds.ts) comes first.
 *
 * Clean implementation for Lattice; spec: docs/visual-editor-spec.md.
 */
import { Extension } from "@tiptap/core";
import type { Node as PmNode } from "@tiptap/pm/model";
import { Plugin, Selection } from "@tiptap/pm/state";
import type { EditorView } from "@tiptap/pm/view";
import { blockMarqueeKey, selectBlocks, type MarqueeState } from "../block-selection";
import type { Box } from "../drawn-selection";
import { isList } from "../list-fold-model";
import { appendZoomChild, belowZoomedItem, zoomedPos } from "../list-zoom";
import { scrollerOf } from "../viewport-anchor";

/** A press that moves less than this is a click (as a grip's, item-drag.ts). */
const DRAG_THRESHOLD = 4;
/** How near the pane's top or bottom edge the pointer scrolls the page, in px. */
const SCROLL_EDGE = 48;
/** The fastest the page scrolls under the box, at the very edge, in px a frame. */
const SCROLL_STEP = 18;

const IDLE: MarqueeState = { active: false, planned: null };

/** The box being dragged on each editor: how to end it. */
const drags = new WeakMap<EditorView, { stop: (commit: boolean) => void }>();

/** Whether a box is being dragged on this editor (the block controls stay hidden meanwhile). */
export function isMarqueeSelecting(view: EditorView): boolean {
  return blockMarqueeKey.getState(view.state)?.active ?? false;
}

const overlaps = (a: Box, b: Box) => a.left < b.right && a.right > b.left && a.top < b.bottom && a.bottom > b.top;

function boxOf(element: Element): Box {
  const { left, right, top, bottom } = element.getBoundingClientRect();
  return { left, right, top, bottom };
}

/** Drawn: not hidden by a fold or a zoom, and not a placeholder of the block window (block-window.ts). */
const shown = (box: Box) => box.bottom > box.top;

/**
 * The lines an item owns: its box down to its first nested list, reaching
 * over the bullet or number its list's padding holds (as its selected box
 * does, drawn-selection.ts).
 */
function ownRow(view: EditorView, item: PmNode, pos: number, element: HTMLElement): Box {
  const row = boxOf(element);
  item.forEach((child, offset) => {
    if (!isList(child)) return;
    const nested = view.nodeDOM(pos + 1 + offset);
    if (!(nested instanceof HTMLElement)) return;
    const box = boxOf(nested);
    if (shown(box)) row.bottom = Math.min(row.bottom, box.top);
  });
  const list = element.parentElement;
  if (list) {
    const style = getComputedStyle(list);
    if (style.direction === "rtl") row.right += parseFloat(style.paddingRight) || 0;
    else row.left -= parseFloat(style.paddingLeft) || 0;
  }
  return row;
}

type Hit = { pos: number; node: PmNode };

/** The items of the list at `pos` the box touches, and theirs, in document order. */
function itemsIn(view: EditorView, list: PmNode, pos: number, box: Box, hits: Hit[]): void {
  let itemPos = pos + 1;
  for (let index = 0; index < list.childCount; index += 1) {
    const item = list.child(index);
    const at = itemPos;
    itemPos += item.nodeSize;
    const element = view.nodeDOM(at);
    if (!(element instanceof HTMLElement)) continue;
    const whole = boxOf(element);
    if (!shown(whole) || whole.bottom <= box.top) continue;
    if (whole.top >= box.bottom) break;
    if (overlaps(ownRow(view, item, at, element), box)) hits.push({ pos: at, node: item });
    nestedIn(view, item, at, box, hits);
  }
}

/** The lists inside the item at `pos`, searched for touched items. */
function nestedIn(view: EditorView, item: PmNode, pos: number, box: Box, hits: Hit[]): void {
  item.forEach((child, offset) => {
    if (isList(child)) itemsIn(view, child, pos + 1 + offset, box, hits);
  });
}

/**
 * What a box over `box` (client pixels) selects: the shortest run of siblings
 * holding every top-level block and list item it touches, or null when it
 * touches none. Zoomed into an item (list-zoom.ts), only what the page draws
 * under its title counts.
 */
function blocksInBox(view: EditorView, box: Box): Selection | null {
  const { doc } = view.state;
  const hits: Hit[] = [];
  const zoomed = zoomedPos(view.state);
  const item = zoomed === null ? null : doc.nodeAt(zoomed);
  if (zoomed !== null && item) {
    nestedIn(view, item, zoomed, box, hits);
  } else {
    let pos = 0;
    for (let index = 0; index < doc.childCount; index += 1) {
      const node = doc.child(index);
      const at = pos;
      pos += node.nodeSize;
      const element = view.nodeDOM(at);
      if (!(element instanceof HTMLElement)) continue;
      const rect = boxOf(element);
      if (!shown(rect) || rect.bottom <= box.top) continue;
      if (rect.top >= box.bottom) break;
      // A list the block window has not drawn is only its placeholder, and is touched whole.
      if (isList(node) && !element.closest("[data-lx-virtual]")) itemsIn(view, node, at, box, hits);
      else if (overlaps(rect, box)) hits.push({ pos: at, node });
    }
  }
  const first = hits[0];
  const last = hits[hits.length - 1];
  if (!first || !last) return null;
  const range = doc.resolve(first.pos).blockRange(doc.resolve(last.pos + last.node.nodeSize));
  return range ? selectBlocks(doc, range.start, range.end) : null;
}

/**
 * Where the text is: the surface between its inline paddings, from the top
 * of its first drawn block to the bottom of its last. Null for a surface
 * with nothing drawn.
 */
function textColumn(view: EditorView): Box | null {
  const surface = view.dom;
  const children = surface.children;
  let first: Box | null = null;
  for (let index = 0; index < children.length && !first; index += 1) {
    const box = boxOf(children[index]!);
    if (shown(box)) first = box;
  }
  let last: Box | null = null;
  for (let index = children.length - 1; index >= 0 && !last; index -= 1) {
    const box = boxOf(children[index]!);
    if (shown(box)) last = box;
  }
  if (!first || !last) return null;
  const rect = boxOf(surface);
  const style = getComputedStyle(surface);
  return {
    left: rect.left + (parseFloat(style.paddingLeft) || 0),
    right: rect.right - (parseFloat(style.paddingRight) || 0),
    top: first.top,
    bottom: last.bottom,
  };
}

/** Whether a press on `element` lands on its border or its own scrollbar, which are not the page's. */
function onFrameOf(element: Element, event: MouseEvent): boolean {
  const rect = element.getBoundingClientRect();
  const x = event.clientX - rect.left - element.clientLeft;
  const y = event.clientY - rect.top - element.clientTop;
  return x < 0 || y < 0 || x >= element.clientWidth || y >= element.clientHeight;
}

/** Whether a press begins a box: a plain left press on the empty space around the text, in an editable surface. */
function pressesEmptySpace(view: EditorView, event: MouseEvent, column: Box | null): column is Box {
  if (!view.editable || !column || event.button !== 0 || event.detail > 1) return false;
  if (event.shiftKey || event.metaKey || event.ctrlKey || event.altKey) return false;
  const target = event.target;
  // An element holding the surface is pressed only where nothing it holds is: the editor's frame, the pane's
  // content and the scroller itself, which is all there is under a page shorter than the pane.
  if (target instanceof Element && target !== view.dom && target.contains(view.dom)) return !onFrameOf(target, event);
  if (target !== view.dom) return false;
  const { clientX: x, clientY: y } = event;
  return x < column.left || x > column.right || y < column.top || y > column.bottom;
}

/** The caret a click at (`x`, `y`) puts on the nearest line of text, held inside the text column. */
function caretNear(view: EditorView, column: Box, x: number, y: number): Selection {
  const { doc } = view.state;
  const left = Math.min(Math.max(x, column.left + 1), column.right - 1);
  const top = Math.min(Math.max(y, column.top + 1), column.bottom - 1);
  const found = view.posAtCoords({ left, top });
  if (!found) return Selection.atEnd(doc);
  const $at = doc.resolve(found.pos);
  return Selection.findFrom($at, 1, true) ?? Selection.findFrom($at, -1, true) ?? Selection.near($at);
}

/**
 * A press on the empty space: a drag from it draws the box. The caret goes to the nearest line at once, but below
 * a zoomed item's last child only a click, let go without a drag, starts a new child there, so a drag adds none.
 */
function pressEmptySpace(view: EditorView, event: MouseEvent): boolean {
  if (drags.has(view)) return false;
  const column = textColumn(view);
  if (!pressesEmptySpace(view, event, column)) return false;
  event.preventDefault();
  if (belowZoomedItem(view, event.clientY)) {
    view.focus();
    follow(view, event, () => appendZoomChild(view));
    return true;
  }
  const caret = caretNear(view, column, event.clientX, event.clientY);
  if (!caret.eq(view.state.selection)) view.dispatch(view.state.tr.setSelection(caret));
  view.focus();
  follow(view, event);
  return true;
}

/**
 * Follow the pointer from the press until it is let go, drawing the box and what it selects; `click` runs when it is
 * let go without a drag.
 */
function follow(view: EditorView, press: MouseEvent, click?: () => void): void {
  const host = view.dom.parentElement;
  if (!host) return;
  const frame = view.dom.closest<HTMLElement>(".lx-md-editor");
  const scroller = scrollerOf(view.dom);
  // The box's corner, in the coordinates of the page under it: it stays on the block it was pressed beside
  // while the page scrolls.
  const origin = host.getBoundingClientRect();
  const corner = { x: press.clientX - origin.left, y: press.clientY - origin.top };
  let pointer = { x: press.clientX, y: press.clientY };
  let box: HTMLElement | null = null;
  let planned: Selection | null = null;
  let scrolling: number | null = null;

  const draw = () => {
    if (!box || view.isDestroyed) return;
    const page = host.getBoundingClientRect();
    // The free corner stays where a press can begin a box: on the page, and in the pane under a page shorter than it.
    const pane = scroller?.getBoundingClientRect() ?? page;
    const x = Math.min(Math.max(pointer.x, Math.min(page.left, pane.left)), Math.max(page.right, pane.right)) - page.left;
    const y = Math.min(Math.max(pointer.y, Math.min(page.top, pane.top)), Math.max(page.bottom, pane.bottom)) - page.top;
    const left = Math.min(corner.x, x);
    const top = Math.min(corner.y, y);
    const width = Math.abs(x - corner.x);
    const height = Math.abs(y - corner.y);
    box.style.transform = `translate(${left}px, ${top}px)`;
    box.style.width = `${width}px`;
    box.style.height = `${height}px`;
    const next = blocksInBox(view, { left: page.left + left, top: page.top + top, right: page.left + left + width, bottom: page.top + top + height });
    if (next === planned || (next && planned && next.eq(planned))) return;
    planned = next;
    view.dispatch(view.state.tr.setMeta(blockMarqueeKey, { active: true, planned } satisfies MarqueeState).setMeta("addToHistory", false));
  };

  /** How far the page scrolls this frame: towards the edge the pointer is near, faster the nearer it is. */
  const scrollStep = () => {
    if (!scroller) return 0;
    const pane = scroller.getBoundingClientRect();
    const above = pane.top + SCROLL_EDGE - pointer.y;
    const below = pointer.y - (pane.bottom - SCROLL_EDGE);
    if (above > 0) return -Math.ceil(SCROLL_STEP * Math.min(1, above / SCROLL_EDGE));
    if (below > 0) return Math.ceil(SCROLL_STEP * Math.min(1, below / SCROLL_EDGE));
    return 0;
  };
  const scrollFrame = () => {
    scrolling = null;
    const step = scrollStep();
    if (!step || !scroller || !box) return;
    const before = scroller.scrollTop;
    scroller.scrollTop += step;
    if (scroller.scrollTop === before) return;
    draw();
    scrolling = requestAnimationFrame(scrollFrame);
  };

  const move = (event: PointerEvent) => {
    pointer = { x: event.clientX, y: event.clientY };
    if (!box) {
      if (Math.hypot(event.clientX - press.clientX, event.clientY - press.clientY) < DRAG_THRESHOLD) return;
      box = document.createElement("div");
      box.className = "lx-md-marquee";
      box.setAttribute("aria-hidden", "true");
      host.append(box);
      frame?.setAttribute("data-lx-marquee", "");
      view.dispatch(view.state.tr.setMeta(blockMarqueeKey, { active: true, planned: null } satisfies MarqueeState).setMeta("addToHistory", false));
    }
    draw();
    if (scrolling === null && scrollStep()) scrolling = requestAnimationFrame(scrollFrame);
  };
  // The writer's own scrolling (a wheel) moves the page under a box held still.
  const scrolled = () => draw();

  const stop = (commit: boolean) => {
    window.removeEventListener("pointermove", move);
    window.removeEventListener("pointerup", release);
    window.removeEventListener("pointercancel", cancel);
    window.removeEventListener("keydown", escape, true);
    window.removeEventListener("blur", cancel);
    scroller?.removeEventListener("scroll", scrolled);
    if (scrolling !== null) cancelAnimationFrame(scrolling);
    drags.delete(view);
    // A click: the caret its press put down stays, or the click's own action runs.
    if (!box) {
      if (commit && click && !view.isDestroyed) click();
      return;
    }
    box.remove();
    frame?.removeAttribute("data-lx-marquee");
    if (view.isDestroyed) return;
    // The planned selection as the plugin kept it, carried through any change a co-author made meanwhile.
    const chosen = commit ? blockMarqueeKey.getState(view.state)?.planned ?? null : null;
    const transaction = view.state.tr.setMeta(blockMarqueeKey, IDLE).setMeta("addToHistory", false);
    if (chosen) transaction.setSelection(chosen);
    view.dispatch(transaction);
    view.focus();
  };
  const release = () => stop(true);
  const cancel = () => stop(false);
  const escape = (event: KeyboardEvent) => {
    if (event.key !== "Escape") return;
    event.preventDefault();
    event.stopPropagation();
    cancel();
  };

  window.addEventListener("pointermove", move);
  window.addEventListener("pointerup", release);
  window.addEventListener("pointercancel", cancel);
  window.addEventListener("keydown", escape, true);
  window.addEventListener("blur", cancel);
  scroller?.addEventListener("scroll", scrolled, { passive: true });
  drags.set(view, { stop });
}

export const BlockMarquee = Extension.create({
  name: "latticeBlockMarquee",
  // Below the default, so the presses other plugins take (a bullet's in list-folds.ts, a table column's edge) are
  // theirs first.
  priority: 50,
  addProseMirrorPlugins() {
    return [new Plugin<MarqueeState>({
      key: blockMarqueeKey,
      state: {
        init: () => IDLE,
        apply: (transaction, value) => {
          const meta = transaction.getMeta(blockMarqueeKey) as MarqueeState | undefined;
          if (meta) return meta;
          if (!value.planned || !transaction.docChanged) return value;
          return { active: value.active, planned: value.planned.map(transaction.doc, transaction.mapping) };
        },
      },
      props: {
        handleDOMEvents: {
          mousedown: (view, event) => pressEmptySpace(view, event),
        },
      },
      view: (view) => {
        // The space around the surface (the elements holding it, out to the pane under a short page) is outside
        // ProseMirror's own events, so the pane's scroller hears it.
        const pane = scrollerOf(view.dom) ?? view.dom.closest<HTMLElement>(".lx-md-editor");
        const around = (event: MouseEvent) => {
          if (event.target instanceof Node && !view.dom.contains(event.target)) pressEmptySpace(view, event);
        };
        pane?.addEventListener("mousedown", around);
        return {
          destroy: () => {
            pane?.removeEventListener("mousedown", around);
            drags.get(view)?.stop(false);
          },
        };
      },
    })];
  },
});
