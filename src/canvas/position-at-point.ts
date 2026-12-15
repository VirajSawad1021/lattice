import type { EditorView } from "@codemirror/view";

/** The document position under a screen point, or null while CodeMirror has no layout to answer from. */
export function positionAtPoint(view: EditorView, point: { x: number; y: number }): number | null {
  try {
    return view.posAtCoords(point);
  } catch {
    return null;
  }
}
