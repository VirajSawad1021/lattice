import { useLayoutEffect, useRef } from "react";
import { useLingui } from "@lingui/react/macro";
import type { EditorView } from "@codemirror/view";
import { useExitPicture } from "../components/ui/exit-picture";
import { popupMotionClassName } from "../components/ui/popup-motion";
import { resolveCommentAnchor, type AnnotationIntent } from "../editor/comments/editor-comment-data";
import { AnnotationForm } from "../editor/comments/annotation-form";
import "../editor/comments/annotations.css";
import { clamp } from "../lib/clamp";
import { onLayoutChange } from "../app/effect-helpers";
import { useDismissOnOutsidePointer } from "../hooks/use-dismiss-on-outside-pointer";
import { useLatestRef } from "../hooks/use-latest-ref";
import { baseName } from "../lib/base-name";

/** A note being written on a source selection, before it is saved. */
export type AnnotationDraft = {
  /** Which note this is, numbered as it opens: what saving it reports answers this note alone. */
  id: number;
  path: string;
  from: number;
  to: number;
  quote: string;
  prefix: string;
  suffix: string;
  /** The 1-based line the selection starts on, for its location. */
  line: number;
  body: string;
  intent?: AnnotationIntent;
  error: string | null;
  /** What a note sent to Overleaf is waiting for; the note stays until it lands. */
  saving?: string | null;
};

/**
 * The popover for a new annotation on the source, pinned beside the text it
 * quotes while the editor scrolls. `anchorKey` names the document and editor
 * instance.
 */
export function AnnotationComposer({ draft, view, anchorKey, canRevise, onChange, onCancel, onSave }: {
  draft: AnnotationDraft;
  view: EditorView | null;
  anchorKey: string;
  canRevise: boolean;
  onChange: (change: Partial<Pick<AnnotationDraft, "body" | "intent">>) => void;
  /** Esc closed the note, or a click outside it, which goes on to do what it does there. */
  onCancel: (outside: boolean) => void;
  onSave: (revise: boolean) => void;
}) {
  const { t } = useLingui();
  const popupRef = useRef<HTMLDivElement | null>(null);
  const draftRef = useLatestRef(draft);
  // It grows from the text it quotes as every popup does, and leaves on the popup exit.
  useExitPicture([popupRef]);
  // Not while Overleaf is taking the note: the request cannot be called back.
  const cancel = (outside: boolean) => {
    if (!draft.saving) onCancel(outside);
  };
  useDismissOnOutsidePointer(popupRef, () => cancel(true));
  useLayoutEffect(() => {
    const popup = popupRef.current;
    const host = view?.dom.closest(".source-editor");
    if (!view || !popup || !host) return;
    let above: boolean | undefined;
    const reposition = () => {
      const range = resolveCommentAnchor(view.state.doc.toString(), draftRef.current);
      const anchor = range && view.coordsAtPos(range.from);
      const end = range && view.coordsAtPos(range.to);
      const bounds = host.getBoundingClientRect();
      const viewport = view.scrollDOM.getBoundingClientRect();
      const top = Math.max(bounds.top, viewport.top);
      const bottom = Math.min(bounds.bottom, viewport.bottom);
      if (!anchor || anchor.bottom <= top || anchor.top >= bottom) {
        // Keep the mounted field and draft, but never pin it to a viewport edge.
        popup.style.visibility = "hidden";
        return;
      }
      const width = Math.min(360, Math.max(0, bounds.width - 16));
      const below = Math.max(anchor.bottom, end?.bottom ?? anchor.bottom);
      Object.assign(popup.style, { visibility: "visible", width: `${width}px` });
      // Choose a side once so scrolling cannot make the draft jump across its text.
      if (above === undefined) above = bottom - below - 8 < popup.offsetHeight && anchor.top - top > bottom - below;
      popup.dataset.side = above ? "top" : "bottom";
      Object.assign(popup.style, {
        left: `${clamp(anchor.left - bounds.left, 8, Math.max(8, bounds.width - width - 8))}px`,
        top: `${(above ? anchor.top - 8 : below + 8) - bounds.top}px`,
        translate: above ? "0 -100%" : "none",
        maxHeight: `${Math.max(0, Math.min(400, above ? anchor.top - top - 8 : bottom - below - 8))}px`,
      });
    };
    reposition();
    return onLayoutChange([host, view.contentDOM], reposition);
  }, [anchorKey, draftRef, view]);
  const name = baseName(draft.path);
  return (
    <div
      ref={popupRef}
      className={`editor-comment-popover annotation-composer ${popupMotionClassName}`}
      style={{ bottom: "auto", right: "auto" }}
      role="dialog"
      aria-label={t`Annotate`}
      onMouseDown={(event) => event.stopPropagation()}
    >
      <AnnotationForm
        quote={draft.quote}
        location={`${name}:${draft.line}`}
        body={draft.body}
        intent={draft.intent}
        error={draft.error}
        status={draft.saving}
        ready={!draft.saving}
        canRevise={canRevise}
        onBodyChange={(body) => onChange({ body })}
        onIntentChange={(intent) => onChange({ intent })}
        onCancel={() => cancel(false)}
        onSave={onSave}
      />
    </div>
  );
}
