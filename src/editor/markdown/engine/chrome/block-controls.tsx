/**
 * Block controls (spec R-CHR-5, R-FMT-15, R-FMT-16): hovering a block shows
 * "Add block below" and a "Select block" grip in the left gutter; hovering a
 * list item shows its own grip. The grip selects its block on click and moves
 * it by pointer drag, with a ghost that keeps the block's type metrics and a
 * drop line between siblings (a list item drops only within its list). Add
 * below inserts a paragraph holding `/`, so the slash menu opens there.
 * Mod-Shift-↑/↓ move the block around the caret.
 *
 * The pointer drag is ProseMirror transactions, not native drag and drop, so
 * it behaves the same in WebKit.
 *
 * Clean implementation for Lattice; spec: docs/visual-editor-spec.md.
 */
/* eslint-disable react-refresh/only-export-components -- the keymap belongs with the controls */
import { useEffect, useRef, useState, type PointerEvent as ReactPointerEvent } from "react";
import { useLingui } from "@lingui/react/macro";
import { Extension, type Editor } from "@tiptap/core";
import { NodeSelection, Selection, TextSelection } from "@tiptap/pm/state";
import { Focus, GripVertical, Plus } from "lucide-react";
import { moveBlockDown, moveBlockUp } from "../block-moves";
import { ENGINE_SHORTCUTS } from "../engine-shortcuts";
import { listFoldsActive } from "../list-folds";
import { zoomTo, zoomedPos } from "../list-zoom";
import { drawsMarker } from "../task-markers";
import type { ChromeHost } from "./chrome-host";
import { isMarqueeSelecting } from "./block-marquee";
import { beginItemDrag, isItemDragging } from "./item-drag";

export const BlockMoveKeymap = Extension.create({
  name: "latticeBlockMoves",
  addKeyboardShortcuts: () => ({
    [ENGINE_SHORTCUTS.moveBlock.keys[0]]: ({ editor }) => moveBlockUp(editor.state, editor.view.dispatch, listFoldsActive(editor.state)),
    [ENGINE_SHORTCUTS.moveBlock.keys[1]]: ({ editor }) => moveBlockDown(editor.state, editor.view.dispatch, listFoldsActive(editor.state)),
  }),
});

/** The list item under the pointer: where its focus icon goes, and (for a task item) its own grip. */
type Row = { element: HTMLElement; position: number; kind: "bullet" | "ordered" | "task" };

/**
 * A block the controls act on: its DOM, its position, and what kind it is. A list is the target wherever the
 * pointer is over it, and `row` is the item at the pointer's height; only a zoomed page (list-zoom.ts), where the
 * list around the zoom is not drawn, targets the item alone (`kind` "item").
 */
type Target = { element: HTMLElement; position: number; kind: "block" | "item" | "list"; listKind?: string; row?: Row };

/** How the host keeps its view still around a change: the block to hold in place, where it was, and one to reveal. */
type ViewportLock = (anchor: HTMLElement | null, anchorTop: number | null, reveal: HTMLElement | null) => void;

/**
 * Insert a paragraph holding `/` after the block at `position`, caret after
 * the slash. The block acted on stays where it is on screen and the new line
 * is brought into view: by the host when it can hold its view (`lock`), else
 * here.
 */
function addBlockBelow(editor: Editor, position: number, lock?: ViewportLock) {
  const node = editor.state.doc.nodeAt(position);
  if (!node) return;
  const anchor = editor.view.nodeDOM(position) as HTMLElement | null;
  const anchorTop = anchor?.getBoundingClientRect().top ?? null;
  // Below a list item, the new line starts after its list.
  const $at = editor.state.doc.resolve(position);
  const after = $at.depth > 0 && editor.state.doc.nodeAt($at.before($at.depth)) ? $at.after(1) : position + node.nodeSize;
  const paragraph = editor.schema.nodes.paragraph!.create(null, editor.schema.text("/"));
  const transaction = editor.state.tr.insert(after, paragraph);
  transaction.setSelection(TextSelection.create(transaction.doc, after + 2));
  editor.view.dispatch(transaction);
  editor.view.focus();
  if (lock) lock(anchor, anchorTop, editor.view.nodeDOM(after) as HTMLElement | null);
  else revealBelow(editor, after + 2);
}

/** Bring a caret below the fold into view with some room to spare, without jumping otherwise. */
function revealBelow(editor: Editor, position: number) {
  const scroller = editor.view.dom.closest(".markdown-preview-content, .editor-doc-scroll") as HTMLElement | null;
  if (!scroller) return;
  const caret = editor.view.coordsAtPos(position);
  const bounds = scroller.getBoundingClientRect();
  const room = 40;
  if (caret.bottom + room > bounds.bottom) scroller.scrollTop += caret.bottom + room - bounds.bottom;
}

/** The top-level child of the surface under vertical position `y`, found by bisection. */
function topLevelAt(surface: HTMLElement, y: number): HTMLElement | null {
  // Zoomed into a list item (list-zoom.ts): the blocks around it are not drawn and its own list is dissolved,
  // so no top-level box can be found by position; the one list holding the item is the target.
  const zoomed = surface.querySelector<HTMLElement>(":scope > .lx-zoom-path");
  if (zoomed) return zoomed;
  const children = surface.children;
  let low = 0;
  let high = children.length - 1;
  while (low <= high) {
    const middle = (low + high) >> 1;
    const rect = (children[middle] as HTMLElement).getBoundingClientRect();
    if (y < rect.top) high = middle - 1;
    else if (y >= rect.bottom) low = middle + 1;
    else return children[middle] as HTMLElement;
  }
  // Between blocks: the nearer one. A rule is 1px tall and sits in 2em of
  // margin, so "the one just above" never reached it from below its line.
  const above = children[Math.max(0, Math.min(high, children.length - 1))] as HTMLElement | undefined;
  const below = children[low] as HTMLElement | undefined;
  if (!above || !below || above === below) return above ?? below ?? null;
  return below.getBoundingClientRect().top - y < y - above.getBoundingClientRect().bottom ? below : above;
}

/** A task item that draws its list's bullet or number (task-markers.ts) is a row of that list's kind; one with only its box is a task row. */
const rowKind = (item: HTMLElement): Row["kind"] =>
  item.getAttribute("data-type") === "taskItem" && !drawsMarker(item) ? "task" : item.parentElement?.tagName === "OL" ? "ordered" : "bullet";

/**
 * The heights an item owns: its box down to its first drawn nested list (a list item holds it directly, a task item in
 * its content box), as a box selection counts an item (block-marquee.ts). A folded list is not drawn and ends nothing.
 */
function ownLines(item: HTMLElement): { top: number; bottom: number } {
  const { top, bottom } = item.getBoundingClientRect();
  let end = bottom;
  for (const nested of item.querySelectorAll<HTMLElement>(":scope > ul, :scope > ol, :scope > div > ul, :scope > div > ol")) {
    const box = nested.getBoundingClientRect();
    if (box.bottom > box.top) end = Math.min(end, box.top);
  }
  return { top, bottom: Math.max(top, end) };
}

/**
 * The innermost item whose own lines hold height `y`, else the item whose own lines are nearest to it. The margin
 * between two rows belongs to one of them, and so does the margin between two children of one item: were it the
 * parent's, whose box holds it, the pointer going down a nested list would bring the parent's focus icon back at
 * every margin it crossed.
 */
function rowAt(list: HTMLElement, y: number): HTMLElement | null {
  let inside: HTMLElement | null = null;
  let nearest: HTMLElement | null = null;
  let distance = Infinity;
  for (const item of list.querySelectorAll<HTMLElement>(":scope li")) {
    const rect = ownLines(item);
    if (y >= rect.top && y < rect.bottom) inside = item;
    const away = y < rect.top ? rect.top - y : Math.max(0, y - rect.bottom);
    if (away <= distance) {
      distance = away;
      nearest = item;
    }
  }
  return inside ?? nearest;
}

function targetAt(editor: Editor, y: number): Target | null {
  const surface = editor.view.dom;
  const block = topLevelAt(surface, y);
  if (!block) return null;
  const resolved = resolveTopLevel(editor, editor.view.posAtDOM(block, 0));
  if (resolved == null) return null;
  if (!block.matches("ul, ol")) return { element: block, position: resolved, kind: "block" };
  const item = rowAt(block, y);
  const row: Row | undefined = item ? { element: item, position: editor.state.doc.resolve(editor.view.posAtDOM(item, 0)).before(), kind: rowKind(item) } : undefined;
  // Zoomed into a list item (list-zoom.ts): its title is the heading of the page and needs no grip or plus,
  // and the whole list around it is hidden, so only the rows under it have anything to offer.
  if (zoomedPos(editor.state) !== null) {
    return !row || row.position === zoomedPos(editor.state) ? null : { element: row.element, position: row.position, kind: "item", row };
  }
  return { element: block, position: resolved, kind: "list", listKind: editor.state.doc.nodeAt(resolved)?.type.name, row };
}

const isRtl = (element: HTMLElement) => getComputedStyle(element).direction === "rtl";

/** The start of the top-level node containing `position`. */
function resolveTopLevel(editor: Editor, position: number): number | null {
  const { doc } = editor.state;
  const clamped = Math.max(0, Math.min(position, doc.content.size));
  const $at = doc.resolve(clamped);
  if ($at.depth === 0) {
    const index = $at.index(0);
    if (index >= doc.childCount) return null;
    let offset = 0;
    for (let child = 0; child < index; child += 1) offset += doc.child(child).nodeSize;
    return offset;
  }
  return $at.before(1);
}

/**
 * Blocks whose text starts below the top of their box: the first note of a
 * run opens under a rule (lattice-visual-blocks.css), so the controls follow
 * the note's first line instead of its border.
 */
const FIRST_LINE_BLOCKS = new Set(["latticeFootnote"]);

/** The viewport top and height of a first-line block's first line of text, else null. */
function firstLineOf(editor: Editor, target: Target): { top: number; height: number } | null {
  if (target.kind !== "block" || !FIRST_LINE_BLOCKS.has(editor.state.doc.nodeAt(target.position)?.type.name ?? "")) return null;
  const start = Selection.findFrom(editor.state.doc.resolve(target.position + 1), 1, true);
  if (!start) return null;
  const caret = editor.view.coordsAtPos(start.from);
  return caret.bottom > caret.top ? { top: caret.top, height: caret.bottom - caret.top } : null;
}

/** The plus and grip side by side (`.lx-md-block-control`, lattice-visual-chrome.css): 24px, the hairline between, 20px. */
const CONTROLS_WIDTH = 45;
/** The room a task item's own grip, its 3px and the plus and grip take left of its list, beyond 2.4em (lattice-visual-chrome.css). */
const TASK_GRIP_ROOM = 20 + 3 + CONTROLS_WIDTH;

/** The controls' height (`.lx-md-block-control`, lattice-visual-chrome.css): the band they centre on. */
const CONTROLS_HEIGHT = 24;
/** A leaf block at most this tall (a rule, a line of display math) centres the controls on its box; a taller one (an image) keeps them at its top. */
const SHORT_LEAF = 64;

/**
 * The viewport band the controls centre on, else null for a text block's first
 * line: a note's first line of text, a table's first row, or a short leaf
 * block's whole box.
 */
function controlsBand(editor: Editor, target: Target): { top: number; height: number } | null {
  const line = firstLineOf(editor, target);
  if (line) return line;
  if (target.kind !== "block") return null;
  const node = editor.state.doc.nodeAt(target.position);
  if (node?.type.name === "table") {
    const row = target.element.querySelector("tr")?.getBoundingClientRect();
    if (row && row.height > 0) return { top: row.top, height: row.height };
  }
  if (!node?.isAtom) return null;
  const rect = target.element.getBoundingClientRect();
  return rect.height <= SHORT_LEAF ? { top: rect.top, height: rect.height } : null;
}

/** The controls' top in the layer: centred on their band, else on the block's first line. */
function controlsTop(editor: Editor, target: Target, origin: DOMRect): number {
  const band = controlsBand(editor, target);
  if (band) return band.top - origin.top + (band.height - CONTROLS_HEIGHT) / 2;
  const rect = target.element.getBoundingClientRect();
  const firstLine = Math.min(rect.height, parseFloat(getComputedStyle(target.element).lineHeight) || CONTROLS_HEIGHT);
  // The buttons' middle on the first line's middle, so a line shorter than they are (a body line, a heading
  // under 24px) has them hang a little above its box rather than sit low.
  return rect.top - origin.top + (firstLine - CONTROLS_HEIGHT) / 2;
}

export function BlockControls({ editor, layer, host }: { editor: Editor; layer: HTMLElement | null; host: ChromeHost }) {
  const { t } = useLingui();
  const [target, setTarget] = useState<Target | null>(null);
  const hideTimer = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);

  useEffect(() => {
    if (!layer) return;
    const onMove = (event: MouseEvent) => {
      if (isItemDragging(editor.view) || !editor.isEditable) return;
      // A box being dragged over the blocks (block-marquee.ts) would have their controls flicker past it.
      if (isMarqueeSelecting(editor.view)) {
        clearTimeout(hideTimer.current);
        setTarget(null);
        return;
      }
      const over = event.target as Element | null;
      if (over?.closest?.(".lx-md-block-controls")) return;
      clearTimeout(hideTimer.current);
      // The section rail (document-heading-rail.tsx) has its own lane beside
      // the controls' (lattice-visual-editor.css), but a pointer on it means a
      // section: controls left up there would take a release meant for it.
      if (over?.closest?.(".visual-heading-rail")) {
        setTarget(null);
        return;
      }
      setTarget((current) => {
        const next = targetAt(editor, event.clientY);
        return current?.element === next?.element && current?.kind === next?.kind && current?.row?.element === next?.row?.element ? current : next;
      });
    };
    const onLeave = () => {
      if (isItemDragging(editor.view)) return;
      hideTimer.current = setTimeout(() => setTarget(null), 200);
    };
    layer.addEventListener("mousemove", onMove);
    layer.addEventListener("mouseleave", onLeave);
    return () => {
      layer.removeEventListener("mousemove", onMove);
      layer.removeEventListener("mouseleave", onLeave);
      clearTimeout(hideTimer.current);
    };
  }, [editor, layer]);

  // A document change can move or remove the hovered block; look again at the next pointer move.
  useEffect(() => {
    const reset = ({ transaction }: { transaction: { docChanged: boolean } }) => {
      if (transaction.docChanged && !isItemDragging(editor.view)) setTarget(null);
    };
    editor.on("transaction", reset);
    return () => {
      editor.off("transaction", reset);
    };
  }, [editor]);

  if (!target || !layer || !target.element.isConnected) return null;
  const origin = layer.getBoundingClientRect();
  const row = target.row?.element.isConnected ? target.row : undefined;
  // Controls sit before the block: on its left, or its right in right-to-left text.
  const rtl = isRtl(target.element);
  const placeAt = (element: HTMLElement, kind: Target["kind"], position: number) => {
    const rect = element.getBoundingClientRect();
    return { top: controlsTop(editor, { element, kind, position }, origin), left: (rtl ? rect.right : rect.left) - origin.left };
  };
  const rowPlace = row ? placeAt(row.element, "item", row.position) : null;
  const ownPlace = target.kind === "item" && rowPlace ? rowPlace : placeAt(target.element, target.kind, target.position);

  const select = () => {
    editor.view.dispatch(editor.state.tr.setSelection(NodeSelection.create(editor.state.doc, target.position)));
    editor.view.focus();
  };

  const startDrag = (event: ReactPointerEvent) => {
    if (event.button !== 0) return;
    event.preventDefault();
    beginItemDrag(editor.view, target, event, (dragged) => {
      if (!dragged) select();
    });
  };
  const startRowDrag = (event: ReactPointerEvent) => {
    if (event.button !== 0 || !row) return;
    event.preventDefault();
    const dragged = { element: row.element, position: row.position, kind: "item" as const };
    beginItemDrag(editor.view, dragged, event, (moved) => {
      if (!moved) {
        editor.view.dispatch(editor.state.tr.setSelection(NodeSelection.create(editor.state.doc, row.position)));
        editor.view.focus();
      }
    });
  };

  const gripLabel = target.kind === "item" ? t`Select list item`
    : target.kind === "list" ? (target.listKind === "orderedList" ? t`Select numbered list` : target.listKind === "taskList" ? t`Select task list` : t`Select bulleted list`)
      : t`Select block`;
  // The focus icon, left of the hovered row's bullet (list-zoom.ts): any item but the one the page is zoomed into.
  // It shows together with the list's own controls, which stay on the list's first line.
  const zoomable = !!host.props().listFolds?.onZoom && editor.isEditable;
  const focusable = !!row && zoomable && zoomedPos(editor.state) !== row.position;
  // A bulleted or numbered item, boxed or not, is moved by its bullet or number (list-folds.ts), so it has no grip of its
  // own; a checklist's item has only its box, which ticks it, so its grip stays, and so does every item's where the host
  // keeps no folds.
  const ownGrip = (kind: Row["kind"]) => kind === "task" || !host.props().listFolds;
  // On the first item's row the icon or grip stands where the list's controls would, so they stand left of it whichever
  // row is hovered: stepping left only while the first row is would move them each time the pointer crossed its edge.
  const first = target.kind === "list" ? (target.element.firstElementChild as HTMLElement | null) : null;
  const firstKind = first ? rowKind(first) : undefined;
  const firstRow = !!first && row?.element === first;
  // A first task row in a window too narrow for the grip, the icon and the list's controls side by side gives the grip up:
  // the list's own is beside it, and none of the three is cut off at the window's edge.
  const fontSize = parseFloat(getComputedStyle(target.element).fontSize) || 16;
  const crowded = zoomable && firstKind === "task" && (rtl ? origin.right - target.element.getBoundingClientRect().right : target.element.getBoundingClientRect().left - origin.left) < 2.4 * fontSize + TASK_GRIP_ROOM;
  const rowGrip = !!row && !(crowded && firstRow) && ownGrip(row.kind);
  const clear = !firstKind ? undefined : crowded ? "task-focus" : zoomable ? firstKind : ownGrip(firstKind) ? (firstKind === "task" ? "grip-task" : "grip") : undefined;
  return (
    <>
    {focusable && row && rowPlace && (
      <button
        key={`focus:${row.position}`}
        type="button"
        className="lx-md-zoom-focus"
        data-list={row.kind}
        data-direction={rtl ? "rtl" : undefined}
        style={rowPlace}
        aria-label={t`Focus on this item`}
        title={t`Focus ⌘]`}
        onMouseDown={(event) => event.preventDefault()}
        onClick={() => {
          zoomTo(editor.view, row.position, { caret: true });
          editor.view.focus();
        }}
      >
        <Focus aria-hidden="true" />
      </button>
    )}
    {rowGrip && row && rowPlace && (
      <div key={`grip:${row.position}`} className="lx-md-block-controls" data-kind="item" data-list={focusable ? row.kind : undefined} data-direction={rtl ? "rtl" : undefined} style={rowPlace} contentEditable={false}>
        <button type="button" className="lx-md-block-control is-grip" aria-label={t`Select list item`} title={t`Select list item`} onPointerDown={startRowDrag} onClick={(event) => event.preventDefault()}>
          <GripVertical aria-hidden="true" />
        </button>
      </div>
    )}
    {target.kind !== "item" && <div key={`${target.kind}:${target.position}`} className="lx-md-block-controls" data-kind={target.kind} data-clear={clear} data-direction={rtl ? "rtl" : undefined} style={ownPlace} contentEditable={false}>
      <button type="button" className="lx-md-block-control" aria-label={t`Add block below`} title={t`Add block below`} onMouseDown={(event) => event.preventDefault()} onClick={() => addBlockBelow(editor, target.position, host.props().onRequestViewportLock)}>
        <Plus aria-hidden="true" />
      </button>
      <button type="button" className="lx-md-block-control is-grip" aria-label={gripLabel} title={gripLabel} onPointerDown={startDrag} onClick={(event) => event.preventDefault()}>
        <GripVertical aria-hidden="true" />
      </button>
    </div>}
    </>
  );
}
