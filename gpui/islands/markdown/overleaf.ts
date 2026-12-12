/**
 * Overleaf's suggestions on the file, as the page paints them with their cards' Accept and Reject
 * (`md:overleaf`, `markdown_host.rs`), as the canvas hands them to the visual editor
 * (`markdownVisualChanges`, `overleafTrackChangeActions` in `document-canvas.tsx`).
 */
import { useMemo } from "react";
import { t as tGlobal } from "@lingui/core/macro";
import type { TrackedChangeTooltipActions } from "../../../src/overleaf/overleaf-editor-extensions";
import type { TrackedChange } from "../../../src/overleaf/overleaf-realtime-model";
import { host } from "../shared/host";

/** What the owner sends of Overleaf's suggestions (`md:overleaf`). */
export type MarkdownOverleaf = { changes: TrackedChange[]; authors: [string, string][]; canAct: boolean };
export const NO_OVERLEAF: MarkdownOverleaf = { changes: [], authors: [], canAct: false };
/** The editor's suggestions when the file has none, one array so typing keeps it. */
const NO_CHANGES: TrackedChange[] = [];

/** The suggestions in the body the editor renders, from `start` on, and their cards' actions. */
export function useOverleafChanges(overleaf: MarkdownOverleaf, start: number) {
  // Suggestions within the body the editor renders, moved past the front
  // matter it never shows (`markdownVisualChanges`). Keyed on the front
  // matter's end, not the text: a new array on every keystroke reconfigures
  // the editor mid-typing and splits its undo group. One past the text's end
  // needs no check here, since the editor drops those itself.
  const overleafChanges = useMemo(() => {
    if (overleaf.changes.length === 0) return NO_CHANGES;
    return overleaf.changes.flatMap((change) => (
      change.position < start ? [] : [{ ...change, position: change.position - start }]
    ));
  }, [overleaf.changes, start]);
  const overleafTrackChangeActions = useMemo((): TrackedChangeTooltipActions => ({
    authorName: (userId) => overleaf.authors.find(([id]) => id === userId)?.[1] ?? tGlobal`Unknown`,
    canAct: () => overleaf.canAct,
    onAccept: (change) => host().post("md:overleaf-accept", { id: change.id }),
    onReject: (change) => host().post("md:overleaf-reject", { id: change.id }),
  }), [overleaf]);
  return { overleafChanges, overleafTrackChangeActions };
}
