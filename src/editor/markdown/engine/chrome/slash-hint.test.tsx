/**
 * The slash menu's hint (slash-hint.ts, spec R-CHR-1). The ask: a new, empty
 * line in a Markdown document shows "Type / for commands…" in grey, the slash
 * drawn as a key, and the hint goes as soon as anything is typed.
 *
 * Clean implementation for Lattice; spec: docs/visual-editor-spec.md.
 */
import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { TextSelection } from "@tiptap/pm/state";
import type { Editor } from "@tiptap/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { activateAppLocale } from "../../../../i18n";
import { LatticeVisualMarkdownEditor } from "../lattice-visual-editor";

const invoke = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", async (importOriginal) => ({ ...(await importOriginal<typeof import("@tauri-apps/api/core")>()), invoke }));

const surface = () => screen.getByRole("textbox", { name: /Markdown document editor|Markdown 文档编辑器/ }) as HTMLElement & { editor: Editor };
const hint = () => document.querySelector<HTMLElement>(".lx-md-slash-hint")!;

afterEach(async () => {
  cleanup();
  vi.restoreAllMocks();
  await activateAppLocale("en");
});

/** The editor on `text`, focused, its caret at the end, with a paragraph's type and a caret line jsdom cannot lay out. */
function renderAtEnd(text: string) {
  render(<LatticeVisualMarkdownEditor text={text} activePath="notes.md" onChangeMarkdown={() => true} onUndo={() => true} onRedo={() => true} />);
  const { editor } = surface();
  const computed = window.getComputedStyle.bind(window);
  vi.spyOn(window, "getComputedStyle").mockImplementation((element) => {
    const style = computed(element);
    if (element instanceof HTMLElement && element.matches("p")) Object.assign(style, { fontSize: "16px", lineHeight: "27px" });
    return style;
  });
  vi.spyOn(editor.view, "coordsAtPos").mockImplementation(() => ({ left: 40, right: 41, top: 100, bottom: 120 }));
  vi.spyOn(document, "hasFocus").mockReturnValue(true);
  act(() => {
    editor.view.focus();
    editor.view.dispatch(editor.state.tr.setSelection(TextSelection.atEnd(editor.state.doc)));
  });
  return editor;
}

const pressEnter = () => fireEvent.keyDown(surface(), { key: "Enter", code: "Enter", keyCode: 13 });
const nextFrame = () => act(() => new Promise<void>((resolve) => {
  requestAnimationFrame(() => resolve());
}));

describe("the slash menu's hint", () => {
  it("shows on the new line Enter starts, the slash as a key, and goes at the first character typed", async () => {
    const editor = renderAtEnd("Body text");
    expect(hint().hidden).toBe(true);
    pressEnter();
    await waitFor(() => expect(hint().hidden).toBe(false));
    expect(hint()).toHaveTextContent("Type / for commands…");
    expect(hint().querySelector("kbd")).toHaveTextContent(/^\/$/);
    // On the caret's line: its 27px line centred on the 100–120 line the caret marks.
    expect(hint().style.transform).toBe("translate(40px, 96.5px)");
    expect(hint().style.lineHeight).toBe("27px");
    act(() => {
      editor.view.dispatch(editor.state.tr.insertText("a"));
    });
    expect(hint().hidden).toBe(true);
  });

  it("stays off a list item's new line and a surface without focus", async () => {
    const editor = renderAtEnd("- item\n\nAfter");
    // The caret after "item": the list, its item and the item's text open before it.
    act(() => {
      editor.view.dispatch(editor.state.tr.setSelection(TextSelection.create(editor.state.doc, 3 + "item".length)));
    });
    pressEnter();
    expect(editor.state.selection.$from.node(-1).type.name).toBe("listItem");
    expect(editor.state.selection.$from.parent.content.size).toBe(0);
    await nextFrame();
    expect(hint().hidden).toBe(true);
    // A plain line's new line in the same document does show it.
    act(() => {
      editor.view.dispatch(editor.state.tr.setSelection(TextSelection.atEnd(editor.state.doc)));
    });
    pressEnter();
    await waitFor(() => expect(hint().hidden).toBe(false));
    act(() => editor.view.dom.blur());
    expect(hint().hidden).toBe(true);
  });

  it("gives way while an input method composes on the empty line", async () => {
    const editor = renderAtEnd("Body text");
    pressEnter();
    await waitFor(() => expect(hint().hidden).toBe(false));
    act(() => {
      surface().dispatchEvent(new CompositionEvent("compositionstart", { bubbles: true }));
    });
    expect(hint().hidden).toBe(true);
    // The writer cancels the composition: the line is empty again.
    act(() => {
      surface().dispatchEvent(new CompositionEvent("compositionend", { bubbles: true }));
    });
    await waitFor(() => expect(hint().hidden).toBe(false));
    expect(editor.state.selection.$from.parent.content.size).toBe(0);
  });

  it("reads in Chinese, and follows the interface language while shown", async () => {
    renderAtEnd("Body text");
    pressEnter();
    await waitFor(() => expect(hint().hidden).toBe(false));
    await act(() => activateAppLocale("zh-CN"));
    expect(hint()).toHaveTextContent("输入 / 打开插入菜单…");
    expect(hint().querySelector("kbd")).toHaveTextContent(/^\/$/);
  });
});
