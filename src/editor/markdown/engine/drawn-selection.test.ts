/**
 * The drawn selection (drawn-selection.ts): one band per line, as tall as the
 * line pitch on every line of a block (lines meet with no seam, blocks keep their gap) and only as wide as its selected
 * text, where WebKit's highlight stretched a lower line up through the
 * leading and filled past a line's end (LEO-272). A band is the line pitch tall,
 * not the glyphs' height, so a block's lines join into one fill.
 *
 * Clean implementation for Lattice; spec: docs/visual-editor-spec.md.
 */
import { afterEach, describe, expect, it, vi } from "vitest";
import { selectedBlockBox, separatedBoxes, selectionBands, type Box, type SelectedRun } from "./drawn-selection";

afterEach(() => {
  vi.restoreAllMocks();
});

const paragraph = document.createElement("p");
const heading = document.createElement("h2");
const metrics = (block: Element) => (block === heading ? { fontSize: 22, lineHeight: 29 } : { fontSize: 17, lineHeight: 28 });
const run = (block: Element, left: number, right: number, top: number, bottom: number): SelectedRun => ({ block, box: { left, right, top, bottom } });
const height = (band: Box) => band.bottom - band.top;

/** An element whose border box is `box`, as a browser's layout would report it. */
function withBox(tag: string, box: Box): HTMLElement {
  const element = document.createElement(tag);
  element.getBoundingClientRect = () =>
    ({ left: box.left, right: box.right, top: box.top, bottom: box.bottom, width: box.right - box.left, height: box.bottom - box.top, x: box.left, y: box.top, toJSON: () => ({}) }) as DOMRect;
  return element;
}

describe("selectionBands", () => {
  // An italic paragraph's three lines, 28px apart, glyph boxes 21px tall;
  // the selection starts mid first line and ends after "perception?" on the
  // last, as in Leo's second screenshot.
  const lines = [
    run(paragraph, 300, 640, 100, 121),
    run(paragraph, 80, 210, 128, 149), run(paragraph, 210, 236, 129, 148), run(paragraph, 236, 652, 128, 149),
    run(paragraph, 80, 440, 156, 177),
  ];

  it("makes each band as tall as the line pitch and joins the lines of one block at their midpoint", () => {
    const bands = selectionBands(lines, metrics);
    expect(bands).toHaveLength(3);
    // Line centres 110.5, 138.5, 166.5 are 28px apart: pitch 28, so the three bands tile with no seam.
    expect(bands.map((band) => [band.top, band.bottom])).toEqual([[96.5, 124.5], [124.5, 152.5], [152.5, 180.5]]);
    for (let index = 1; index < bands.length; index += 1) expect(bands[index].top).toBe(bands[index - 1].bottom);
  });

  it("ends each band at its line's last selected glyph, never at the block's edge", () => {
    const bands = selectionBands(lines, metrics);
    expect(bands.map((band) => [band.left, band.right])).toEqual([[300, 640], [80, 652], [80, 440]]);
  });

  it("lets a line made taller by an inline formula keep its box and still meet its neighbours", () => {
    const bands = selectionBands([run(paragraph, 80, 300, 100, 121), run(paragraph, 80, 300, 118, 160), run(paragraph, 80, 300, 160, 181)], metrics);
    expect(bands).toHaveLength(3);
    expect(height(bands[1])).toBeGreaterThanOrEqual(28);
    expect(bands[1].top).toBe(bands[0].bottom);
    expect(bands[2].top).toBe(bands[1].bottom);
  });

  it("bands each block apart, a heading at its own size, and paints nothing for an empty run at a wrap", () => {
    const bands = selectionBands([
      run(heading, 80, 400, 40, 66),
      run(paragraph, 400, 400, 100, 121),
      run(paragraph, 80, 300, 100, 121),
    ], metrics);
    expect(bands.map(({ block, ...box }) => [block, box])).toEqual([[heading, { left: 80, right: 400, top: 38.5, bottom: 67.5 }], [paragraph, { left: 80, right: 300, top: 96.5, bottom: 124.5 }]]);
  });

  it("draws a block atom (a display formula) as its own box, taller than any line", () => {
    const formula = document.createElement("div");
    const [band] = selectionBands([run(formula, 80, 500, 100, 180)], (block) => (block === formula ? null : metrics(block)));
    expect(height(band)).toBe(80);
  });

  it("does not merge two blocks' lines that sit side by side (table cells)", () => {
    const cell = document.createElement("td");
    const other = document.createElement("td");
    const bands = selectionBands([run(cell, 80, 120, 100, 121), run(other, 200, 260, 100, 121)], metrics);
    expect(bands.map((band) => [band.left, band.right])).toEqual([[80, 120], [200, 260]]);
  });
});

describe("selectedBlockBox", () => {
  it("outsets a selected block's border box by 4px on every side", () => {
    const paragraph = withBox("p", { left: 100, right: 400, top: 50, bottom: 80 });
    expect(selectedBlockBox(paragraph)).toEqual({ left: 96, right: 404, top: 46, bottom: 84 });
  });

  it("widens a selected list item left over its list's bullet padding before outsetting it", () => {
    const list = withBox("ul", { left: 120, right: 400, top: 0, bottom: 100 });
    vi.spyOn(window, "getComputedStyle").mockImplementation(
      (element) => ({ direction: "ltr", paddingLeft: element === list ? "24px" : "0px", paddingRight: "0px" }) as CSSStyleDeclaration,
    );
    const item = withBox("li", { left: 120, right: 400, top: 50, bottom: 80 });
    list.appendChild(item);
    // The bullet sits in the list's own left padding, so the box reaches 24px further left than the item's border box, then outsets 4px more.
    expect(selectedBlockBox(item)).toEqual({ left: 92, right: 404, top: 46, bottom: 84 });
  });

  it("widens a right-to-left list item right over its bullet padding instead of left", () => {
    const list = withBox("ul", { left: 120, right: 400, top: 0, bottom: 100 });
    vi.spyOn(window, "getComputedStyle").mockImplementation(
      (element) => ({ direction: "rtl", paddingLeft: "0px", paddingRight: element === list ? "24px" : "0px" }) as CSSStyleDeclaration,
    );
    const item = withBox("li", { left: 120, right: 400, top: 50, bottom: 80 });
    list.appendChild(item);
    expect(selectedBlockBox(item)).toEqual({ left: 116, right: 428, top: 46, bottom: 84 });
  });
});

describe("separatedBoxes", () => {
  it("leaves blocks already more than BLOCK_GAP apart untouched", () => {
    const boxes: Box[] = [{ left: 0, right: 400, top: 0, bottom: 100 }, { left: 0, right: 400, top: 104, bottom: 200 }];
    expect(separatedBoxes(boxes)).toEqual(boxes);
  });

  it("cuts two overlapping outset boxes back to meet 2px apart at the middle of the gap between them", () => {
    // Two list items 4px apart (their text's own gap), each outset 4px: the boxes overlap by 4px.
    const above = { left: 0, right: 400, top: 0, bottom: 84 };
    const below = { left: 0, right: 400, top: 80, bottom: 180 };
    const [separatedAbove, separatedBelow] = separatedBoxes([above, below]);
    expect(separatedAbove!.bottom).toBeCloseTo(81, 5);
    expect(separatedBelow!.top).toBeCloseTo(83, 5);
    expect(separatedBelow!.top - separatedAbove!.bottom).toBeCloseTo(2, 5);
    // Neither box's other edges, nor either's horizontal extent, moved.
    expect(separatedAbove).toMatchObject({ left: 0, right: 400, top: 0 });
    expect(separatedBelow).toMatchObject({ left: 0, right: 400, bottom: 180 });
  });

  it("leaves side-by-side boxes (a table's selected cells) untouched even where they overlap vertically", () => {
    const left = { left: 0, right: 100, top: 0, bottom: 50 };
    const right = { left: 100, right: 200, top: 0, bottom: 50 };
    expect(separatedBoxes([left, right])).toEqual([left, right]);
  });
});
