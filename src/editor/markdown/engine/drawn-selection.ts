/**
 * The writing surface's text selection, drawn. WebKit paints a range from
 * each line's selection box, not its glyphs: a lower line of a block reaches
 * up through the leading to the line above (a band half again as tall as the
 * first line's), and a line the range runs past is filled to the selection
 * root's edge, as is the gap between blocks (LEO-272). This layer paints one
 * band per line instead, from the first selected glyph to the last and as
 * tall as the line pitch, the same on every line of a block, so two selected
 * lines of one block meet at their midpoint with no seam; blocks still keep
 * their margin gap. The native highlight is made transparent while it shows. An empty block inside the
 * range gets a one-space band, so a selected blank line is still seen.
 *
 * A selected block (a NodeSelection, from the grip beside it) is drawn as one
 * box instead: the block's border box outset by NODE_OUTSET on every side
 * (a list's reaching left over its bullets or numbers), with no text
 * highlight inside it. Several selected blocks (block-selection.ts) are a box
 * each, neighbours cut back to meet with BLOCK_GAP between them, and so are
 * the blocks a box being dragged over them would select
 * (chrome/block-marquee.ts). Cell and gap selections, inline nodes and a range
 * moved out to another field paint as before.
 *
 * Clean implementation for Lattice; spec: docs/visual-editor-spec.md.
 */
import { Extension } from "@tiptap/core";
import { AllSelection, Plugin, PluginKey, TextSelection } from "@tiptap/pm/state";
import type { EditorView } from "@tiptap/pm/view";
import { blockMarqueeKey, selectedBlocks } from "./block-selection";

/** A box on the page, in client pixels. */
export type Box = { left: number; right: number; top: number; bottom: number };
/** One selected run's box and the text block it is in (a block atom is its own). */
export type SelectedRun = { block: Element; box: Box };
/** A band to paint and the block it is drawn for. */
export type Band = Box & { block: Element };
/** A text block's type metrics: its font size and its line's height. */
export type BlockMetrics = { fontSize: number; lineHeight: number };

/** How wide the band of a selected empty block is, in its font size: about a space. */
const EMPTY_BAND_EM = 0.3;
/** The elements a line of text belongs to. */
const TEXT_BLOCKS = ["p", "h1", "h2", "h3", "h4", "h5", "h6", "pre", "td", "th", "li", "dt", "dd", "figcaption", "summary"].join();

/** How far a selected block's box reaches past its border box on every side, in px. */
const NODE_OUTSET = 4;
/** The room left between the boxes of two selected neighbours whose outsets would overlap, in px. */
const BLOCK_GAP = 2;

/** `box` grown by `by` on every side. */
function outsetBox(box: Box, by: number): Box {
  return { left: box.left - by, right: box.right + by, top: box.top - by, bottom: box.bottom + by };
}

/**
 * The box a selected block is drawn around: its border box, a list item's
 * widened over the bullet or number its list's padding holds, then outset.
 */
export function selectedBlockBox(element: HTMLElement): Box {
  const box = boxOf(element.getBoundingClientRect());
  const list = element.tagName === "LI" ? element.parentElement : null;
  if (list) {
    const style = getComputedStyle(list);
    if (style.direction === "rtl") box.right += parseFloat(style.paddingRight) || 0;
    else box.left -= parseFloat(style.paddingLeft) || 0;
  }
  return outsetBox(box, NODE_OUTSET);
}

/**
 * The boxes of selected blocks, in document order, each cut back where it
 * would overlap the next (the gap between two list items is narrower than
 * their outsets): both stop BLOCK_GAP apart, either side of the middle of the
 * gap between the blocks, so each block still reads as its own.
 */
export function separatedBoxes(boxes: readonly Box[]): Box[] {
  const separated = boxes.map((box) => ({ ...box }));
  for (let index = 1; index < separated.length; index += 1) {
    const above = separated[index - 1]!;
    const below = separated[index]!;
    if (above.bottom + BLOCK_GAP <= below.top || above.right <= below.left || above.left >= below.right) continue;
    const middle = (above.bottom + below.top) / 2;
    above.bottom = middle - BLOCK_GAP / 2;
    below.top = middle + BLOCK_GAP / 2;
  }
  return separated;
}

const centre = (box: Box) => (box.top + box.bottom) / 2;

/**
 * The bands that paint `runs`: per text block, the runs on one visual line
 * joined into one band from its leftmost glyph to its rightmost, as tall as
 * the block's line height (1.2 em when that is `normal`) and centred on the
 * line; a line made taller by an inline formula keeps its taller box. Where
 * two lines of a block follow each other they share one edge, the midpoint
 * between the upper's bottom and the lower's top, so the fill is continuous.
 * Runs on one line are the ones whose middles each fall inside the other's
 * height; empty runs (a collapsed space at a wrap) paint nothing.
 */
export function selectionBands(runs: readonly SelectedRun[], metrics: (block: Element) => BlockMetrics | null): Band[] {
  const byBlock = new Map<Element, Box[]>();
  for (const { block, box } of runs) {
    if (box.right - box.left < 0.5 || box.bottom - box.top < 0.5) continue;
    const boxes = byBlock.get(block);
    if (boxes) boxes.push(box);
    else byBlock.set(block, [box]);
  }
  const bands: Band[] = [];
  for (const [block, boxes] of byBlock) {
    const lines: Box[] = [];
    for (const box of [...boxes].sort((a, b) => a.top - b.top || a.left - b.left)) {
      const line = lines.find((other) => centre(box) > other.top && centre(box) < other.bottom && centre(other) > box.top && centre(other) < box.bottom);
      if (line) {
        line.left = Math.min(line.left, box.left);
        line.right = Math.max(line.right, box.right);
        line.top = Math.min(line.top, box.top);
        line.bottom = Math.max(line.bottom, box.bottom);
      } else lines.push({ ...box });
    }
    const type = metrics(block);
    const pitch = type && Number.isFinite(type.lineHeight) && type.lineHeight > 0 ? type.lineHeight : type ? type.fontSize * 1.2 : 0;
    const placed: Band[] = [];
    for (const line of lines.sort((a, b) => centre(a) - centre(b))) {
      let { top, bottom } = line;
      // A glyph box taller than the line pitch (an inline formula) widens its own line.
      if (pitch > 0 && bottom - top < pitch) {
        const middle = centre(line);
        top = middle - pitch / 2;
        bottom = middle + pitch / 2;
      }
      const band = { ...line, top, bottom, block };
      const above = placed[placed.length - 1];
      // Only lines that stack (not table-cell neighbours) share an edge.
      if (above && above.right > band.left && above.left < band.right) {
        const edge = (above.bottom + band.top) / 2;
        above.bottom = edge;
        band.top = edge;
      }
      placed.push(band);
    }
    bands.push(...placed);
  }
  return bands;
}

function boxOf(rect: DOMRect): Box {
  return { left: rect.left, right: rect.right, top: rect.top, bottom: rect.bottom };
}

/** \`box\` cut to \`clip\`, or null where nothing of it is left. */
function clipped(box: Box, clip: Box | null): Box | null {
  if (!clip) return box;
  const out = { left: Math.max(box.left, clip.left), right: Math.min(box.right, clip.right), top: Math.max(box.top, clip.top), bottom: Math.min(box.bottom, clip.bottom) };
  return out.right > out.left && out.bottom > out.top ? out : null;
}

type ViewDesc = { node?: { isLeaf: boolean; isInline: boolean } | null };

/**
 * Every selected run of \`range\` inside \`view\`'s surface: each text node's
 * part of it, one box per line it wraps onto, cut to the sideways scrollers
 * it sits in (a wide table, a long display formula). A leaf node view (an
 * inline formula, a chip, a display formula) counts as one run of its own
 * box, as the native highlight painted it, never its hidden markup's text; a
 * block one is its own block. Other text outside the editable content (a
 * code block's header, a footnote's number) and unselectable text never
 * painted, and paint nothing here either.
 */
function selectedRuns(range: Range, view: EditorView): SelectedRun[] {
  const root = view.dom;
  const runs: SelectedRun[] = [];
  const atoms = new Set<Element>();
  const clips = new Map<Element, Box | null>();
  const clipOf = (element: Element): Box | null => {
    if (element === root || !root.contains(element)) return null;
    const known = clips.get(element);
    if (known !== undefined) return known;
    const outer = element.parentElement ? clipOf(element.parentElement) : null;
    const style = getComputedStyle(element);
    const own = style.overflowX === "visible" && style.overflowY === "visible" ? outer : clipped(boxOf(element.getBoundingClientRect()), outer) ?? { left: 0, right: 0, top: 0, bottom: 0 };
    clips.set(element, own);
    return own;
  };
  const blockOf = (node: Element) => {
    const block = node.closest(TEXT_BLOCKS);
    return block && root.contains(block) ? block : root;
  };
  const container = range.commonAncestorContainer;
  const walker = document.createTreeWalker(container, NodeFilter.SHOW_TEXT);
  const part = document.createRange();
  for (let node = container.nodeType === Node.TEXT_NODE ? container : walker.nextNode(); node; node = walker.nextNode()) {
    if (!range.intersectsNode(node) || !node.nodeValue) continue;
    const parent = node.parentElement;
    if (!parent || !root.contains(parent)) continue;
    const editable = parent.closest("[contenteditable]");
    if (editable && editable !== root && editable.getAttribute("contenteditable") === "false") {
      let atom: Element | null = editable;
      while (atom && atom !== root && !(atom as Element & { pmViewDesc?: ViewDesc }).pmViewDesc?.node) atom = atom.parentElement;
      const leaf = atom && atom !== root ? (atom as Element & { pmViewDesc?: ViewDesc }).pmViewDesc?.node : null;
      if (!atom || !leaf?.isLeaf || atoms.has(atom)) continue;
      atoms.add(atom);
      if (getComputedStyle(atom).userSelect === "none") continue;
      const box = clipped(boxOf(atom.getBoundingClientRect()), clipOf(atom.parentElement ?? root));
      if (box) runs.push({ block: leaf.isInline ? blockOf(atom) : atom, box });
      continue;
    }
    part.selectNodeContents(node);
    if (range.compareBoundaryPoints(Range.START_TO_START, part) > 0) part.setStart(range.startContainer, range.startOffset);
    if (range.compareBoundaryPoints(Range.END_TO_END, part) < 0) part.setEnd(range.endContainer, range.endOffset);
    if (part.collapsed) continue;
    const block = blockOf(parent);
    const clip = clipOf(parent);
    for (const rect of part.getClientRects()) {
      const box = clipped(boxOf(rect), clip);
      if (box) runs.push({ block, box });
    }
  }
  return runs;
}

function blockMetrics(block: Element): BlockMetrics | null {
  const style = getComputedStyle(block);
  const fontSize = parseFloat(style.fontSize);
  const lineHeight = parseFloat(style.lineHeight);
  return fontSize > 0 ? { fontSize, lineHeight: Number.isFinite(lineHeight) && lineHeight > 0 ? lineHeight : fontSize * 1.2 } : null;
}

/**
 * A one-space band at the start of each empty text block the selection
 * passes through, centred on its first line and as tall as its line.
 */
function emptyBlockBands(view: EditorView, from: number, to: number): Box[] {
  const bands: Box[] = [];
  view.state.doc.nodesBetween(from, to, (node, pos) => {
    if (!node.isTextblock) return true;
    if (node.content.size === 0 && pos + 1 >= from && pos + 1 <= to) {
      // The block's content element: a code block's view also holds its header.
      const { node: content } = view.domAtPos(pos + 1);
      const element = content instanceof HTMLElement ? content : content.parentElement;
      // A block the window has not drawn (block-window.ts) is only its placeholder.
      if (element instanceof HTMLElement && !element.closest("[data-lx-virtual]")) {
        const type = blockMetrics(element);
        if (type) {
          const style = getComputedStyle(element);
          const rect = element.getBoundingClientRect();
          const left = rect.left + parseFloat(style.paddingLeft || "0") + parseFloat(style.borderLeftWidth || "0");
          const lineTop = rect.top + parseFloat(style.paddingTop || "0") + parseFloat(style.borderTopWidth || "0");
          const line = Number.isFinite(type.lineHeight) && type.lineHeight > 0 ? type.lineHeight : type.fontSize * 1.2;
          bands.push({ left, right: left + type.fontSize * EMPTY_BAND_EM, top: lineTop, bottom: lineTop + line });
        }
      }
    }
    return false;
  });
  return bands;
}

class DrawnSelectionView {
  private readonly layer: HTMLElement;
  private readonly nodeBox: HTMLElement;
  /** The boxes of a second selected block onwards; the first is `nodeBox`. */
  private readonly moreBoxes: HTMLElement[] = [];
  private readonly host: HTMLElement;
  private readonly resize: ResizeObserver | null;
  private frame: number | null = null;
  private drawn = "";
  private readonly schedule = () => {
    this.frame ??= requestAnimationFrame(() => {
      this.frame = null;
      this.refresh();
    });
  };

  constructor(private readonly view: EditorView) {
    // The surface's parent, as the drawn caret's: outside ProseMirror's DOM and React's children.
    this.host = view.dom.parentElement ?? view.dom;
    this.host.setAttribute("data-lx-md-selection-host", "");
    this.layer = document.createElement("div");
    this.layer.className = "lx-md-selection";
    this.layer.setAttribute("aria-hidden", "true");
    this.nodeBox = document.createElement("div");
    this.nodeBox.className = "lx-md-selection-node";
    this.nodeBox.hidden = true;
    this.layer.append(this.nodeBox);
    this.host.append(this.layer);
    // A drag extends the page's selection before ProseMirror reads it.
    document.addEventListener("selectionchange", this.schedule);
    view.dom.addEventListener("scroll", this.schedule, true);
    this.resize = typeof ResizeObserver === "undefined" ? null : new ResizeObserver(this.schedule);
    this.resize?.observe(view.dom);
    this.schedule();
  }

  update() {
    this.schedule();
  }

  destroy() {
    if (this.frame != null) cancelAnimationFrame(this.frame);
    document.removeEventListener("selectionchange", this.schedule);
    this.view.dom.removeEventListener("scroll", this.schedule, true);
    this.resize?.disconnect();
    this.view.dom.removeAttribute("data-drawn-selection");
    this.view.dom.removeAttribute("data-drawn-node");
    this.host.removeAttribute("data-lx-md-selection-host");
    this.layer.remove();
  }

  /** The range the page shows inside the surface, when it is one this layer paints. */
  private shownRange(): Range | null {
    // Decided from the page's range: a drag extends it a frame before
    // ProseMirror's own selection follows.
    const { selection } = this.view.state;
    if (!(selection instanceof TextSelection || selection instanceof AllSelection)) return null;
    const page = this.view.dom.ownerDocument.getSelection();
    if (!page || page.rangeCount === 0 || page.isCollapsed) return null;
    const range = page.getRangeAt(0);
    return this.view.dom.contains(range.startContainer) && this.view.dom.contains(range.endContainer) ? range : null;
  }

  /**
   * The blocks drawn as selected, as far as the page has them drawn: those a
   * box being dragged would select, else those a NodeSelection or a
   * BlockSelection holds.
   */
  private selectedBlocks(): HTMLElement[] {
    const marquee = blockMarqueeKey.getState(this.view.state);
    const selection = marquee?.active ? marquee.planned : this.view.state.selection;
    const elements: HTMLElement[] = [];
    for (const { pos } of (selection && selectedBlocks(selection)) ?? []) {
      const dom = this.view.nodeDOM(pos);
      if (dom instanceof HTMLElement && !dom.closest("[data-lx-virtual]")) elements.push(dom);
    }
    return elements;
  }

  private paintNodes(elements: readonly HTMLElement[]) {
    // Written only when it flips: setting `hidden` to the value it already
    // has still sets the attribute, a DOM mutation and a style recalc on
    // every refresh, which runs on each keystroke.
    const shown = elements.length > 0;
    if (this.nodeBox.hidden === shown) {
      this.view.dom.toggleAttribute("data-drawn-node", shown);
      this.nodeBox.hidden = !shown;
    }
    if (!shown) {
      for (const extra of this.moreBoxes.splice(0)) extra.remove();
      return;
    }
    const host = this.host.getBoundingClientRect();
    const boxes = separatedBoxes(elements.map(selectedBlockBox));
    boxes.forEach((box, index) => {
      let element = index === 0 ? this.nodeBox : this.moreBoxes[index - 1];
      if (!element) {
        element = document.createElement("div");
        element.className = "lx-md-selection-node";
        this.layer.append(element);
        this.moreBoxes.push(element);
      }
      element.style.transform = `translate(${Math.round((box.left - host.left) * 2) / 2}px, ${Math.round((box.top - host.top) * 2) / 2}px)`;
      element.style.width = `${box.right - box.left}px`;
      element.style.height = `${box.bottom - box.top}px`;
    });
    for (const extra of this.moreBoxes.splice(Math.max(0, boxes.length - 1))) extra.remove();
  }

  private refresh() {
    const blocks = this.selectedBlocks();
    this.paintNodes(blocks);
    // While a box is dragged, what it would select is all that is drawn.
    if (blocks.length || blockMarqueeKey.getState(this.view.state)?.active) {
      if (this.drawn) this.paint([]);
      return;
    }
    const range = this.shownRange();
    if (!range) {
      if (this.drawn) this.paint([]);
      return;
    }
    let from: number;
    let to: number;
    try {
      from = this.view.posAtDOM(range.startContainer, range.startOffset);
      to = this.view.posAtDOM(range.endContainer, range.endOffset);
    } catch {
      ({ from, to } = this.view.state.selection);
    }
    const lineMetrics = (block: Element) => (block.matches(TEXT_BLOCKS) ? blockMetrics(block) : null);
    const bands = [...selectionBands(selectedRuns(range, this.view), lineMetrics), ...emptyBlockBands(this.view, Math.min(from, to), Math.max(from, to))];
    this.paint(bands);
  }

  private paint(bands: Box[]) {
    const host = this.host.getBoundingClientRect();
    const placed = bands.map((band) => ({
      left: Math.round((band.left - host.left) * 2) / 2,
      top: Math.round(band.top - host.top),
      width: Math.round((band.right - band.left) * 2) / 2,
      // Edges are rounded before the height is taken: two bands sharing an
      // edge then meet exactly, where multiply would darken a sub-pixel overlap.
      height: Math.round(band.bottom - host.top) - Math.round(band.top - host.top),
    }));
    const key = placed.map((band) => `${band.left},${band.top},${band.width},${band.height}`).join(";");
    if (key === this.drawn) return;
    this.drawn = key;
    this.view.dom.toggleAttribute("data-drawn-selection", placed.length > 0);
    const children = this.layer.querySelectorAll<HTMLElement>(".lx-md-selection-band");
    placed.forEach((band, index) => {
      let element = children[index];
      if (!element) {
        element = document.createElement("div");
        element.className = "lx-md-selection-band";
        this.layer.append(element);
      }
      element.style.transform = `translate(${band.left}px, ${band.top}px)`;
      element.style.width = `${band.width}px`;
      element.style.height = `${band.height}px`;
    });
    for (let extra = placed.length; extra < children.length; extra++) children[extra].remove();
  }
}

export const DrawnSelection = Extension.create({
  name: "latticeDrawnSelection",
  addProseMirrorPlugins() {
    return [new Plugin({ key: new PluginKey("latticeDrawnSelection"), view: (view) => new DrawnSelectionView(view) })];
  },
});
