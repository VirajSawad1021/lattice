import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { TextSelection } from "@tiptap/pm/state";
import type { Editor } from "@tiptap/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { VisualMarkdownEditorProps } from "../visual-editor-props";
import { BlockSelection, selectedBlocks } from "./block-selection";
import { LatticeVisualMarkdownEditor } from "./lattice-visual-editor";
import type { ListFold, ListFolds } from "./list-folds";
import { listZoomKey } from "./list-zoom";

// Rules: the captain's "我希望列表可以收起来和展开, 我希望用类似思维导图式的写列表是丝滑且让人享受的" and LATT-265's
// outline-zoom part: ⌘] zooms into an item (a leaf too), ⌘[ out one level, breadcrumbs, a title that stays editable,
// Enter at its end makes a first child, find keeps to the zoom, a jump outside leaves it, the zoom is the host's to keep.

type Props = VisualMarkdownEditorProps;
const surface = () => screen.getByRole("textbox", { name: "Markdown document editor" }) as HTMLElement & { editor: Editor };

/** The hash of no ancestors, as list-fold-model.ts writes it for a top-level item (FNV-1a of the empty string). */
const ROOT = "811c9dc5";

function renderEditor(text: string, options: { zoom?: ListFold | null; folds?: ListFold[]; zoomable?: boolean } = {}) {
  const onChange = vi.fn<Props["onChangeMarkdown"]>(() => true);
  const onFolds = vi.fn<ListFolds["onChange"]>();
  const onZoom = vi.fn<NonNullable<ListFolds["onZoom"]>>();
  const listFolds: ListFolds = {
    folds: options.folds ?? [], onChange: onFolds, zoom: options.zoom ?? null, fileName: "notes.md",
    ...(options.zoomable === false ? {} : { onZoom }),
  };
  render(<LatticeVisualMarkdownEditor text={text} activePath="notes.md" onChangeMarkdown={onChange} onUndo={() => true} onRedo={() => true} listFolds={listFolds} editable />);
  return { onChange, onFolds, onZoom, get editor() { return surface().editor; } };
}

function textEnd(editor: Editor, text: string) {
  let found = -1;
  editor.state.doc.descendants((node, pos) => {
    if (found < 0 && node.isText && node.text === text) found = pos + text.length;
    return found < 0;
  });
  return found;
}
function caret(editor: Editor, pos: number) {
  act(() => {
    editor.view.focus();
    editor.view.dispatch(editor.state.tr.setSelection(TextSelection.create(editor.state.doc, pos)));
  });
}
/** Press ⌘ plus a key; jsdom is not a Mac, so the engine's Mod is Control. Returns whether the page left the press alone. */
function press(name: string, keyCode: number) {
  let left = false;
  act(() => { left = fireEvent.keyDown(surface(), { key: name, keyCode, ctrlKey: true }); });
  return left;
}
const zoomIn = () => press("]", 221);
const zoomOut = () => press("[", 219);
const key = (name: string, modifiers: { shiftKey?: boolean; ctrlKey?: boolean } = {}) => act(() => { fireEvent.keyDown(surface(), { key: name, ...modifiers }); });
const item = (text: string) => Array.from(surface().querySelectorAll("li")).find((li) => li.querySelector(":scope > p")?.textContent === text) as HTMLElement;
const zoomed = () => listZoomKey.getState(surface().editor.state)?.zoomed ?? null;
const DOC = "- a\n  - a1\n    - x\n  - a2\n- b\n  - b1\n- c\n";

afterEach(() => cleanup());

describe("list zoom", () => {
  it("does nothing where the host gave no onZoom", async () => {
    const { editor, onZoom } = renderEditor(DOC, { zoomable: false });
    await waitFor(() => expect(item("a")).toBeTruthy());
    caret(editor, textEnd(editor, "a"));
    const left = zoomIn();
    expect(left).toBe(true);
    expect(surface().querySelector(".lx-zoom-root")).toBeNull();
    expect(onZoom).not.toHaveBeenCalled();
  });

  it("zoom into the item at the caret on ⌘], showing only its subtree, and tell the host by name without editing the file", async () => {
    const { editor, onZoom, onChange } = renderEditor(DOC);
    await waitFor(() => expect(item("a")).toBeTruthy());
    caret(editor, textEnd(editor, "a1"));
    const left = zoomIn();
    expect(left).toBe(false);
    await waitFor(() => expect(item("a1").classList.contains("lx-zoom-root")).toBe(true));
    expect(item("a").classList.contains("lx-zoom-path")).toBe(true);
    expect(item("a2").classList.contains("lx-zoom-hidden")).toBe(true);
    expect(item("b").classList.contains("lx-zoom-hidden")).toBe(true);
    expect(item("c").classList.contains("lx-zoom-hidden")).toBe(true);
    expect(item("a1").querySelector(":scope > p")?.classList.contains("lx-zoom-title")).toBe(true);
    expect(item("x").classList.contains("lx-zoom-hidden")).toBe(false);
    expect(onZoom).toHaveBeenLastCalledWith({ text: "a1", ancestors: expect.stringMatching(/^[0-9a-f]{8}$/), n: 0 });
    expect(onChange).not.toHaveBeenCalled();
  });

  it("zoom into an item with nothing nested", async () => {
    const { editor } = renderEditor(DOC);
    await waitFor(() => expect(item("c")).toBeTruthy());
    caret(editor, textEnd(editor, "c"));
    zoomIn();
    await waitFor(() => expect(item("c").classList.contains("lx-zoom-root")).toBe(true));
    expect(item("a").classList.contains("lx-zoom-hidden")).toBe(true);
  });

  it("zoom out one level on ⌘[, to the item it was in and then to the whole file, and leave ⌘[ to the app when not zoomed", async () => {
    const { editor, onZoom } = renderEditor(DOC);
    await waitFor(() => expect(item("a")).toBeTruthy());
    expect(zoomOut()).toBe(true);
    caret(editor, textEnd(editor, "x"));
    zoomIn();
    await waitFor(() => expect(item("x").classList.contains("lx-zoom-root")).toBe(true));
    expect(zoomOut()).toBe(false);
    await waitFor(() => expect(item("a1").classList.contains("lx-zoom-root")).toBe(true));
    zoomOut();
    await waitFor(() => expect(item("a").classList.contains("lx-zoom-root")).toBe(true));
    zoomOut();
    await waitFor(() => expect(surface().querySelector(".lx-zoom-root")).toBeNull());
    expect(surface().querySelector(".lx-zoom-hidden")).toBeNull();
    expect(onZoom).toHaveBeenLastCalledWith(null);
    expect(zoomOut()).toBe(true);
  });

  // Reported: the text of the page zoomed into showed only after a short wait. The page is drawn zoomed (or not) in
  // the frame after the press, never faded in from nothing.
  it("draw the page zoomed into and out to at once, with no fade over the editor's text", async () => {
    const { editor } = renderEditor(DOC);
    await waitFor(() => expect(item("a")).toBeTruthy());
    // jsdom has no Web Animations: the spy records each one the page would start on the editor's surface.
    const animate = vi.fn<HTMLElement["animate"]>();
    surface().animate = animate;
    caret(editor, textEnd(editor, "a1"));
    zoomIn();
    await waitFor(() => expect(item("a1").classList.contains("lx-zoom-root")).toBe(true));
    zoomOut();
    await waitFor(() => expect(item("a").classList.contains("lx-zoom-root")).toBe(true));
    zoomOut();
    await waitFor(() => expect(surface().querySelector(".lx-zoom-root")).toBeNull());
    expect(animate).not.toHaveBeenCalled();
  });

  // Reported: a folded item zoomed into came back unfolded once the zoom was left. The zoom draws it open and keeps
  // its fold, so ⌘[ shows it folded again, with the caret from its hidden children at the end of its text.
  it("draw a folded item open while zoomed into it, and folded again on ⌘[ without telling the host of a fold change", async () => {
    const { editor, onFolds } = renderEditor(DOC, { folds: [{ text: "a", ancestors: ROOT, n: 0 }] });
    await waitFor(() => expect(item("a").getAttribute("data-lx-fold")).toBe("folded"));
    caret(editor, textEnd(editor, "a"));
    zoomIn();
    await waitFor(() => expect(item("a").classList.contains("lx-zoom-root")).toBe(true));
    expect(item("a").getAttribute("data-lx-fold")).toBe("open");
    caret(editor, textEnd(editor, "x"));
    zoomOut();
    await waitFor(() => expect(surface().querySelector(".lx-zoom-root")).toBeNull());
    expect(item("a").getAttribute("data-lx-fold")).toBe("folded");
    expect(editor.state.selection.head).toBe(textEnd(editor, "a"));
    expect(onFolds).not.toHaveBeenCalled();
  });

  it("draw breadcrumbs of the file and the items it is in, and step out by pressing one", async () => {
    const { editor } = renderEditor(DOC);
    await waitFor(() => expect(item("a")).toBeTruthy());
    caret(editor, textEnd(editor, "x"));
    zoomIn();
    const crumbs = () => document.querySelector(".lx-md-zoom-crumbs") as HTMLElement;
    await waitFor(() => expect(crumbs()?.hidden).toBe(false));
    expect(Array.from(crumbs().querySelectorAll(".lx-md-zoom-crumb")).map((crumb) => crumb.textContent)).toEqual(["notes.md", "a", "a1", "x"]);
    expect(crumbs().querySelector("[aria-current]")?.textContent).toBe("x");
    fireEvent.click(Array.from(crumbs().querySelectorAll("button")).find((button) => button.textContent === "a")!);
    await waitFor(() => expect(item("a").classList.contains("lx-zoom-root")).toBe(true));
    fireEvent.click(crumbs().querySelector("button")!);
    await waitFor(() => expect(surface().querySelector(".lx-zoom-root")).toBeNull());
    expect(crumbs().hidden).toBe(true);
  });

  it("mark the editor's frame while zoomed, so the heading rail goes", async () => {
    const { editor } = renderEditor(DOC);
    await waitFor(() => expect(item("a")).toBeTruthy());
    const frame = surface().closest(".lx-md-editor")!;
    expect(frame.hasAttribute("data-list-zoomed")).toBe(false);
    caret(editor, textEnd(editor, "b"));
    zoomIn();
    await waitFor(() => expect(frame.hasAttribute("data-list-zoomed")).toBe(true));
  });

  it("make a first child on Enter at the end of the title, whether or not the item has children", async () => {
    const { editor, onChange } = renderEditor(DOC);
    await waitFor(() => expect(item("a")).toBeTruthy());
    caret(editor, textEnd(editor, "c"));
    zoomIn();
    await waitFor(() => expect(item("c").classList.contains("lx-zoom-root")).toBe(true));
    key("Enter");
    await waitFor(() => expect(onChange).toHaveBeenCalled());
    expect(String(onChange.mock.lastCall?.[0])).toBe("- a\n  - a1\n    - x\n  - a2\n- b\n  - b1\n- c\n\n  -\n");
    expect(zoomed()).not.toBeNull();
    expect(editor.state.selection.$from.parent.textContent).toBe("");
    expect(editor.state.selection.$from.depth).toBeGreaterThan(3);
  });

  // Rule, from a reported bug: after Enter at the end of a zoomed title whose item already has children, the list the
  // editor writes opens again as a list. It came back as a "Markdown source" block, the item's styled text and all.
  it("write a first child above the other children that opens again as a list", async () => {
    const tail = " 指出，让 VLM 直接在推理链中生成图像";
    const { editor, onChange } = renderEditor(`- [*Mirage*](https://example.com/mirage)${tail}\n  - 子项\n- b\n`);
    await waitFor(() => expect(item("子项")).toBeTruthy());
    caret(editor, textEnd(editor, tail));
    zoomIn();
    await waitFor(() => expect(item(`Mirage${tail}`).classList.contains("lx-zoom-root")).toBe(true));
    key("Enter");
    await waitFor(() => expect(onChange).toHaveBeenCalled());
    const written = String(onChange.mock.lastCall?.[0]);
    expect(written).toBe(`- [*Mirage*](https://example.com/mirage)${tail}\n\n  -\n  - 子项\n- b\n`);
    cleanup();
    renderEditor(written);
    await waitFor(() => expect(item("子项")).toBeTruthy());
    expect(surface().querySelector(".lx-md-raw")).toBeNull();
    const parent = item(`Mirage${tail}`);
    expect(Array.from(parent.querySelectorAll(":scope > ul > li"), (li) => li.textContent)).toEqual(["", "子项"]);
  });

  it("keep the title where it is on Backspace at its start and Tab", async () => {
    const { editor } = renderEditor(DOC);
    await waitFor(() => expect(item("b")).toBeTruthy());
    caret(editor, textEnd(editor, "b") - 1);
    zoomIn();
    await waitFor(() => expect(item("b").classList.contains("lx-zoom-root")).toBe(true));
    const before = editor.state.doc;
    key("Backspace");
    key("Tab");
    expect(editor.state.doc.eq(before)).toBe(true);
    expect(zoomed()).not.toBeNull();
  });

  // Rule, from a reported bug: Backspace in an empty child of the zoomed item removes only that child and puts the
  // caret at the end of the line above. It lifted the child out of the zoom with the children after it, so the page
  // showed them deleted and the caret jumped to the title.
  it("remove only an empty child on Backspace, keeping the children after it in the zoom and the caret off the title", async () => {
    const { editor, onChange } = renderEditor("- a\n  - a1\n  -\n  - a2\n  - a3\n- b\n");
    await waitFor(() => expect(item("a2")).toBeTruthy());
    caret(editor, textEnd(editor, "a"));
    zoomIn();
    await waitFor(() => expect(item("a").classList.contains("lx-zoom-root")).toBe(true));
    let empty = -1;
    editor.state.doc.descendants((node, pos) => {
      if (empty < 0 && node.type.name === "listItem" && node.textContent === "") empty = pos + 2;
      return empty < 0;
    });
    caret(editor, empty);
    key("Backspace");
    await waitFor(() => expect(onChange).toHaveBeenCalled());
    expect(String(onChange.mock.lastCall?.[0])).toBe("- a\n  - a1\n  - a2\n  - a3\n- b\n");
    expect(editor.state.selection.head).toBe(textEnd(editor, "a1"));
    expect(item("a").classList.contains("lx-zoom-root")).toBe(true);
    expect(item("a").contains(item("a2"))).toBe(true);
    expect(item("a").contains(item("a3"))).toBe(true);
  });

  // Rule, from a reported bug: no key takes a child out of the zoomed item, or moves the zoomed item. Shift-Tab and
  // Backspace lifted a child a level out with the children after it as its own, ⌘⇧↑↓ stepped one into the hidden item
  // beside the zoomed one, and the page showed them gone with the caret on the title. list-zoom.bounded.test.tsx checks
  // the rule over every small outline; these are the cases as they were reported, with where the caret lands.
  describe("at the edge of the zoomed item", () => {
    const EDGE = "- a\n  - a1\n- b\n  - b1\n  - b2\n  - b3\n- c\n  - c1\n";
    const zoomIntoB = async () => {
      const view = renderEditor(EDGE);
      await waitFor(() => expect(item("b")).toBeTruthy());
      caret(view.editor, textEnd(view.editor, "b"));
      zoomIn();
      await waitFor(() => expect(item("b").classList.contains("lx-zoom-root")).toBe(true));
      return view;
    };

    it("leave a child where it is on Shift-Tab, the children after it included", async () => {
      const { editor } = await zoomIntoB();
      const before = editor.state.doc;
      caret(editor, textEnd(editor, "b2"));
      key("Tab", { shiftKey: true });
      expect(editor.state.doc.eq(before)).toBe(true);
      expect(item("b").classList.contains("lx-zoom-root")).toBe(true);
      expect(editor.state.selection.head).toBe(textEnd(editor, "b2"));
    });

    it("leave a child where it is on ⌘⇧↑ at the top of the zoomed item's list and ⌘⇧↓ at its bottom", async () => {
      const { editor } = await zoomIntoB();
      const before = editor.state.doc;
      caret(editor, textEnd(editor, "b1"));
      key("ArrowUp", { ctrlKey: true, shiftKey: true });
      expect(editor.state.doc.eq(before)).toBe(true);
      caret(editor, textEnd(editor, "b3"));
      key("ArrowDown", { ctrlKey: true, shiftKey: true });
      expect(editor.state.doc.eq(before)).toBe(true);
      expect(editor.state.selection.head).toBe(textEnd(editor, "b3"));
    });

    it("leave the zoomed item where it is on Shift-Tab, Tab and ⌘⇧↓ over a selection from the title into a child", async () => {
      const { editor } = await zoomIntoB();
      const before = editor.state.doc;
      const select = () => act(() => {
        editor.view.dispatch(editor.state.tr.setSelection(TextSelection.create(editor.state.doc, textEnd(editor, "b") - 1, textEnd(editor, "b1"))));
      });
      select();
      key("Tab", { shiftKey: true });
      expect(editor.state.doc.eq(before)).toBe(true);
      select();
      key("Tab");
      expect(editor.state.doc.eq(before)).toBe(true);
      select();
      key("ArrowDown", { ctrlKey: true, shiftKey: true });
      expect(editor.state.doc.eq(before)).toBe(true);
    });

    it("lift a grandchild under a task item one level on Shift-Tab, to a child of the zoomed item", async () => {
      const { editor, onChange } = renderEditor("- z\n  - [ ] t\n    - [ ] u\n    - g\n- after\n");
      await waitFor(() => expect(item("z")).toBeTruthy());
      caret(editor, textEnd(editor, "z"));
      zoomIn();
      await waitFor(() => expect(item("z").classList.contains("lx-zoom-root")).toBe(true));
      caret(editor, textEnd(editor, "g"));
      key("Tab", { shiftKey: true });
      await waitFor(() => expect(onChange).toHaveBeenCalled());
      expect(String(onChange.mock.lastCall?.[0])).toBe("- z\n  - [ ] t\n    - [ ] u\n  - g\n- after\n");
      expect(item("z").classList.contains("lx-zoom-root")).toBe(true);
      expect(item("z").contains(item("g"))).toBe(true);
      expect(editor.state.selection.head).toBe(textEnd(editor, "g"));
    });

    it("join a child into the line above on Backspace at its start, keeping the children after it in the zoom", async () => {
      const { editor, onChange } = await zoomIntoB();
      caret(editor, textEnd(editor, "b2") - 2);
      key("Backspace");
      await waitFor(() => expect(onChange).toHaveBeenCalled());
      expect(String(onChange.mock.lastCall?.[0])).toBe("- a\n  - a1\n- b\n  - b1b2\n  - b3\n- c\n  - c1\n");
      expect(editor.state.selection.head).toBe(textEnd(editor, "b1b2") - 2);
      expect(item("b").classList.contains("lx-zoom-root")).toBe(true);
      expect(item("b").contains(item("b3"))).toBe(true);
    });

    it("join the first child into the end of the title on Backspace at its start", async () => {
      const { editor, onChange } = await zoomIntoB();
      caret(editor, textEnd(editor, "b1") - 2);
      key("Backspace");
      await waitFor(() => expect(onChange).toHaveBeenCalled());
      expect(String(onChange.mock.lastCall?.[0])).toBe("- a\n  - a1\n- bb1\n  - b2\n  - b3\n- c\n  - c1\n");
      expect(editor.state.selection.head).toBe(textEnd(editor, "bb1") - 2);
      expect(item("bb1").classList.contains("lx-zoom-root")).toBe(true);
      expect(item("bb1").contains(item("b2"))).toBe(true);
    });

    it("join a child into the last line drawn above it, past a folded sibling's hidden children", async () => {
      const { editor, onChange } = renderEditor("- b\n  - b1\n    - x\n  - b2\n- c\n");
      await waitFor(() => expect(item("b")).toBeTruthy());
      caret(editor, textEnd(editor, "b"));
      zoomIn();
      await waitFor(() => expect(item("b").classList.contains("lx-zoom-root")).toBe(true));
      caret(editor, textEnd(editor, "b1"));
      press(".", 190);
      await waitFor(() => expect(item("b1").getAttribute("data-lx-fold")).toBe("folded"));
      caret(editor, textEnd(editor, "b2") - 2);
      key("Backspace");
      await waitFor(() => expect(onChange).toHaveBeenCalled());
      expect(String(onChange.mock.lastCall?.[0])).toBe("- b\n  - b1b2\n    - x\n- c\n");
    });
  });

  it("leave the zoom for the nearest item left when the zoomed one is deleted", async () => {
    const { editor } = renderEditor(DOC);
    await waitFor(() => expect(item("a1")).toBeTruthy());
    caret(editor, textEnd(editor, "a1"));
    zoomIn();
    await waitFor(() => expect(item("a1").classList.contains("lx-zoom-root")).toBe(true));
    const a1 = item("a1");
    const from = editor.view.posAtDOM(a1, 0) - 1;
    act(() => { editor.view.dispatch(editor.state.tr.delete(from, from + editor.state.doc.nodeAt(from)!.nodeSize)); });
    await waitFor(() => expect(item("a").classList.contains("lx-zoom-root")).toBe(true));
  });

  it("leave the zoom when a jump puts the caret outside it", async () => {
    const { editor, onChange } = renderEditor(DOC);
    await waitFor(() => expect(item("a")).toBeTruthy());
    caret(editor, textEnd(editor, "a"));
    zoomIn();
    await waitFor(() => expect(item("a").classList.contains("lx-zoom-root")).toBe(true));
    caret(editor, textEnd(editor, "b1"));
    await waitFor(() => expect(surface().querySelector(".lx-zoom-root")).toBeNull());
    expect(onChange).not.toHaveBeenCalled();
  });

  it("zoom again into the item the host kept when the file opens", async () => {
    renderEditor(DOC, { zoom: { text: "b", ancestors: ROOT, n: 0 } });
    await waitFor(() => expect(item("b").classList.contains("lx-zoom-root")).toBe(true));
    expect(item("a").classList.contains("lx-zoom-hidden")).toBe(true);
    expect(surface().editor.state.selection.$from.parent.textContent).toBe("b");
  });

  it("drop a kept zoom whose item is no longer there", async () => {
    renderEditor(DOC, { zoom: { text: "gone", ancestors: ROOT, n: 0 } });
    await waitFor(() => expect(item("a")).toBeTruthy());
    expect(surface().querySelector(".lx-zoom-root")).toBeNull();
  });

  it("search only the zoomed item until asked for the whole file", async () => {
    const { editor } = renderEditor("- apple one\n  - apple two\n- apple three\n");
    await waitFor(() => expect(item("apple one")).toBeTruthy());
    caret(editor, textEnd(editor, "apple one"));
    zoomIn();
    await waitFor(() => expect(item("apple one").classList.contains("lx-zoom-root")).toBe(true));
    act(() => { fireEvent.keyDown(surface(), { key: "f", keyCode: 70, ctrlKey: true }); });
    const input = await screen.findByRole("searchbox");
    fireEvent.change(input, { target: { value: "apple" } });
    await waitFor(() => expect(screen.getByRole("status").textContent).toMatch(/ of 2$/));
    fireEvent.click(screen.getByRole("button", { name: "Search the whole file" }));
    await waitFor(() => expect(screen.getByRole("status").textContent).toMatch(/ of 3$/));
  });

  // The captain's "点击空白处新建：进入到一个列表中，点击下面空白的地方应该自动出来一个圆点。要不然每次都得按回车" for a click, and
  // the ask that a drag from the empty space below the text select blocks while zoomed too.
  describe("a press on the empty page below the zoomed item", () => {
    /** jsdom has no layout: the page's blocks drawn from 100 to 160 px down, and the zoomed item filling them. */
    const layOut = (root?: HTMLElement) => {
      for (const block of Array.from(surface().children)) vi.spyOn(block, "getBoundingClientRect").mockReturnValue(new DOMRect(100, 100, 400, 60));
      if (root) vi.spyOn(root, "getBoundingClientRect").mockReturnValue(new DOMRect(100, 100, 400, 60));
    };
    /** Press the empty page at `y`, 300 px across (right of the text column jsdom lays out), and let go there. */
    const click = (y: number) => {
      act(() => { fireEvent.mouseDown(surface(), { button: 0, clientX: 300, clientY: y }); });
      act(() => { fireEvent.pointerUp(window, { button: 0, clientX: 300, clientY: y }); });
    };
    const clickBelow = (root: HTMLElement) => {
      layOut(root);
      click(400);
    };
    const zoomInto = async (text: string, options: Parameters<typeof renderEditor>[1] = {}, doc = DOC) => {
      const view = renderEditor(doc, options);
      await waitFor(() => expect(item("a")).toBeTruthy());
      caret(view.editor, textEnd(view.editor, text));
      zoomIn();
      await waitFor(() => expect(item(text).classList.contains("lx-zoom-root")).toBe(true));
      return view;
    };

    it("starts the first child of an item that has none, in one transaction so one undo takes it away", async () => {
      const { editor, onChange } = await zoomInto("c");
      const changes: number[] = [];
      editor.on("transaction", ({ transaction }) => { if (transaction.docChanged) changes.push(transaction.steps.length); });
      clickBelow(item("c"));
      await waitFor(() => expect(String(onChange.mock.lastCall?.[0])).toBe("- a\n  - a1\n    - x\n  - a2\n- b\n  - b1\n- c\n\n  -\n"));
      expect(editor.state.selection.$from.parent.textContent).toBe("");
      expect(editor.state.selection.$from.depth).toBeGreaterThan(3);
      expect(changes).toHaveLength(1);
      expect(editor.state.doc.childCount).toBe(1);
    });

    it("ends the child list with a new empty child when the last child has text", async () => {
      const { editor, onChange } = await zoomInto("b");
      clickBelow(item("b"));
      await waitFor(() => expect(String(onChange.mock.lastCall?.[0])).toBe("- a\n  - a1\n    - x\n  - a2\n- b\n  - b1\n  -\n- c\n"));
      expect(editor.state.selection.$from.parent.textContent).toBe("");
      expect(zoomed()).not.toBeNull();
    });

    it("puts the caret in the last drawn child when it is already empty, adding nothing", async () => {
      const { editor, onChange } = await zoomInto("b", {}, "- a\n- b\n  - b1\n  -\n- c\n");
      clickBelow(item("b"));
      expect(editor.state.selection.$from.parent.textContent).toBe("");
      expect(editor.state.doc.childCount).toBe(1);
      expect(editor.state.selection.$from.parent.type.name).toBe("paragraph");
      expect(editor.state.selection.$from.node(editor.state.selection.$from.depth - 1).childCount).toBe(1);
      expect(onChange).not.toHaveBeenCalled();
    });

    it("draws a box from there instead when the press drags, selecting the children it crosses and adding none", async () => {
      const { editor, onChange } = await zoomInto("b", {}, "- a\n- b\n  - b1\n  - b2\n- c\n");
      layOut(item("b"));
      vi.spyOn(item("b1"), "getBoundingClientRect").mockReturnValue(new DOMRect(100, 110, 400, 20));
      vi.spyOn(item("b2"), "getBoundingClientRect").mockReturnValue(new DOMRect(100, 135, 400, 20));
      vi.spyOn(surface().parentElement!, "getBoundingClientRect").mockReturnValue(new DOMRect(0, 0, 800, 1000));
      act(() => { fireEvent.mouseDown(surface(), { button: 0, clientX: 300, clientY: 400 }); });
      act(() => { fireEvent.pointerMove(window, { clientX: 290, clientY: 120 }); });
      act(() => { fireEvent.pointerUp(window, { button: 0, clientX: 290, clientY: 120 }); });
      const { selection } = editor.state;
      expect(selection).toBeInstanceOf(BlockSelection);
      expect(selectedBlocks(selection)?.map(({ node }) => node.textContent)).toEqual(["b1", "b2"]);
      expect(onChange).not.toHaveBeenCalled();
      expect(zoomed()).not.toBeNull();
    });

    it("leaves a click beside the item's own rows, and on a page that is not zoomed, without a new child", async () => {
      // The caret such a click puts on the nearest line asks where the point is; jsdom has no layout to tell.
      Object.assign(document, { elementFromPoint: () => null });
      const { editor, onChange } = renderEditor(DOC);
      await waitFor(() => expect(item("a")).toBeTruthy());
      layOut();
      click(400);
      expect(editor.state.doc.textContent).toBe("aa1xa2bb1c");
      expect(onChange).not.toHaveBeenCalled();
      caret(editor, textEnd(editor, "c"));
      zoomIn();
      await waitFor(() => expect(item("c").classList.contains("lx-zoom-root")).toBe(true));
      layOut(item("c"));
      click(130);
      expect(onChange).not.toHaveBeenCalled();
    });
  });
});
