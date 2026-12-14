/**
 * Styles chosen in a list item keep it in its list, at its level (spec "Styles in a list item"), from the ask: in a
 * second-level bullet item, a box from the slash menu made the item a checklist of its own, Enter after it went on
 * with boxes, and a heading or another list kind moved the item out to the first level. An image chosen there was
 * asked for too.
 */
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import type { Node as PmNode } from "@tiptap/pm/model";
import { TextSelection } from "@tiptap/pm/state";
import type { Editor } from "@tiptap/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { VisualMarkdownEditorProps } from "../visual-editor-props";
import { engineSchema } from "./engine-schema";
import { LatticeVisualMarkdownEditor } from "./lattice-visual-editor";
import { openMarkdown } from "./markdown-document";

type Props = VisualMarkdownEditorProps;

const schema = engineSchema();
const surface = () => screen.getByRole("textbox", { name: "Markdown document editor" }) as HTMLElement & { editor: Editor };

function renderEditor(props: Partial<Props>) {
  const onChange = vi.fn<Props["onChangeMarkdown"]>(() => true);
  render(<LatticeVisualMarkdownEditor text="" activePath="notes.md" onChangeMarkdown={onChange} onUndo={() => true} onRedo={() => true} {...props} />);
  return { onChange, get editor() { return surface().editor; } };
}

const lastChange = (onChange: ReturnType<typeof renderEditor>["onChange"]) => String(onChange.mock.lastCall?.[0]);

/** The position of the text node reading `text`. */
function textPos(editor: Editor, text: string): number {
  let found = -1;
  editor.state.doc.descendants((node, pos) => {
    if (found < 0 && node.isText && node.text === text) found = pos;
    return found < 0;
  });
  return found;
}

function select(editor: Editor, from: number, to = from) {
  act(() => {
    editor.view.focus();
    editor.view.dispatch(editor.state.tr.setSelection(TextSelection.create(editor.state.doc, from, to)));
  });
}

/** Routes typed text through handleTextInput like the DOM input path, so the slash menu opens. */
function type(editor: Editor, text: string) {
  act(() => {
    for (const piece of text) {
      const { from, to } = editor.state.selection;
      const insert = () => editor.state.tr.insertText(piece, from, to);
      if (!editor.view.someProp("handleTextInput", (handle) => handle(editor.view, from, to, piece, insert))) editor.view.dispatch(insert());
    }
  });
}

const press = (key: string) => act(() => { fireEvent.keyDown(surface(), { key }); });

/** From the end of "Parent", the first item: Enter, then Tab, as a second-level item is started. */
function startSecondLevel(editor: Editor) {
  select(editor, textPos(editor, "Parent") + "Parent".length);
  press("Enter");
  press("Tab");
}

async function chooseSlash(editor: Editor, query: string, option: RegExp) {
  type(editor, `/${query}`);
  fireEvent.mouseDown(within(await screen.findByRole("listbox", { name: "Slash commands" })).getByRole("option", { name: option }));
}

/** Selects `text` and chooses `type` from the selection toolbar's block type menu. */
async function chooseBlockType(editor: Editor, text: string, type: string) {
  const at = textPos(editor, text);
  select(editor, at, at + text.length);
  fireEvent.pointerDown(await screen.findByRole("button", { name: "Block type" }), { button: 0, ctrlKey: false, pointerType: "mouse" });
  fireEvent.click(within(await screen.findByRole("menu")).getByRole("menuitem", { name: type }));
}

/** A node's blocks by type name, a paragraph holding only an image as `image`. */
const blocksOf = (node: PmNode) => node.children.map((child) =>
  child.type.name === "paragraph" && child.childCount === 1 && child.firstChild!.type.name === "image" ? "image" : child.type.name);

afterEach(() => cleanup());

describe("a box chosen in a second-level item", () => {
  // Its bullet beside the box is task-item-row.test.tsx's.
  it("keeps the item at the second level, with a box", async () => {
    const { editor, onChange } = renderEditor({ text: "- Parent\n" });
    startSecondLevel(editor);
    await chooseSlash(editor, "todo", /^Task List/);
    type(editor, "Step");
    await waitFor(() => expect(lastChange(onChange)).toBe("- Parent\n  - [ ] Step\n"));
  });

  it("goes on with a plain item at the same level after Enter", async () => {
    const { editor, onChange } = renderEditor({ text: "- Parent\n  - [ ] Step\n" });
    select(editor, textPos(editor, "Step") + "Step".length);
    press("Enter");
    type(editor, "Next");
    await waitFor(() => expect(lastChange(onChange)).toBe("- Parent\n  - [ ] Step\n  - Next\n"));
  });

  // A checklist of its own goes on with boxes, as checklists do.
  it("goes on with a box after Enter in a checklist of its own", async () => {
    const { editor, onChange } = renderEditor({ text: "- [ ] Step\n" });
    select(editor, textPos(editor, "Step") + "Step".length);
    press("Enter");
    type(editor, "Next");
    await waitFor(() => expect(lastChange(onChange)).toBe("- [ ] Step\n- [ ] Next\n"));
  });

  it("leaves the second level with its box taken away by Bullet List", async () => {
    const { editor, onChange } = renderEditor({ text: "- Parent\n  - [ ] Step\n" });
    await chooseBlockType(editor, "Step", "Bullet List");
    await waitFor(() => expect(lastChange(onChange)).toBe("- Parent\n  - Step\n"));
  });
});

describe("another style chosen in a second-level item", () => {
  it("keeps a heading from the slash menu at the second level", async () => {
    const { editor, onChange } = renderEditor({ text: "- Parent\n" });
    startSecondLevel(editor);
    await chooseSlash(editor, "h2", /^Heading 2/);
    type(editor, "Methods");
    await waitFor(() => expect(lastChange(onChange)).toBe("- Parent\n  - ## Methods\n"));
  });

  it("makes the item's text a heading from the toolbar, and plain text again from Text", async () => {
    const { editor, onChange } = renderEditor({ text: "- Parent\n  - Methods\n" });
    await chooseBlockType(editor, "Methods", "Heading 2");
    await waitFor(() => expect(lastChange(onChange)).toBe("- Parent\n  - ## Methods\n"));
    await chooseBlockType(editor, "Methods", "Text");
    await waitFor(() => expect(lastChange(onChange)).toBe("- Parent\n  - Methods\n"));
  });

  // The editor's own command lifted an item out one level when its list already had the kind chosen.
  it("leaves the item where it is when Bullet List is chosen in a bullet list", async () => {
    const { editor } = renderEditor({ text: "- Parent\n  - Step\n" });
    const depth = editor.state.doc.resolve(textPos(editor, "Step")).depth;
    await chooseBlockType(editor, "Step", "Bullet List");
    expect(editor.state.doc.resolve(textPos(editor, "Step")).depth).toBe(depth);
  });

  it("numbers the second level from Ordered List, keeping it there", async () => {
    const { editor, onChange } = renderEditor({ text: "- Parent\n  - [ ] Step\n" });
    await chooseBlockType(editor, "Step", "Ordered List");
    await waitFor(() => expect(lastChange(onChange)).toBe("- Parent\n  1. Step\n"));
  });

  it("puts an imported image under the second-level item's text, inside that item", async () => {
    const onImportAsset = vi.fn(async () => "figures/uploaded.png");
    const { editor, onChange } = renderEditor({ text: "- Parent\n  - Step one\n", activePath: "notes/index.md", onImportAsset });
    select(editor, textPos(editor, "Step one") + "Step one".length);
    type(editor, " ");
    await chooseSlash(editor, "image", /^Image/);
    fireEvent.change(screen.getByLabelText("Choose image to upload"), { target: { files: [new File(["image"], "plot.png", { type: "image/png" })] } });
    await waitFor(() => expect(lastChange(onChange)).toContain("uploaded.png"));
    const opened = openMarkdown(lastChange(onChange), schema);
    if ("unavailable" in opened) throw new Error(opened.unavailable);
    const parent = opened.doc.firstChild!.firstChild!;
    expect(blocksOf(parent)).toEqual(["paragraph", "bulletList"]);
    expect(blocksOf(parent.lastChild!.firstChild!)).toEqual(["paragraph", "image"]);
  });
});
