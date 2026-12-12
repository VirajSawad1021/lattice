/**
 * The project's local annotations on the file, which the visual editor marks as the source editor does: each
 * open note's passage in its status colour, its numbered pin before it, its card on hover. A press on a pin
 * opens the note in the Annotations panel, as the source's gutter pin does; a click in the passage only places
 * the caret, so the passage is edited as any text.
 *
 * Host to page (`markdown_host.rs`): `doc:open`'s `annotations`, then `md:annotations { comments }` whenever
 * they change. Page to host: `md:open-annotation { id }`, a pin pressed.
 */
import { useEffect, useMemo, useState } from "react";
import { rangesWithinPreview } from "../../../src/canvas/markdown-preview-sync";
import type { EditorComment } from "../../../src/editor/comments/editor-comment-data";
import { host } from "../shared/host";

/** The file's annotations when it has none, one array so typing keeps it. */
const NO_ANNOTATIONS: EditorComment[] = [];

/**
 * The file's annotations in the body the editor renders, from `start` on, as the canvas rebases its comments
 * (`markdownVisualComments`): one in the front matter, which the editor never shows, is left out. The editor
 * finds a passage whose offsets went stale after an edit again by its quote and context
 * (`resolveCommentAnchor`), as the source does. Keyed on the front matter's end, not the text, as the
 * suggestions are (`overleaf.ts`).
 *
 * Call it before the effect that tells the host the page is ready (`bridge.ready()`): effects run in the order
 * they are declared, so this hook's listeners are in place for the first `doc:open`.
 */
export function useAnnotations(start: number): EditorComment[] {
  const [annotations, setAnnotations] = useState(NO_ANNOTATIONS);
  useEffect(() => {
    const bridge = host();
    const take = (comments: EditorComment[] | undefined) => setAnnotations(comments?.length ? comments : NO_ANNOTATIONS);
    const stops = [
      bridge.on("doc:open", (payload) => take((payload as { annotations?: EditorComment[] }).annotations)),
      bridge.on("md:annotations", (payload) => take((payload as { comments?: EditorComment[] }).comments)),
    ];
    return () => { for (const stop of stops) stop(); };
  }, []);
  return useMemo(() => {
    if (annotations.length === 0) return NO_ANNOTATIONS;
    return rangesWithinPreview(annotations, start, Number.POSITIVE_INFINITY);
  }, [annotations, start]);
}

export const openAnnotation = (id: string) => host().post("md:open-annotation", { id });
