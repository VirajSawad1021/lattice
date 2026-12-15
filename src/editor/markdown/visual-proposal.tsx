import { useLayoutEffect, useRef, type RefObject } from "react";
import { createPortal } from "react-dom";
import { autoUpdate, computePosition, flip, hide, offset, shift, type VirtualElement } from "@floating-ui/dom";
import type { InlineEdit } from "../../components/ui/inline-edits";
import { AnnotationReviewCard, type ProposalState } from "../comments/annotation-review-card";
import { passageBox } from "./engine/chrome/review-chrome";
import "./visual-proposal.css";

/**
 * The agent's proposal for an annotation as the native app's review holds
 * it (`ReviewCard::visual` in `gpui/.../annotation_review/card.rs`): the
 * edits' offsets are UTF-16 units of `original`, the passage the agent read,
 * and `position` is 0-based, -1 when it is not among the proposals waiting.
 */
export type VisualReview = {
  /** The annotation's id, which its passage's marks carry (`data-lx-comment`). */
  id: string;
  number: number;
  note: string;
  state: ProposalState;
  original: string;
  edits: InlineEdit[];
  reason: string | null;
  question: string | null;
  error: string | null;
  canAccept: boolean;
  position: number;
  total: number;
};

/** A choice on the card, which the app's review answers with its own card's guards. */
export type ProposalAction =
  | { action: "toggle"; edit: number }
  | { action: "accept" }
  | { action: "reject" }
  | { action: "retry"; guidance: string }
  | { action: "navigate"; step: 1 | -1 }
  | { action: "close" };

/** The card never narrows past this, however narrow the text column is. */
const MIN_WIDTH = 280;

/**
 * Shown or not by its opacity, never its visibility: a hidden element drops
 * the keyboard, and the card keeps it while its passage is scrolled away, as
 * the source's card does.
 */
function show(floating: HTMLElement, shown: boolean) {
  floating.style.opacity = shown ? "1" : "0";
  floating.style.pointerEvents = shown ? "auto" : "none";
}

/**
 * Where the card goes: under the passage, across the text column, as the
 * source editor lays it under the passage's lines. Null while no piece of
 * the passage is drawn.
 */
function anchorOf(viewport: HTMLElement, id: string): DOMRect | null {
  const passage = passageBox(viewport, id);
  const surface = viewport.querySelector<HTMLElement>(".lx-md-surface");
  if (!passage || !surface) return passage;
  const box = surface.getBoundingClientRect();
  const style = getComputedStyle(surface);
  const left = box.left + parseFloat(style.paddingLeft);
  const right = box.right - parseFloat(style.paddingRight);
  return new DOMRect(left, passage.top, Math.max(0, right - left), passage.height);
}

/**
 * The passage as floating-ui places the card against it. Outside the
 * component: the React Compiler cannot compile an object literal's getter.
 */
function passageReference(viewport: HTMLElement, id: string): VirtualElement {
  return {
    getBoundingClientRect: () => anchorOf(viewport, id) ?? new DOMRect(),
    // Inside the scroller, so the passage scrolled out of it reads as hidden.
    get contextElement() {
      return viewport.querySelector<HTMLElement>(".lx-md-surface") ?? viewport;
    },
  };
}

/**
 * The proposal's card in the visual editor, which draws the same card the
 * source does under the passage, since the app cannot draw over the page:
 * it follows the passage as the page scrolls or reflows, and is out of
 * sight while the passage is off screen or not drawn. It takes the keyboard
 * once the editor has landed on the passage (`revealing` false), and gives
 * it back to the editor when it goes, if it still had it.
 *
 * Every choice goes to the app (`onAction`), which holds the review and
 * sends the card again as it changes.
 */
export function VisualProposal({ review, viewportRef, revealing, onAction }: {
  review: VisualReview;
  /** The editor's scroller, which holds the passage's marks. */
  viewportRef: RefObject<HTMLElement | null>;
  revealing: boolean;
  onAction: (action: ProposalAction) => void;
}) {
  const floatingRef = useRef<HTMLDivElement>(null);
  const { id } = review;

  useLayoutEffect(() => {
    const floating = floatingRef.current;
    const viewport = viewportRef.current;
    if (!floating || !viewport) return;
    const reference = passageReference(viewport, id);
    const update = () => {
      const anchor = anchorOf(viewport, id);
      if (!anchor) {
        show(floating, false);
        return;
      }
      floating.style.width = `${Math.max(MIN_WIDTH, anchor.width)}px`;
      void computePosition(reference, floating, {
        placement: "bottom-start",
        strategy: "fixed",
        middleware: [offset(6), flip({ padding: 8 }), shift({ padding: 8 }), hide()],
      }).then(({ x, y, middlewareData }) => {
        floating.style.left = `${x}px`;
        floating.style.top = `${y}px`;
        show(floating, !middlewareData.hide?.referenceHidden);
      });
    };
    // Every frame: the passage's marks are drawn again whenever the editor
    // redraws them, and after the card when the passage is drawn late, which
    // neither a scroll nor a resize reports.
    return autoUpdate(reference, floating, update, { animationFrame: true });
  }, [id, viewportRef]);

  // The editor takes the keyboard back if the card had it as it goes; the
  // editor puts its own selection back, the caret the landing left.
  useLayoutEffect(() => {
    const floating = floatingRef.current;
    const viewport = viewportRef.current;
    return () => {
      if (!floating?.contains(document.activeElement)) return;
      viewport?.querySelector<HTMLElement>(".lx-md-surface")?.focus({ preventScroll: true });
    };
  }, [viewportRef]);

  return createPortal(
    <div ref={floatingRef} className="lx-md-proposal">
      <AnnotationReviewCard
        number={review.number}
        note={review.note}
        state={review.state}
        original={review.original}
        edits={review.edits}
        reason={review.reason}
        question={review.question}
        error={review.error}
        canAccept={review.canAccept}
        position={review.position}
        total={review.total}
        takeFocus={!revealing}
        onToggle={(edit) => onAction({ action: "toggle", edit })}
        onAccept={() => onAction({ action: "accept" })}
        onReject={() => onAction({ action: "reject" })}
        onRetry={(guidance) => onAction({ action: "retry", guidance })}
        onNavigate={(step) => onAction({ action: "navigate", step })}
        onClose={() => onAction({ action: "close" })}
      />
    </div>,
    document.body,
  );
}
