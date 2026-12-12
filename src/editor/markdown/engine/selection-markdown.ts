/**
 * The selection as the Markdown it was written as (R-SRC-12), which the host
 * hears as `onSelectionMarkdown`: selected top-level blocks are their whole
 * source, from the first's start to the last's end (block-selection.ts), a
 * range the source between its ends, and where neither has an exact place in
 * the source, its text.
 *
 * Clean implementation for Lattice; spec: docs/visual-editor-spec.md.
 */
import { NodeSelection, type EditorState } from "@tiptap/pm/state";
import { BlockSelection } from "./block-selection";
import type { SourceMap } from "./source-map";

/**
 * `mapOf` is asked only for a selection that is not empty: a source map is
 * rebuilt for each new document, and a caret is all a keystroke leaves.
 */
export function selectionMarkdown(state: EditorState, mapOf: () => SourceMap | null): string {
  const { selection, doc } = state;
  if (selection.empty) return "";
  const map = mapOf();
  if (map && (selection instanceof NodeSelection || selection instanceof BlockSelection) && selection.$from.depth === 0) {
    const first = map.blockRange(selection.$from.index(0));
    const last = map.blockRange(selection.$to.index(0) - 1);
    if (first && last) return map.text.slice(first.from, last.to);
  }
  const from = map?.positionToOffset(selection.from);
  const to = map?.positionToOffset(selection.to, "before");
  if (map && from != null && to != null && to > from) return map.text.slice(from, to);
  return doc.textBetween(selection.from, selection.to, "\n\n", " ");
}
