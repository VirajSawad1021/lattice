/**
 * Images and other blocks inside a list item: chosen from the slash menu in the item's text, or an image pasted over
 * selected items, they go into the item, and the file is written so it opens again with them there (spec "Blocks in
 * a list item").
 */
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import type { Node as PmNode } from "@tiptap/pm/model";
import { TextSelection } from "@tiptap/pm/state";
import { Transform } from "@tiptap/pm/transform";
import type { Editor } from "@tiptap/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { VisualMarkdownEditorProps } from "../visual-editor-props";
import { selectBlocks } from "./block-selection";
import { engineSchema } from "./engine-schema";
import { LatticeVisualMarkdownEditor } from "./lattice-visual-editor";
import { openMarkdown, serializeMarkdown, type OpenedMarkdown } from "./markdown-document";

type Props = VisualMarkdownEditorProps;

const schema = engineSchema();
const surface = () => screen.getByRole("textbox", { name: "Markdown document editor" }) as HTMLElement & { editor: Editor };

function renderEditor(props: Partial<Props>) {
  const onChange = vi.fn<Props["onChangeMarkdown"]>(() => true);
  render(<LatticeVisualMarkdownEditor text="" activePath="notes.md" onChangeMarkdown={onChange} onUndo={() => true} onRedo={() => true} {...props} />);
  return { onChange, get editor() { return surface().editor; } };
}

function open(text: string): OpenedMarkdown {
  const opened = openMarkdown(text, schema);
  if ("unavailable" in opened) throw new Error(opened.unavailable);
  return opened;
}

/** A node's blocks by type name, a paragraph holding only an image as `image`. */
const blocksOf = (node: PmNode | null | undefined) => (node?.children ?? []).map((child) =>
  child.type.name === "paragraph" && child.childCount === 1 && child.firstChild!.type.name === "image" ? "image" : child.type.name);

/** Each item of the file's first list, as its blocks. */
const items = (text: string) => open(text).doc.firstChild!.children.map(blocksOf);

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

/** Types `/query` after the first item's text, "Step one", and chooses `option` from the slash menu. */
async function chooseInItem(editor: Editor, query: string, option: RegExp) {
  let end = -1;
  editor.state.doc.descendants((node, pos) => {
    if (end < 0 && node.isText && node.text === "Step one") end = pos + "Step one".length;
    return end < 0;
  });
  act(() => {
    editor.view.focus();
    editor.view.dispatch(editor.state.tr.setSelection(TextSelection.create(editor.state.doc, end)));
  });
  type(editor, ` /${query}`);
  fireEvent.mouseDown(within(await screen.findByRole("listbox", { name: "Slash commands" })).getByRole("option", { name: option }));
}

const lastChange = (onChange: ReturnType<typeof renderEditor>["onChange"]) => String(onChange.mock.lastCall?.[0]);

afterEach(() => cleanup());

describe("the slash menu in a list item", () => {
  it.each([
    ["an image", "image", /^Image/, "", "image"],
    ["code", "code", /Code Block/, "x", "codeBlock"],
    ["a quote", "quote", /^Quote/, "Note", "blockquote"],
    ["a table", "table", /^Table/, "h", "table"],
    ["a separator", "separator", /^Separator/, "", "horizontalRule"],
  ])("puts %s under the item's text, inside the item", async (_label, query, option, typed, block) => {
    const { editor, onChange } = renderEditor({ text: "- Step one\n- Step two" });
    await chooseInItem(editor, query, option);
    if (typed) type(editor, typed);
    expect(blocksOf(editor.state.doc.firstChild?.firstChild).slice(0, 2)).toEqual(["paragraph", block]);
    await waitFor(() => expect(items(lastChange(onChange))).toEqual([["paragraph", block], ["paragraph"]]));
  });

  // The reader takes a component only at the top level, so one written inside the list would turn the list into source.
  it("puts a callout below the list", async () => {
    const { editor, onChange } = renderEditor({ text: "- Step one\n- Step two" });
    await chooseInItem(editor, "callout", /^Callout/);
    await waitFor(() => expect(blocksOf(open(lastChange(onChange)).doc)).toEqual(["bulletList", "latticeComponent"]));
    expect(items(lastChange(onChange))).toEqual([["paragraph"], ["paragraph"]]);
  });

  it("puts an imported image under the item's text", async () => {
    const onImportAsset = vi.fn(async () => "figures/uploaded.png");
    const { editor, onChange } = renderEditor({ text: "- Step one\n- Step two", activePath: "notes/index.md", onImportAsset });
    await chooseInItem(editor, "image", /^Image/);
    fireEvent.change(screen.getByLabelText("Choose image to upload"), { target: { files: [new File(["image"], "plot.png", { type: "image/png" })] } });
    await waitFor(() => expect(lastChange(onChange)).toBe("- Step one\n\n  <img src=\"../figures/uploaded.png\" />\n- Step two"));
  });
});

describe("an image pasted over selected list items", () => {
  // A list holds only items, so the image had no line to stand on after the selection and the paste did nothing.
  it.each([
    ["one item, selected by its grip", 1, "- Step one\n\n  ![](../figures/uploaded.png)\n- Step two\n- Step three"],
    ["two items, selected by a box dragged over them", 2, "- Step one\n- Step two\n\n  ![](../figures/uploaded.png)\n- Step three"],
  ])("goes in at the end of the last of %s, inside it", async (_label, count, expected) => {
    const onImportAsset = vi.fn(async () => "figures/uploaded.png");
    const { editor, onChange } = renderEditor({ text: "- Step one\n- Step two\n- Step three", activePath: "notes/index.md", onImportAsset });
    act(() => {
      const { doc } = editor.state;
      let to = 1;
      for (let index = 0; index < count; index += 1) to += doc.firstChild!.child(index).nodeSize;
      editor.view.focus();
      editor.view.dispatch(editor.state.tr.setSelection(selectBlocks(doc, 1, to)!));
    });
    // A screenshot on the clipboard: the image file alone, with no words beside it.
    const clipboardData = { files: [new File(["image"], "image.png", { type: "image/png" })], items: [], types: ["Files"], getData: () => "" };
    fireEvent.paste(editor.view.dom, { clipboardData });
    await waitFor(() => expect(lastChange(onChange)).toBe(expected));
    expect(onImportAsset).toHaveBeenCalledTimes(1);
  });
});

describe("writing and reading blocks in a list item", () => {
  const image = (src: string) => schema.nodes.paragraph!.create(null, schema.nodes.image!.create({ src, html: true }));

  /** The file after `blocks` are put in the first item of `text`'s first list, right under its text. */
  function withBlocksUnderFirstItemText(text: string, blocks: PmNode[]): string {
    const opened = open(text);
    const at = 2 + opened.doc.firstChild!.firstChild!.firstChild!.nodeSize;
    return serializeMarkdown(new Transform(opened.doc).insert(at, blocks).doc, opened.baseline).text;
  }

  // An image written as `<img>` on a line of its own is an HTML block, which runs on to the next blank line: written
  // tight, the nested list under it would be read as more of that HTML.
  it("writes a blank line between an image written as HTML and a nested list after it", () => {
    const written = withBlocksUnderFirstItemText("- Step one\n  - detail\n- Step two\n", [image("a.png")]);
    expect(written).toBe("- Step one\n\n  <img src=\"a.png\" />\n\n  - detail\n- Step two\n");
    expect(items(written)).toEqual([["paragraph", "image", "bulletList"], ["paragraph"]]);
  });

  // Written tight, `---` right under the item's text would underline it as a heading.
  it("writes a separator under an item's text a blank line below it", () => {
    const written = withBlocksUnderFirstItemText("- Step one\n- Step two\n", [schema.nodes.horizontalRule!.create()]);
    expect(written).toBe("- Step one\n\n  ---\n- Step two\n");
    expect(items(written)).toEqual([["paragraph", "horizontalRule"], ["paragraph"]]);
  });

  // An image chosen in an empty item is that item's text, written as `<img>` on the item's line.
  it("opens an item whose line holds an image written as HTML with that image as its text", () => {
    expect(items("- <img src=\"a.png\" width=\"240\" />\n- Step two\n")).toEqual([["image"], ["paragraph"]]);
  });
});
