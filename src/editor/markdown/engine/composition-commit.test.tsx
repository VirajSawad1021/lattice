/**
 * Intent: Pinyin "abc" + Return in a list item left "abcabc" in the Mac app (a
 * trace of WebKit's calls showed the marked text kept and the final text
 * inserted after it); the commit leaves only the final text. With Sogou Pinyin
 * the repair then showed "abcabc" for a moment before one copy vanished, so the
 * repair lands before the commit's task ends, ahead of the next paint.
 */
import { act, cleanup, render, screen } from "@testing-library/react";
import type { Editor } from "@tiptap/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { LatticeVisualMarkdownEditor } from "./lattice-visual-editor";

vi.mock("@tauri-apps/api/core", async (importOriginal) => ({ ...(await importOriginal<typeof import("@tauri-apps/api/core")>()), invoke: vi.fn() }));

const surface = () => screen.getByRole("textbox", { name: "Markdown document editor" }) as HTMLElement & { editor: Editor };
const text = () => surface().editor.state.doc.textContent;
const fire = (type: string, data = "") => act(() => { surface().dispatchEvent(new CompositionEvent(type, { bubbles: true, data })); });
/** ProseMirror reading text the input method put in the page. */
const read = (inserted: string, at: number) => act(() => {
  const { view } = surface().editor;
  view.dispatch(view.state.tr.insertText(inserted, at).setMeta("composition", 1));
});
/** The end of the commit's task: its microtasks run and no timer fires, so the browser has not painted since the commit. */
const endTask = () => act(async () => { await Promise.resolve(); });
const settle = () => act(async () => { await vi.advanceTimersByTimeAsync(100); });

/**
 * One composition after the "x" a document starts with: the marked text typed,
 * then what WebKit leaves in the document at the commit. ProseMirror reads the
 * commit before `compositionend`, as WebKit's `input` event lets it, or after
 * it when `late` (DOM changes still pending at `compositionend`). Returns as
 * the commit's task ends.
 */
async function compose(marked: string, committed: string, inDocument: string, { after = "", late = false } = {}) {
  const before = "x";
  render(<LatticeVisualMarkdownEditor text={before + after} activePath="notes.md" onChangeMarkdown={() => true} onUndo={() => true} onRedo={() => true} />);
  const { editor } = surface();
  act(() => { editor.commands.setTextSelection(1 + before.length); });
  const at = editor.state.selection.from;
  fire("compositionstart");
  fire("compositionupdate", marked);
  read(marked, at);
  if (!late) read(inDocument.slice(marked.length), at + marked.length);
  fire("compositionend", committed);
  await endTask();
  if (late) read(inDocument.slice(marked.length), at + marked.length);
}

beforeEach(() => vi.useFakeTimers());
afterEach(() => {
  cleanup();
  vi.useRealTimers();
});

describe("a composition WebKit commits twice", () => {
  it("keeps one abc, before the browser paints, when the marked abc stays beside the committed abc", async () => {
    await compose("abc", "abc", "abcabc");
    expect(text()).toBe("xabc");
  });

  it("drops the pinyin left beside the committed Chinese", async () => {
    await compose("nihao", "你好", "nihao你好");
    expect(text()).toBe("x你好");
  });

  it("drops the second copy in the update that reads a commit after compositionend", async () => {
    await compose("abc", "abc", "abcabc", { late: true });
    expect(text()).toBe("xabc");
  });

  it("leaves a single commit as it is", async () => {
    await compose("abc", "abc", "abc");
    await settle();
    expect(text()).toBe("xabc");
  });

  it("leaves identical text typed after the caret", async () => {
    await compose("abc", "abc", "abc", { after: "abc" });
    await settle();
    expect(text()).toBe("xabcabc");
  });

  it("leaves a committed text that repeats its own letters", async () => {
    await compose("abcabc", "abcabc", "abcabc");
    await settle();
    expect(text()).toBe("xabcabc");
  });

  it("leaves the same letters typed or pasted right after a clean commit", async () => {
    await compose("abc", "abc", "abc");
    act(() => {
      const { view } = surface().editor;
      view.dispatch(view.state.tr.insertText("abc"));
    });
    await settle();
    expect(text()).toBe("xabcabc");
  });
});
