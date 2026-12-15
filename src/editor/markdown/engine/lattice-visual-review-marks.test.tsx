/**
 * Comments and tracked changes in the Lattice visual engine (spec R-SRC-5–9):
 * each marked on its passage, a local annotation with its pin, and the card
 * or popover the pointer or focus opens on it. Their composer has its own
 * file.
 *
 * Clean implementation for Lattice; spec: docs/visual-editor-spec.md.
 */
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { TextSelection } from "@tiptap/pm/state";
import type { Editor } from "@tiptap/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { EditorComment } from "../../comments/editor-comment-data";
import type { VisualMarkdownEditorProps } from "../visual-editor-props";
import { LatticeVisualMarkdownEditor } from "./lattice-visual-editor";

type Props = VisualMarkdownEditorProps;

const surface = () => screen.getByRole("textbox", { name: "Markdown document editor" }) as HTMLElement & { editor: Editor };

function renderEditor(given: Partial<Props>) {
  let current: Props = {
    text: "Hello", activePath: "notes.md", onChangeMarkdown: () => true, onUndo: () => true, onRedo: () => true, ...given,
  };
  const view = render(<LatticeVisualMarkdownEditor {...current} />);
  return {
    ...view,
    get editor() { return surface().editor; },
    rerender: (next: Partial<Props>) => {
      current = { ...current, ...next };
      view.rerender(<LatticeVisualMarkdownEditor {...current} />);
    },
  };
}

function select(editor: Editor, from: number, to = from) {
  act(() => {
    editor.view.focus();
    editor.view.dispatch(editor.state.tr.setSelection(TextSelection.create(editor.state.doc, from, to)));
  });
}

const setRect = (element: Element, rect: Partial<DOMRect>) => vi.spyOn(element, "getBoundingClientRect").mockReturnValue({ left: 0, right: 0, top: 0, bottom: 0, width: 0, height: 0, x: 0, y: 0, toJSON: () => ({}), ...rect } as DOMRect);

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
});

describe("comments (R-SRC-5–7, R-SRC-9)", () => {
  const comment = (overrides: Partial<EditorComment> = {}): EditorComment => ({
    id: "c1", path: "notes.md", from: 10, to: 19, quote: "brown fox", prefix: "quick ", suffix: " jumps",
    body: "why this one?", authorId: "ada", authorName: "Ada", resolved: false, replies: [],
    createdAt: "2026-01-01T00:00:00.000Z", updatedAt: "2026-01-01T00:00:00.000Z", ...overrides,
  });

  it.each([true, false])("highlights exactly the quote and previews the thread on hover and focus (editable: %s)", async (editable) => {
    const onEditorCommentClick = vi.fn();
    const { unmount } = renderEditor({
      text: "The quick brown fox jumps.",
      editable,
      editorComments: [
        comment({ replies: [{ id: "r1", authorId: "grace", authorName: "Grace", body: "Because it is the example.", createdAt: "2026-01-02T00:00:00.000Z" }] }),
        comment({ id: "c2", from: 4, to: 9, quote: "quick", prefix: "The ", suffix: " brown", resolved: true }),
      ],
      onEditorCommentClick,
    });
    const mark = await waitFor(() => {
      const element = document.querySelector<HTMLElement>("[data-lx-comment='c1']");
      expect(element).not.toBeNull();
      return element!;
    });
    expect(mark.textContent).toBe("brown fox");
    expect(document.querySelector("[data-lx-comment='c2']")).toBeNull();
    fireEvent.mouseOver(mark);
    const card = await screen.findByRole("tooltip");
    expect(mark).toHaveAttribute("aria-describedby", card.id);
    for (const text of ["Ada", "why this one?", "Grace", "Because it is the example."]) expect(card).toHaveTextContent(text);
    fireEvent.mouseOut(mark, { relatedTarget: card });
    expect(screen.getByRole("tooltip")).toBe(card);
    fireEvent.keyDown(mark, { key: "Escape" });
    expect(screen.queryByRole("tooltip")).toBeNull();
    fireEvent.focusIn(mark);
    await screen.findByRole("tooltip");
    fireEvent.click(mark);
    expect(onEditorCommentClick).toHaveBeenCalledWith("c1");
    expect(screen.queryByRole("tooltip")).toBeNull();
    fireEvent.mouseOver(mark);
    await screen.findByRole("tooltip");
    fireEvent.scroll(document);
    expect(screen.queryByRole("tooltip")).toBeNull();
    fireEvent.focusIn(mark);
    await screen.findByRole("tooltip");
    unmount();
    expect(screen.queryByRole("tooltip")).toBeNull();
  });

  // Asked for: a Markdown file's annotations shown in its visual editor as the source shows them, each with its pin.
  it("pins a local annotation before its passage in its status colour, and a press on the pin opens the note", async () => {
    const onOpenAnnotation = vi.fn();
    const onEditorCommentClick = vi.fn();
    renderEditor({
      text: "The quick brown fox jumps.",
      editorComments: [
        comment({ number: 3, revision: { round: 1, state: "proposed" } }),
        comment({ id: "overleaf:t1", from: 20, to: 25, quote: "jumps", prefix: "fox ", suffix: "." }),
      ],
      onEditorCommentClick,
      onOpenAnnotation,
    });
    const mark = await waitFor(() => {
      const element = document.querySelector<HTMLElement>("[data-lx-comment='c1']");
      expect(element).not.toBeNull();
      return element!;
    });
    expect(mark).toHaveClass("is-annotation");
    expect(mark).toHaveAttribute("data-annotation-status", "proposed");
    const pin = document.querySelector<HTMLElement>("[data-lx-comment-pin='c1']")!;
    expect(pin.textContent).toBe("3");
    expect(pin.querySelector(".annotation-pin")).toHaveAttribute("data-annotation-status", "proposed");
    expect(mark.contains(pin)).toBe(false);
    expect(pin.compareDocumentPosition(mark) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    // An Overleaf thread has no number, so no pin.
    expect(document.querySelector("[data-lx-comment='overleaf:t1']")).not.toHaveClass("is-annotation");
    expect(document.querySelector("[data-lx-comment-pin='overleaf:t1']")).toBeNull();

    fireEvent.mouseOver(pin);
    expect(await screen.findByRole("tooltip")).toHaveTextContent("why this one?");
    fireEvent.click(mark);
    expect(onEditorCommentClick).toHaveBeenCalledWith("c1");
    expect(onOpenAnnotation).not.toHaveBeenCalled();
    fireEvent.click(pin);
    expect(onOpenAnnotation).toHaveBeenCalledWith("c1");
    expect(onEditorCommentClick).toHaveBeenCalledTimes(1);
  });

  // Asked for: an annotation's card, shown on hover, can be reached by moving the pointer up from its passage to it.
  it("keeps an annotation's card while the pointer crosses the gap from the passage to it, and closes it off that way", async () => {
    renderEditor({ text: "The quick brown fox jumps.", editorComments: [comment({ number: 3 })] });
    const mark = await waitFor(() => {
      const element = document.querySelector<HTMLElement>("[data-lx-comment='c1']");
      expect(element).not.toBeNull();
      return element!;
    });
    setRect(document.querySelector("[data-lx-comment-pin='c1']")!, { left: 84, right: 98, top: 100, bottom: 120, width: 14, height: 20 });
    setRect(mark, { left: 100, right: 170, top: 100, bottom: 120, width: 70, height: 20 });
    fireEvent.mouseOver(mark);
    const card = await screen.findByRole("tooltip");
    setRect(card, { left: 40, right: 240, top: 50, bottom: 94, width: 200, height: 44 });
    // Up off the passage onto the line it is in, through the gap, and onto the card.
    fireEvent.mouseOut(mark, { relatedTarget: mark.parentElement });
    fireEvent.pointerMove(window, { clientX: 160, clientY: 97 });
    fireEvent.pointerMove(window, { clientX: 160, clientY: 80 });
    expect(screen.getByRole("tooltip")).toBe(card);
    fireEvent.pointerMove(window, { clientX: 400, clientY: 300 });
    await waitFor(() => expect(screen.queryByRole("tooltip")).toBeNull());

    fireEvent.mouseOver(mark);
    await screen.findByRole("tooltip");
    fireEvent.mouseOut(mark, { relatedTarget: null });
    await waitFor(() => expect(screen.queryByRole("tooltip")).toBeNull());
  });

  it("offers only Comment in a read-only document", async () => {
    const { editor } = renderEditor({ editable: false, onCreateComment: vi.fn() });
    expect(surface()).toHaveAttribute("contenteditable", "false");
    select(editor, 1, 6);
    expect(await screen.findByRole("button", { name: "Comment" })).toBeEnabled();
    expect(screen.queryByRole("button", { name: "Bold" })).toBeNull();
    expect(screen.queryByRole("button", { name: "Block type" })).toBeNull();
  });
});

describe("tracked changes (R-SRC-8)", () => {
  const suggestion = (id: string, overrides: object = {}) => ({ id, position: 1, text: "ell", deletion: false, userId: "ada", timestamp: null, hue: 210, ...overrides });
  const actions = () => ({ authorName: vi.fn(() => "Ada"), canAct: vi.fn(() => true), onAccept: vi.fn(), onReject: vi.fn() });
  const change = (id: string) => document.querySelector<HTMLElement>(`[data-lx-change='${id}']`);

  it("highlights an insertion and offers Accept and Reject", async () => {
    const insertion = suggestion("s1");
    const trackActions = actions();
    renderEditor({ overleafChanges: [insertion], overleafTrackChangeActions: trackActions });
    await waitFor(() => expect(change("s1")).toHaveTextContent("ell"));
    expect(change("s1")).toHaveClass("is-insert");
    fireEvent.mouseOver(change("s1")!);
    const popover = await screen.findByRole("dialog", { name: "Suggested change" });
    expect(popover).toHaveTextContent("Ada");
    fireEvent.mouseOver(change("s1")!.parentElement!);
    expect(screen.getByRole("dialog", { name: "Suggested change" })).toBe(popover);
    fireEvent.click(within(popover).getByRole("button", { name: "Accept" }));
    expect(trackActions.onAccept).toHaveBeenCalledWith(insertion);
    fireEvent.mouseOver(change("s1")!);
    fireEvent.click(await screen.findByRole("button", { name: "Reject" }));
    expect(trackActions.onReject).toHaveBeenCalledWith(insertion);
  });

  it("survives the pointer crossing to it, and holds focus when opened from the keyboard", async () => {
    renderEditor({ overleafChanges: [suggestion("s2")], overleafTrackChangeActions: actions() });
    const mark = await waitFor(() => {
      expect(change("s2")).not.toBeNull();
      return change("s2")!;
    });
    setRect(mark, { left: 100, right: 150, top: 100, bottom: 120 });
    fireEvent.mouseOver(mark);
    const popover = await screen.findByRole("dialog", { name: "Suggested change" });
    setRect(popover, { left: 100, right: 280, top: 60, bottom: 90 });
    fireEvent.pointerMove(window, { clientX: 110, clientY: 95 });
    expect(popover).toBeInTheDocument();
    fireEvent.pointerMove(window, { clientX: 1000, clientY: 1000 });
    await waitFor(() => expect(popover).not.toBeInTheDocument());
    act(() => change("s2")!.focus());
    fireEvent.keyDown(change("s2")!, { key: "Enter" });
    const accept = await screen.findByRole("button", { name: "Accept" });
    await waitFor(() => expect(accept).toHaveFocus());
    fireEvent.pointerMove(window, { clientX: 1000, clientY: 1000 });
    expect(accept).toBeInTheDocument();
    fireEvent.keyDown(accept, { key: "Escape" });
    await waitFor(() => expect(screen.queryByRole("dialog", { name: "Suggested change" })).toBeNull());
    expect(change("s2")).toHaveFocus();
  });

  it("shows removed text at its place", async () => {
    renderEditor({ overleafChanges: [suggestion("d1", { text: "removed", deletion: true })], overleafTrackChangeActions: actions() });
    await waitFor(() => expect(change("d1")).toHaveTextContent("removed"));
    expect(change("d1")).toHaveClass("is-delete");
    expect(change("d1")!.parentElement).toHaveTextContent("Hremovedello");
  });

  it("acts on the latest suggestion after canonical text moved it", async () => {
    const first = suggestion("s3", { text: "irs" });
    const moved = { ...first, position: 2, text: "con" };
    const trackActions = actions();
    const { rerender } = renderEditor({ text: "First", overleafChanges: [first], overleafTrackChangeActions: trackActions });
    await waitFor(() => expect(change("s3")).toHaveTextContent("irs"));
    rerender({ text: "Second", overleafChanges: [moved] });
    await waitFor(() => expect(change("s3")).toHaveTextContent("con"));
    fireEvent.mouseOver(change("s3")!);
    fireEvent.click(await screen.findByRole("button", { name: "Reject" }));
    expect(trackActions.onReject).toHaveBeenCalledWith(moved);
  });
});
