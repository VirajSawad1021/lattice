import { EditorState } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import { afterEach, describe, expect, it } from "vitest";
import { latex } from "./latex-language";
import { highlightPaint } from "./latex-highlight-paint";

const views: EditorView[] = [];
afterEach(() => views.splice(0).forEach((view) => view.destroy()));

function mount(doc: string, boxes: boolean): EditorView {
  const state = EditorState.create({ doc, extensions: [latex(), EditorView.lineWrapping, highlightPaint({ boxes })] });
  const view = new EditorView({ parent: document.body, state });
  views.push(view);
  return view;
}

const BOXED = String.raw`\colorbox[HTML]{FFF1A6}{a long boxed passage \textbf{with bold}}`;
const NAMED = String.raw`\colorbox{yellow}{named box}`;
const SOUL = String.raw`\hl{a soul highlight that wraps}`;
const DOC = `Before ${BOXED} middle ${NAMED} and ${SOUL} after.`;

describe("highlightPaint", () => {
  it("draws a \\colorbox as one unbreakable box on the Visual page, and leaves \\hl inline", () => {
    const view = mount(DOC, true);
    const boxes = [...view.contentDOM.querySelectorAll(".cm-hl-box")];
    // Each \colorbox is one element wrapping its whole command, never split
    // by the syntax colours or the paint inside it.
    expect(boxes.map((box) => box.textContent)).toEqual([BOXED, NAMED]);
    const fill = boxes[0].querySelectorAll(".cm-hl-paint.cm-hl-box-fill");
    expect(fill).toHaveLength(1);
    expect(fill[0].textContent).toBe(String.raw`a long boxed passage \textbf{with bold}`);
    // A colour by name is a box filled in it too (lattice#1327).
    const named = boxes[1].querySelector<HTMLElement>(".cm-hl-paint.cm-hl-box-fill");
    expect(named?.textContent).toBe("named box");
    expect(named?.style.getPropertyValue("--hl")).toBe("#FFFF00");
    expect(named?.style.getPropertyValue("--hl-ink")).toBe("#242426");
    // Soul's \hl breaks across lines in TeX, so it is no box.
    expect(view.contentDOM.textContent).toContain(SOUL);
    expect(boxes.some((box) => box.textContent?.includes(String.raw`\hl`))).toBe(false);
  });

  it("paints a \\latticehl inline, never as a box, since it wraps in TeX (lattice#1476)", () => {
    const breakable = String.raw`\latticehl{FFD6E4}{a highlight that wraps \ref{s}}`;
    const view = mount(`Before ${breakable} after.`, true);
    expect(view.contentDOM.querySelector(".cm-hl-box")).toBeNull();
    const paint = [...view.contentDOM.querySelectorAll<HTMLElement>(".cm-hl-paint")];
    expect(paint.map((mark) => mark.textContent)).toEqual([String.raw`a highlight that wraps \ref{s}`]);
    expect(paint[0].classList.contains("cm-hl-box-fill")).toBe(false);
    expect(paint[0].style.getPropertyValue("--hl")).toBe("#FFD6E4");
  });

  it("fills a dark named box with the light ink, #FAFAFA, and leaves an unknown colour unfilled", () => {
    const view = mount(String.raw`\colorbox{blue}{on blue} \colorbox{myaccent}{unknown}`, true);
    const fills = [...view.contentDOM.querySelectorAll<HTMLElement>(".cm-hl-box-fill")];
    expect(fills.map((fill) => fill.textContent)).toEqual(["on blue"]);
    expect(fills[0].style.getPropertyValue("--hl-ink")).toBe("#FAFAFA");
    expect(view.contentDOM.querySelectorAll(".cm-hl-box")).toHaveLength(2);
  });

  it("keeps the source's wrapping highlighter without boxes", () => {
    const view = mount(DOC, false);
    expect(view.contentDOM.querySelector(".cm-hl-box")).toBeNull();
    const paint = view.contentDOM.querySelectorAll(".cm-hl-paint");
    expect(paint).toHaveLength(1);
    expect(paint[0].classList.contains("cm-hl-box-fill")).toBe(false);
  });
});
