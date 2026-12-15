import { act, cleanup, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { useEffect } from "react";
import { EditorView, type ViewUpdate } from "@codemirror/view";
import { SourceSelectionToolbar } from "./source-selection-toolbar";
import { useSelectionToolbar } from "./use-selection-toolbar";

let view: EditorView | null = null;
/** Where jsdom, which lays out no text, reports the selected text's top. */
let textTop = 100;

afterEach(() => {
  cleanup();
  const host = view?.dom.parentElement;
  view?.destroy();
  host?.remove();
  view = null;
  textTop = 100;
  vi.restoreAllMocks();
});

/** A LaTeX source editor holding "Hello bold world", whose every update goes to `onUpdate`. */
function sourceView(onUpdate: (update: ViewUpdate) => void) {
  const host = document.body.appendChild(document.createElement("div"));
  host.className = "source-editor";
  view = new EditorView({ doc: "Hello bold world", parent: host, extensions: EditorView.updateListener.of(onUpdate) });
  vi.spyOn(host, "getBoundingClientRect").mockReturnValue(new DOMRect(0, 0, 600, 500));
  vi.spyOn(view, "coordsAtPos").mockImplementation(() => ({ left: 100, right: 150, top: textTop, bottom: textTop + 20 }));
  return view;
}

/**
 * The toolbar's part of DocumentCanvas: the source editor's updates go to
 * `follow`, and the toolbar shows while one is placed. It counts its renders.
 */
function Canvas(props: { connect: (follow: (update: ViewUpdate) => void) => void; onRender: () => void }) {
  "use no memo";
  props.onRender();
  const { store, shown, dismiss, follow } = useSelectionToolbar();
  const { connect } = props;
  useEffect(() => connect((update) => follow(update, "main.tex")), [connect, follow]);
  return shown ? (
    <SourceSelectionToolbar
      store={store} sample="bold" editable canProofread={false} documentColors={[]}
      onAction={() => undefined} onDismiss={dismiss}
    />
  ) : null;
}

describe("useSelectionToolbar", () => {
  // Scrolling with a selection held places the toolbar again on each editor
  // update (#777). Held as the canvas's state, each placement rendered the
  // whole canvas, and perf-bench's source-scroll-selected went over its hooks
  // ceiling as the canvas grew.
  it("moves a shown toolbar with its selection on a scroll, rendering the toolbar alone", () => {
    let follow: ((update: ViewUpdate) => void) | null = null;
    let renders = 0;
    const editor = sourceView((update) => follow?.(update));
    render(<Canvas connect={(next) => { follow = next; }} onRender={() => { renders += 1; }} />);

    act(() => editor.dispatch({ selection: { anchor: 6, head: 10 } }));
    const toolbar = screen.getByRole("toolbar", { name: "Format selected LaTeX" });
    // Above the selection: 8px over its top.
    expect(toolbar.style.top).toBe("92px");
    const rendersWhenShown = renders;

    // The scroll's next update finds the selection 40px higher.
    textTop = 60;
    act(() => editor.dispatch({}));
    expect(toolbar.style.top).toBe("52px");
    expect(renders).toBe(rendersWhenShown);
  });
});
