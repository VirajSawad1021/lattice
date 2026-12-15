/**
 * The agent's proposal for an annotation, reviewed in Preview. The app holds the review and draws its card in the
 * source (`editor_panel/annotation_review.rs`); since it cannot draw over the page, the page draws the same card
 * under the passage (`visual-proposal.tsx`), and each choice on it goes back to the app's review, which sends the
 * card again as it changes. In Split the source beside the page shows the app's own card, so the page draws none.
 *
 * Host to page (`markdown_host.rs`): `doc:open`'s `review`, then `md:review { review }` whenever it changes (null:
 * no review is open). Page to host: `md:review-action { id, action, edit?, guidance?, step? }` (`ProposalAction`).
 */
import { useEffect, useReducer, type RefObject } from "react";
import { VisualProposal, type ProposalAction, type VisualReview } from "../../../src/editor/markdown/visual-proposal";
import { host } from "../shared/host";

const take = (_: VisualReview | null, next: VisualReview | null) => next;

/**
 * The proposal card to draw over the page, or null. `revealing`: the editor is still landing on a jump (the app
 * lands on the passage as it opens the review), which the card waits out before it takes the keyboard.
 *
 * Call it before the effect that tells the host the page is ready (`bridge.ready()`), as `useAnnotations`, so its
 * listeners hear the first `doc:open`.
 */
export function useProposalCard(viewportRef: RefObject<HTMLElement | null>, split: boolean, revealing: boolean) {
  const [review, set] = useReducer(take, null);
  useEffect(() => {
    const bridge = host();
    const read = (payload: unknown) => set((payload as { review?: VisualReview | null }).review ?? null);
    const stops = [bridge.on("doc:open", read), bridge.on("md:review", read)];
    return () => { for (const stop of stops) stop(); };
  }, []);
  if (!review || split) return null;
  const act = (action: ProposalAction) => host().post("md:review-action", { id: review.id, ...action });
  return <VisualProposal key={review.id} review={review} viewportRef={viewportRef} revealing={revealing} onAction={act} />;
}
