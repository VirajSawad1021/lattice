/**
 * Selecting a block from its grip: the block, not a run of text, is
 * selected; it is drawn as one box outset 4px; a table selects whole; the
 * toolbar offers what applies to the whole block. And selecting blocks with
 * a box dragged from the page's empty space.
 *
 * Clean implementation for Lattice; spec: docs/visual-editor-spec.md.
 */
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { NodeSelection } from "@tiptap/pm/state";
import type { Editor } from "@tiptap/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { VisualMarkdownEditorProps } from "../visual-editor-props";
import { BlockSelection, selectedBlocks } from "./block-selection";
import { selectedBlockBox } from "./drawn-selection";
import { LatticeVisualMarkdownEditor } from "./lattice-visual-editor";

vi.mock("@tauri-apps/api/core", async (importOriginal) => ({ ...(await importOriginal<typeof import("@tauri-apps/api/core")>()), invoke: vi.fn() }));

const surface = () => screen.getByRole("textbox", { name: /Markdown document editor|Markdown 文档编辑器/ }) as HTMLElement & { editor: Editor };

function renderEditor(text: string, props: Partial<VisualMarkdownEditorProps> = {}) {
  const onChange = vi.fn<VisualMarkdownEditorProps["onChangeMarkdown"]>(() => true);
  render(<LatticeVisualMarkdownEditor text={text} activePath="notes.md" onChangeMarkdown={onChange} onUndo={() => true} onRedo={() => true} {...props} />);
  return { onChange, editor: surface().editor };
}

function selectBlock(editor: Editor, name: string) {
  let position = -1;
  editor.state.doc.forEach((node, offset) => {
    if (position < 0 && node.type.name === name) position = offset;
  });
  act(() => {
    editor.view.focus();
    editor.view.dispatch(editor.state.tr.setSelection(NodeSelection.create(editor.state.doc, position)));
  });
}

const labels = () => within(screen.getByRole("toolbar", { name: "Formatting" })).queryAllByRole("button").map((button) => button.getAttribute("aria-label"));

afterEach(cleanup);

describe("selecting a block", () => {
  it("keeps a table selected whole, header included", () => {
    const { editor } = renderEditor("| a | b |\n| - | - |\n| c | d |");
    selectBlock(editor, "table");
    const selection = editor.state.selection;
    expect(selection).toBeInstanceOf(NodeSelection);
    // Header row included: the node is the whole table, first cell through last.
    expect((selection as NodeSelection).node.type.name).toBe("table");
    expect(selection.from).toBe(0);
    expect(selection.to).toBe(editor.state.doc.firstChild!.nodeSize);
  });

  it("draws a selected block as one box and no text highlight", async () => {
    const { editor } = renderEditor("Hello world");
    selectBlock(editor, "paragraph");
    await waitFor(() => expect(editor.view.dom).toHaveAttribute("data-drawn-node"));
    expect(editor.view.dom).not.toHaveAttribute("data-drawn-selection");
    const box = editor.view.dom.parentElement!.querySelector<HTMLElement>(".lx-md-selection-node")!;
    expect(box.hidden).toBe(false);
    act(() => {
      editor.commands.setTextSelection({ from: 1, to: 4 });
    });
    await waitFor(() => expect(editor.view.dom).not.toHaveAttribute("data-drawn-node"));
    expect(box.hidden).toBe(true);
  });
});

describe("selectedBlockBox", () => {
  const at = (element: HTMLElement, left: number, top: number, right: number, bottom: number) => {
    element.getBoundingClientRect = () => ({ left, top, right, bottom, width: right - left, height: bottom - top, x: left, y: top, toJSON: () => ({}) });
  };

  it("reaches 4px past a paragraph's border box on every side", () => {
    const paragraph = document.createElement("p");
    document.body.append(paragraph);
    at(paragraph, 100, 200, 500, 228);
    expect(selectedBlockBox(paragraph)).toEqual({ left: 96, top: 196, right: 504, bottom: 232 });
    paragraph.remove();
  });

  it("starts a list item's box at its bullet or number, the list's left padding, then outsets", () => {
    const list = document.createElement("ol");
    list.style.paddingLeft = "24px";
    const item = document.createElement("li");
    list.append(item);
    document.body.append(list);
    at(item, 124, 300, 500, 328);
    expect(selectedBlockBox(item)).toEqual({ left: 96, top: 296, right: 504, bottom: 332 });
    list.remove();
  });
});

describe("the toolbar for a selected block", () => {
  const props = { onCreateComment: vi.fn(), onViewInSource: vi.fn() };

  it("offers a paragraph the block type, text styles, comment and source, but no link, footnote or inline math", async () => {
    const { editor } = renderEditor("Hello world", props);
    selectBlock(editor, "paragraph");
    await screen.findByRole("toolbar", { name: "Formatting" });
    expect(labels()).toEqual(["Block type", "Bold", "Italic", "Underline", "Strikethrough", "Inline code", "Highlight", "Comment", "View in source Markdown"]);
  });

  it("puts bold on all of the block's text, not only a run of it", async () => {
    const { editor, onChange } = renderEditor("Hello *big* world", props);
    selectBlock(editor, "paragraph");
    fireEvent.click(await screen.findByRole("button", { name: "Bold" }));
    await waitFor(() => expect(onChange).toHaveBeenCalledWith("**Hello *big* world**", "Hello *big* world"));
    expect(editor.state.selection).toBeInstanceOf(NodeSelection);
  });

  it("offers a code block and a table only comment and source", async () => {
    const code = renderEditor("```js\nlet a = 1;\n```", props);
    selectBlock(code.editor, "codeBlock");
    await screen.findByRole("toolbar", { name: "Formatting" });
    expect(labels()).toEqual(["Comment", "View in source Markdown"]);
    cleanup();
    const table = renderEditor("| a | b |\n| - | - |\n| c | d |", props);
    selectBlock(table.editor, "table");
    await screen.findByRole("toolbar", { name: "Formatting" });
    expect(labels()).toEqual(["Comment", "View in source Markdown"]);
  });

  it("shows nothing for a code block when there is neither comment nor source to offer", async () => {
    const { editor } = renderEditor("```js\nlet a = 1;\n```", {});
    selectBlock(editor, "codeBlock");
    await new Promise((resolve) => setTimeout(resolve, 50));
    expect(screen.queryByRole("toolbar", { name: "Formatting" })).toBeNull();
  });
});

describe("changing the type of a selected block", () => {
  it("converts every item of a numbered list selected whole, not only the first", async () => {
    const { editor, onChange } = renderEditor("1. one\n2. two\n3. three", { onCreateComment: vi.fn() });
    selectBlock(editor, "orderedList");
    fireEvent.pointerDown(await screen.findByRole("button", { name: "Block type" }), { button: 0, ctrlKey: false, pointerType: "mouse" });
    const menu = await screen.findByRole("menu");
    fireEvent.click(within(menu).getByRole("menuitem", { name: "Bullet List" }));
    await waitFor(() => expect(onChange).toHaveBeenCalledWith("- one\n- two\n- three", "1. one\n2. two\n3. three"));
    // Still a node selection of the (now bulleted) list, not a caret.
    expect(editor.state.selection).toBeInstanceOf(NodeSelection);
    expect((editor.state.selection as NodeSelection).node.type.name).toBe("bulletList");
  });

  it("selects every paragraph a whole list dissolves into, not only the first", async () => {
    const { editor, onChange } = renderEditor("1. one\n2. two\n3. three", { onCreateComment: vi.fn() });
    selectBlock(editor, "orderedList");
    fireEvent.pointerDown(await screen.findByRole("button", { name: "Block type" }), { button: 0, ctrlKey: false, pointerType: "mouse" });
    const menu = await screen.findByRole("menu");
    fireEvent.click(within(menu).getByRole("menuitem", { name: "Text" }));
    await waitFor(() => expect(onChange).toHaveBeenCalledWith("one\n\ntwo\n\nthree", "1. one\n2. two\n3. three"));
    // Dissolved into three sibling paragraphs: a text selection over all of them, not a node selection of only the first.
    expect(editor.state.selection).not.toBeInstanceOf(NodeSelection);
    const { from, to } = editor.state.selection;
    expect(from).toBe(1);
    expect(to).toBe(editor.state.doc.content.size - 1);
    let paragraphs = 0;
    editor.state.doc.forEach((node) => {
      if (node.type.name === "paragraph") paragraphs += 1;
    });
    expect(paragraphs).toBe(3);
  });

  it("selects the lifted paragraph when the first task item turns into Text", async () => {
    const { editor, onChange } = renderEditor("- [ ] one\n- [ ] two", { onCreateComment: vi.fn() });
    let position = -1;
    editor.state.doc.descendants((node, offset) => {
      if (position < 0 && node.type.name === "taskItem") position = offset;
    });
    act(() => {
      editor.view.focus();
      editor.view.dispatch(editor.state.tr.setSelection(NodeSelection.create(editor.state.doc, position)));
    });
    fireEvent.pointerDown(await screen.findByRole("button", { name: "Block type" }), { button: 0, ctrlKey: false, pointerType: "mouse" });
    const menu = await screen.findByRole("menu");
    fireEvent.click(within(menu).getByRole("menuitem", { name: "Text" }));
    await waitFor(() => expect(onChange).toHaveBeenCalledWith("one\n\n- [ ] two", "- [ ] one\n- [ ] two"));
    // A proper block node selection of the lifted paragraph, never a text-node selection.
    expect(editor.state.selection).toBeInstanceOf(NodeSelection);
    const node = (editor.state.selection as NodeSelection).node;
    expect(node.type.name).toBe("paragraph");
    expect(node.textContent).toBe("one");
  });

  it("selects the list a selected paragraph turns into, not its own inner paragraph", async () => {
    const { editor, onChange } = renderEditor("Hello world", { onCreateComment: vi.fn() });
    selectBlock(editor, "paragraph");
    fireEvent.pointerDown(await screen.findByRole("button", { name: "Block type" }), { button: 0, ctrlKey: false, pointerType: "mouse" });
    const menu = await screen.findByRole("menu");
    fireEvent.click(within(menu).getByRole("menuitem", { name: "Bullet List" }));
    await waitFor(() => expect(onChange).toHaveBeenCalledWith("- Hello world", "Hello world"));
    expect(editor.state.selection).toBeInstanceOf(NodeSelection);
    expect((editor.state.selection as NodeSelection).node.type.name).toBe("bulletList");
  });

  it("keeps a one-paragraph quote selected when it turns into a heading", async () => {
    const { editor, onChange } = renderEditor("> Hello world", { onCreateComment: vi.fn() });
    selectBlock(editor, "blockquote");
    fireEvent.pointerDown(await screen.findByRole("button", { name: "Block type" }), { button: 0, ctrlKey: false, pointerType: "mouse" });
    const menu = await screen.findByRole("menu");
    fireEvent.click(within(menu).getByRole("menuitem", { name: "Heading 2" }));
    await waitFor(() => expect(onChange).toHaveBeenCalledWith("> ## Hello world", "> Hello world"));
    expect(editor.state.selection).toBeInstanceOf(NodeSelection);
    expect((editor.state.selection as NodeSelection).node.type.name).toBe("blockquote");
  });
});

describe("commenting on a selected block below the top level", () => {
  it("anchors the draft to the task item's own text, not the gap between list items", async () => {
    const { editor } = renderEditor("- [ ] one\n- [ ] two", { onCreateComment: vi.fn() });
    let position = -1;
    editor.state.doc.descendants((node, offset) => {
      if (position < 0 && node.type.name === "taskItem") position = offset;
    });
    act(() => {
      editor.view.focus();
      editor.view.dispatch(editor.state.tr.setSelection(NodeSelection.create(editor.state.doc, position)));
    });
    fireEvent.click(await screen.findByRole("button", { name: "Comment" }));
    await screen.findByRole("dialog", { name: "Add comment" });
    // No "can't precisely locate" error: the draft landed on the item's own text.
    expect(screen.queryByRole("alert")).toBeNull();
    expect(editor.view.dom.querySelector(".lx-md-comment-draft")?.textContent).toBe("one");
  });

  it("anchors Comment and View in source to a selected formula's own text, not a neighbouring paragraph", async () => {
    const text = "First paragraph.\n\n$$\nx = 1\n$$\n\nSecond paragraph.";
    const formulaSource = "$$\nx = 1\n$$";
    const onViewInSource = vi.fn();
    const { editor } = renderEditor(text, { onCreateComment: vi.fn(), onViewInSource });
    selectBlock(editor, "latticeMathBlock");
    fireEvent.click(await screen.findByRole("button", { name: "View in source Markdown" }));
    expect(onViewInSource).toHaveBeenCalledWith(text.indexOf(formulaSource));
    fireEvent.click(await screen.findByRole("button", { name: "Comment" }));
    await screen.findByRole("dialog", { name: "Add comment" });
    // No "can't precisely locate" error, and the quoted text is the formula's own source, not a neighbour's.
    expect(screen.queryByRole("alert")).toBeNull();
    expect(document.querySelector(".lx-md-comment-quote")?.textContent?.trim()).toBe(formulaSource);
  });
});

describe("dragging a box from the empty space", () => {
  // The ask that a drag from the empty space below or right of the text select blocks as one from the left margin
  // does. Under a page shorter than the pane, that space is the pane's scroller itself, outside the editor.
  it("selects the blocks a box dragged up from the pane under a short page crosses", () => {
    render(
      <div className="editor-doc-scroll">
        <LatticeVisualMarkdownEditor text={"One\n\nTwo\n\nThree"} activePath="notes.md" onChangeMarkdown={() => true} onUndo={() => true} onRedo={() => true} />
      </div>,
    );
    const { editor } = surface();
    const pane = editor.view.dom.closest<HTMLElement>(".editor-doc-scroll")!;
    const rect = (element: Element, left: number, top: number, width: number, height: number) =>
      vi.spyOn(element, "getBoundingClientRect").mockReturnValue(new DOMRect(left, top, width, height));
    const block = (text: string) => Array.from(editor.view.dom.children).find((child) => child.textContent === text)!;
    // jsdom has no layout: a pane 800 by 600 px, the page's three paragraphs from 100 px down, and the page ending at 250.
    rect(pane, 0, 0, 800, 600);
    Object.defineProperties(pane, { clientWidth: { value: 800 }, clientHeight: { value: 600 } });
    rect(editor.view.dom.parentElement!, 0, 0, 800, 250);
    rect(editor.view.dom, 0, 0, 800, 250);
    rect(block("One"), 100, 100, 600, 30);
    rect(block("Two"), 100, 150, 600, 30);
    rect(block("Three"), 100, 200, 600, 30);
    // The caret a click there would put on the nearest line; jsdom cannot say where a point is.
    vi.spyOn(editor.view, "posAtCoords").mockReturnValue(null);
    act(() => { fireEvent.mouseDown(pane, { button: 0, clientX: 400, clientY: 500 }); });
    act(() => { fireEvent.pointerMove(window, { clientX: 380, clientY: 160 }); });
    act(() => { fireEvent.pointerUp(window, { button: 0, clientX: 380, clientY: 160 }); });
    const { selection } = editor.state;
    expect(selection).toBeInstanceOf(BlockSelection);
    expect(selectedBlocks(selection)?.map(({ node }) => node.textContent)).toEqual(["Two", "Three"]);
  });
});
