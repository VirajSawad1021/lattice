/**
 * Intent: Pinyin "abc" + Return in a list item left "abcabc" in the Mac app (a
 * trace of WebKit's calls showed the marked text kept and the final text
 * inserted after it); the commit leaves only the final text.
 */
import { act, cleanup, render, screen } from "@testing-library/react";
import type { Editor } from "@tiptap/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { LatticeVisualMarkdownEditor } from "./lattice-visual-editor";

vi.mock("@tauri-apps/api/core", async (importOriginal) => ({ ...(await importOriginal<typeof import("@tauri-apps/api/core")>()), invoke: vi.fn() }));

const surface = () => screen.getByRole("textbox", { name: "Markdown document editor" }) as HTMLElement & { editor: Editor };
const text = () => surface().editor.state.doc.textContent;
const fire = (type: string, data = "") => act(() => { surface().dispatchEvent(new CompositionEvent(type, { bubbles: true, data })); });

/** One composition at the end of "x": the marked text typed, then what WebKit leaves in the document at the commit. */
async function compose(marked: string, committed: string, inDocument: string, after = "", before = "x") {
  render(<LatticeVisualMarkdownEditor text={before + after} activePath="notes.md" onChangeMarkdown={() => true} onUndo={() => true} onRedo={() => true} />);
  const { editor } = surface();
  act(() => { editor.commands.setTextSelection(1 + before.length); });
  const at = editor.state.selection.from;
  fire("compositionstart");
  fire("compositionupdate", marked);
  act(() => { editor.view.dispatch(editor.state.tr.insertText(marked, at).setMeta("composition", 1)); });
  act(() => { editor.view.dispatch(editor.state.tr.insertText(inDocument.slice(marked.length), at + marked.length).setMeta("composition", 1)); });
  fire("compositionend", committed);
  await act(async () => { await vi.advanceTimersByTimeAsync(100); });
}

beforeEach(() => vi.useFakeTimers());
afterEach(() => {
  cleanup();
  vi.useRealTimers();
});

describe("a composition WebKit commits twice", () => {
  it("keeps one abc when the marked abc stays beside the committed abc", async () => {
    await compose("abc", "abc", "abcabc");
    expect(text()).toBe("xabc");
  });

  it("drops the pinyin left beside the committed Chinese", async () => {
    await compose("nihao", "你好", "nihao你好");
    expect(text()).toBe("x你好");
  });

  it("leaves a single commit as it is", async () => {
    await compose("abc", "abc", "abc");
    expect(text()).toBe("xabc");
  });

  it("leaves identical text typed after the caret", async () => {
    await compose("abc", "abc", "abc", "abc");
    expect(text()).toBe("xabcabc");
  });

  it("leaves a committed text that repeats its own letters", async () => {
    await compose("abcabc", "abcabc", "abcabc");
    expect(text()).toBe("xabcabc");
  });
});
