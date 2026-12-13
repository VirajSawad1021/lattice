/**
 * Where the block controls sit and which block the gutter targets (spec
 * R-CHR-5): centred on a rule's line, a short display formula's box and a
 * table's first row, and the nearer block from the margin between two.
 *
 * Clean implementation for Lattice; spec: docs/visual-editor-spec.md.
 */
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import type { NodeSelection } from "@tiptap/pm/state";
import type { Editor } from "@tiptap/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { VisualMarkdownEditorProps } from "../visual-editor-props";
import { LatticeVisualMarkdownEditor } from "./lattice-visual-editor";

const invoke = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", async (importOriginal) => ({ ...(await importOriginal<typeof import("@tauri-apps/api/core")>()), invoke }));

const surface = () => screen.getByRole("textbox", { name: "Markdown document editor" }) as HTMLElement & { editor: Editor };
const setRect = (element: Element, rect: DOMRect) => vi.spyOn(element, "getBoundingClientRect").mockReturnValue(rect);
const pressGrip = (grip: HTMLElement) => {
  fireEvent.pointerDown(grip, { button: 0, clientY: 0 });
  fireEvent.pointerUp(window, { clientY: 0 });
};

function renderEditor(text: string, listFolds?: VisualMarkdownEditorProps["listFolds"]) {
  render(<LatticeVisualMarkdownEditor text={text} activePath="notes.md" onChangeMarkdown={() => true} onUndo={() => true} onRedo={() => true} listFolds={listFolds} />);
  return { get editor() { return surface().editor; } };
}

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
});

describe("block controls placement (R-CHR-5)", () => {
  it("centres the controls on a rule's line and reaches the rule from the margin below it", async () => {
    const { editor } = renderEditor("Above\n\n---\n\nBelow");
    const blocks = [...surface().children];
    setRect(blocks[0]!, new DOMRect(100, 100, 400, 28));
    setRect(blocks[1]!, new DOMRect(100, 160, 400, 1));
    setRect(blocks[2]!, new DOMRect(100, 195, 400, 28));
    // In the rule's lower margin: nearer the rule than the paragraph below,
    // where "the block just above" used to leave it reachable from nowhere.
    fireEvent.mouseMove(surface(), { clientX: 150, clientY: 175 });
    const grip = await screen.findByRole("button", { name: "Select block" });
    // The 24px controls straddle the 1px line, not hang below it.
    expect(grip.parentElement!.style.top).toBe("148.5px");
    pressGrip(grip);
    expect((editor.state.selection as NodeSelection).node?.type.name).toBe("horizontalRule");
  });

  it("centres the controls on a table's first row and a line of display math", async () => {
    renderEditor("| A | B |\n| - | - |\n| 1 | 2 |\n\n$$\nE = mc^2\n$$");
    const [table, math] = [...surface().children] as HTMLElement[];
    setRect(table!, new DOMRect(100, 100, 400, 80));
    setRect(table!.querySelector("tr")!, new DOMRect(100, 100, 400, 40));
    setRect(math!, new DOMRect(100, 200, 400, 36));
    fireEvent.mouseMove(table!, { clientX: 150, clientY: 160 });
    const controls = (await screen.findByRole("button", { name: "Select block" })).parentElement!;
    expect(controls.style.top).toBe("108px");
    fireEvent.mouseMove(math!, { clientX: 150, clientY: 210 });
    await waitFor(() => expect(screen.getByRole("button", { name: "Select block" }).parentElement!.style.top).toBe("206px"));
  });

  // The captain's "一些标题文字好像和左边+和拖动按钮没有横向对齐, 要低一点, 比如三级标题, 四级等等".
  it.each([
    // heading, first line's height in px, then the controls' top worked out by hand: the first line's middle (box top 100 + half the
    // line) less half the controls' 24px, so their middle is the line's middle.
    ["# One", 36, 100 + 18 - 12],
    ["### Three", 24.6, 100 + 12.3 - 12],
    ["#### Four", 20.8, 100 + 10.4 - 12],
    ["Body text", 28, 100 + 14 - 12],
    ["> Quote", 28, 100 + 14 - 12],
  ])("centres the controls on the first line of %s", async (markdown, lineHeight, top) => {
    renderEditor(markdown);
    const block = surface().children[0] as HTMLElement;
    setRect(block, new DOMRect(100, 100, 400, lineHeight * 2));
    const computed = window.getComputedStyle.bind(window);
    vi.spyOn(window, "getComputedStyle").mockImplementation((element, pseudo) => {
      const style = computed(element, pseudo);
      if (element === block) Object.assign(style, { lineHeight: `${lineHeight}px` });
      return style;
    });
    fireEvent.mouseMove(block, { clientX: 150, clientY: 105 });
    const grip = await screen.findByRole("button", { name: "Select block" });
    expect(parseFloat(grip.parentElement!.style.top)).toBeCloseTo(top, 5);
    expect(parseFloat(grip.parentElement!.style.top) + 12).toBeCloseTo(100 + lineHeight / 2, 5);
  });

  // The captain's "鼠标 hover 到哪里具体显示哪个功能，感觉需要再优化一下": on a list the plus and grip stay on its first line while the
  // hovered row's focus icon stands before its own bullet; nothing swaps at a boundary.
  describe("a list under the pointer", () => {
    const folds = { folds: [], onChange: vi.fn(), onZoom: vi.fn() };
    const place = () => {
      renderEditor("- a\n  - a1\n- b\n- c", folds);
      const list = surface().querySelector("ul")!;
      const [a, a1, b, c] = [...list.querySelectorAll("li")] as HTMLElement[];
      setRect(list, new DOMRect(100, 100, 400, 120));
      setRect(a!, new DOMRect(123, 100, 377, 56));
      setRect(a1!, new DOMRect(160, 128, 340, 28));
      setRect(b!, new DOMRect(123, 160, 377, 28));
      setRect(c!, new DOMRect(123, 192, 377, 28));
      return { list, a: a!, a1: a1!, b: b!, c: c! };
    };

    it.each([
      ["from the third row's left margin", 60, 205, 192],
      ["from the nested row", 300, 140, 128],
      ["from the first row's text", 300, 110, 100],
    ])("shows the list's plus and grip on its first line and the focus icon on the pointer's row, %s", async (_name, x, y, rowTop) => {
      place();
      fireEvent.mouseMove(surface(), { clientX: x, clientY: y });
      const grip = await screen.findByRole("button", { name: "Select bulleted list" });
      expect(screen.getByRole("button", { name: "Add block below" })).toBeInTheDocument();
      expect(grip.parentElement!.style.top).toBe("100px");
      expect(screen.getByRole("button", { name: "Focus on this item" }).style.top).toBe(`${rowTop}px`);
      expect(screen.queryByRole("button", { name: "Select list item" })).toBeNull();
    });

    // The captain's "当鼠标 hover 到下面的列表中时，聚焦按钮就会消失，导致'选中列表'和'加一段'按钮往右移了一点": the plus and grip
    // leave the first row's focus icon its place on every row, so they never move as the pointer goes down the list.
    it("keeps the plus and grip left of the first row's focus icon whichever row is hovered", async () => {
      place();
      fireEvent.mouseMove(surface(), { clientX: 300, clientY: 110 });
      const controls = (await screen.findByRole("button", { name: "Select bulleted list" })).parentElement!;
      expect(controls.dataset.clear).toBe("bullet");
      fireEvent.mouseMove(surface(), { clientX: 300, clientY: 205 });
      await waitFor(() => expect(screen.getByRole("button", { name: "Focus on this item" }).style.top).toBe("192px"));
      expect(screen.getByRole("button", { name: "Select bulleted list" }).parentElement).toBe(controls);
      expect(controls.dataset.clear).toBe("bullet");
      expect(controls.style.top).toBe("100px");
    });

    // The captain's "鼠标往下滑时，聚焦按钮一会儿出现、一会儿消失": the margin between two children sits inside their parent's box,
    // and drew the parent's focus icon back on the first row each time the pointer crossed it.
    it("gives the margin between two nested items to the nearer of them, not to their parent", async () => {
      renderEditor("- a\n  - a1\n  - a2\n- b", folds);
      const list = surface().querySelector("ul")!;
      const [a, a1, a2, b] = [...list.querySelectorAll("li")] as HTMLElement[];
      setRect(list, new DOMRect(100, 100, 400, 120));
      setRect(a!, new DOMRect(123, 100, 377, 88));
      setRect(a!.querySelector(":scope > ul")!, new DOMRect(160, 128, 340, 60));
      setRect(a1!, new DOMRect(160, 128, 340, 28));
      setRect(a2!, new DOMRect(160, 160, 340, 28));
      setRect(b!, new DOMRect(123, 192, 377, 28));
      // 157 is in the 4px between a1 (128 to 156) and a2 (160 to 188), 1px from a1.
      fireEvent.mouseMove(surface(), { clientX: 300, clientY: 157 });
      const controls = (await screen.findByRole("button", { name: "Select bulleted list" })).parentElement!;
      expect(screen.getByRole("button", { name: "Focus on this item" }).style.top).toBe("128px");
      expect(controls.dataset.clear).toBe("bullet");
      // The parent's own line still shows the parent's icon.
      fireEvent.mouseMove(surface(), { clientX: 300, clientY: 110 });
      await waitFor(() => expect(screen.getByRole("button", { name: "Focus on this item" }).style.top).toBe("100px"));
    });

    it("keeps a task item's own grip beside the list's controls and the focus icon", async () => {
      renderEditor("- [ ] one\n- [ ] two", folds);
      const list = surface().querySelector("ul")!;
      const [one, two] = [...list.querySelectorAll("li")] as HTMLElement[];
      setRect(list, new DOMRect(100, 100, 400, 60));
      setRect(one!, new DOMRect(120, 100, 380, 28));
      setRect(two!, new DOMRect(120, 132, 380, 28));
      fireEvent.mouseMove(surface(), { clientX: 300, clientY: 140 });
      expect(await screen.findByRole("button", { name: "Select task list" })).toBeInTheDocument();
      expect(screen.getByRole("button", { name: "Select list item" }).parentElement!.style.top).toBe("132px");
      expect(screen.getByRole("button", { name: "Focus on this item" }).style.top).toBe("132px");
    });
  });
});
