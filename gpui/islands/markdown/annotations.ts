/**
 * The project's local annotations on the file, which the visual editor marks as the source editor does: each
 * open note's passage in its status colour, its numbered pin before it, its card on hover. A press on a pin
 * opens the note in the Annotations panel, as the source's gutter pin does; a click in the passage only places
 * the caret, so the passage is edited as any text.
 *
 * A selection is annotated in the page itself, since the app cannot draw over it: the selection toolbar's
 * Annotate, or the app's Annotate selection, opens the source's note form there (`useAnnotationComposer`).
 *
 * Host to page (`markdown_host.rs`): `doc:open`'s `annotations`, then `md:annotations { comments }` whenever
 * they change; `md:annotate-selection`, the app's Annotate selection. Page to host: `md:open-annotation { id }`,
 * a pin pressed; `md:annotate (request) { from, to, quote, body, intent, revise } → saved`, a note to add.
 */
import { useEffect, useMemo, useRef, useState, type RefObject } from "react";
import { markdownFrontmatterEnd } from "../../../src/app-utils";
import { rangesWithinPreview } from "../../../src/canvas/markdown-preview-sync";
import type { EditorComment } from "../../../src/editor/comments/editor-comment-data";
import type { VisualAnnotationComposer, VisualMarkdownEditorProps } from "../../../src/editor/markdown/visual-editor-props";
import { baseName } from "../../../src/lib/base-name";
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

/**
 * The visual editor's Annotate for the file at `path` (whose whole text `source` holds): the source's note
 * form, opened on the selection by the toolbar or by the app's Annotate selection, each of which counts one
 * `request`. Save sends the note to the app (`md:annotate`) with its range in the whole file, front matter
 * included, and the passage it quotes; the app adds it on its own text, refusing it when that passage is no
 * longer there, and asks the agent about it when `revise`. The form closes once the note is saved, shows the
 * app's refusal, and stays open when the store could not keep it (the app says why). A paper's reading text
 * (`reading`) takes no notes: null.
 */
export function useAnnotationComposer(path: string | undefined, source: RefObject<string>, reading: boolean) {
  const [request, setRequest] = useState(0);
  useEffect(() => host().on("md:annotate-selection", () => setRequest((count) => count + 1)), []);
  // One note at a time: a second Save while the app is adding the first would add it twice.
  const saving = useRef(false);
  return useMemo(() => {
    if (reading || !path) return null;
    const name = baseName(path);
    const composer: VisualAnnotationComposer = {
      location: (offset) => {
        const text = source.current;
        return `${name}:${text.slice(0, markdownFrontmatterEnd(text) + offset).split("\n").length}`;
      },
      canRevise: true,
      request,
    };
    const onCreateComment: VisualMarkdownEditorProps["onCreateComment"] = (from, to, body, report, details) => {
      if (saving.current) return;
      saving.current = true;
      const start = markdownFrontmatterEnd(source.current);
      const note = {
        from: start + from, to: start + to, quote: details?.quote ?? "", body,
        intent: details?.intent ?? null, revise: Boolean(details?.revise),
      };
      void host().request<boolean>("md:annotate", note).then(
        (saved) => { if (saved) report(null); },
        (error: unknown) => report({ saving: null, error: error instanceof Error ? error.message : String(error) }),
      ).finally(() => { saving.current = false; });
    };
    return { composer, onCreateComment };
  }, [path, reading, request, source]);
}
