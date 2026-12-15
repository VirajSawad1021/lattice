import { useEffect, useReducer, useRef, type KeyboardEvent } from "react";
import { useLingui } from "@lingui/react/macro";
import { ArrowDown, RotateCcw } from "lucide-react";
import { comboText, parseKeyName } from "../../app/key-combos";
import { InfinityLoader } from "../../components/ui/activity-icons";
import { Button } from "../../components/ui/button";
import { InlineEdits, type InlineEdit } from "../../components/ui/inline-edits";
import { InlineMessage } from "../../components/ui/inline-message";
import { Textarea } from "../../components/ui/textarea";
import { AnnotationPin } from "./annotation-pin";

/* eslint-disable lingui/no-unlocalized-strings -- key names, drawn as glyphs */
const ACCEPT_KEYS = comboText(parseKeyName("Mod-Enter"));
const REJECT_KEYS = comboText(parseKeyName("Backspace"));
/* eslint-enable lingui/no-unlocalized-strings */

/**
 * Where a proposal stands: the agent is being asked again, it proposed
 * edits to decide on, it asked the writer a question, or it was decided.
 */
export type ProposalState = "running" | "proposed" | "asked" | "settled";

type AnnotationReviewCardProps = {
  /** The annotation's pin number and the note the proposal answers. */
  number: number;
  note: string;
  state: ProposalState;
  /** The passage the agent read, and its edits on it (held ones locked). */
  original: string;
  edits: readonly InlineEdit[];
  reason?: string | null;
  question?: string | null;
  error?: string | null;
  /** Accept would write something: the editor takes edits, and one is chosen when any was offered. */
  canAccept: boolean;
  /** Its place among the proposals waiting, 0-based; -1 when it is not among them. */
  position: number;
  total: number;
  /**
   * Take the keyboard when it opens, so ⌘↩, ⌫ and ↓ answer at once. A host
   * that must land on the passage first passes false until it has: the
   * card takes the keyboard the first time this is true.
   */
  takeFocus?: boolean;
  onToggle: (edit: number) => void;
  onAccept: () => void;
  onReject: () => void;
  onRetry: (guidance: string) => void;
  onNavigate: (step: 1 | -1) => void;
  onClose: () => void;
};

/** Try again's field: open or not, and the words in it, kept through Cancel. */
type Retry = { open: boolean; guidance: string };
type RetryAction = { type: "open" } | { type: "cancel" } | { type: "write"; guidance: string } | { type: "asked" };

function retryReducer(retry: Retry, action: RetryAction): Retry {
  switch (action.type) {
    case "open":
      return { ...retry, open: true };
    case "cancel":
      return { ...retry, open: false };
    case "write":
      return { ...retry, guidance: action.guidance };
    case "asked":
      return { open: false, guidance: "" };
  }
}

/**
 * The agent's proposal for one annotation, as its card draws it under the
 * passage: the pin and the note it answers, then the passage read with the
 * agent's edits (each a toggle) and its reason, or what the card is waiting
 * on; then Accept (⌘↩), Reject (⌫), Try again… and, with more than one
 * waiting, "2 of 5 ↓ next". Try again opens a field for what the agent
 * should change, asked with Ask again (Enter) or left with Cancel (Esc).
 *
 * What it shows and what each choice does are its host's: the source
 * editor's review (`src/canvas/annotation-review.tsx`) and the native app's
 * visual editor (`src/editor/markdown/visual-proposal.tsx`).
 */
export function AnnotationReviewCard(props: AnnotationReviewCardProps) {
  const { t } = useLingui();
  const { state, edits, total, takeFocus = true } = props;
  const cardRef = useRef<HTMLDivElement>(null);
  const [retry, send] = useReducer(retryReducer, { open: false, guidance: "" });
  const decidable = state === "proposed";

  const focused = useRef(false);
  useEffect(() => {
    if (!takeFocus || focused.current) return;
    focused.current = true;
    cardRef.current?.focus({ preventScroll: true });
  }, [takeFocus]);

  const askAgain = () => {
    props.onRetry(retry.guidance);
    send({ type: "asked" });
  };

  // The guidance's own Enter and Escape: on the Textarea, which leaves the
  // keys of an input method's composition to it (writing in Chinese, Enter
  // puts the pinyin down as letters and Escape drops the candidates).
  const onGuidanceKeyDown = (event: KeyboardEvent<HTMLTextAreaElement>) => {
    if (event.key === "Escape") {
      event.preventDefault();
      event.stopPropagation();
      send({ type: "cancel" });
    } else if (event.key === "Enter" && !event.shiftKey) {
      event.preventDefault();
      askAgain();
    }
  };
  const onKeyDown = (event: KeyboardEvent) => {
    // Typing in the guidance is not a command to the card.
    if (event.target instanceof HTMLTextAreaElement) return;
    const plain = !event.metaKey && !event.ctrlKey && !event.altKey;
    if (event.key === "Enter" && (event.metaKey || event.ctrlKey)) {
      event.preventDefault();
      if (decidable) props.onAccept();
    } else if ((event.key === "Backspace" || event.key === "Delete") && plain) {
      event.preventDefault();
      if (decidable) props.onReject();
    } else if ((event.key === "ArrowDown" || event.key === "ArrowUp") && plain && total > 1) {
      event.preventDefault();
      props.onNavigate(event.key === "ArrowDown" ? 1 : -1);
    } else if (event.key === "Escape") {
      event.preventDefault();
      props.onClose();
    }
  };

  const position = props.position >= 0 ? props.position + 1 : null;
  return (
    <div
      ref={cardRef}
      className="annotation-review-card"
      role="group"
      tabIndex={-1}
      aria-label={t`Proposal for annotation ${props.number}`}
      aria-busy={state === "running"}
      data-status={state === "asked" ? "settled" : state}
      onKeyDown={onKeyDown}
    >
      <div className="annotation-review-head">
        <AnnotationPin number={props.number} status={state === "running" ? "open" : "proposed"} />
        <span className="annotation-review-note">{props.note}</span>
      </div>
      {state === "running" ? (
        <p className="annotation-review-status" role="status">
          <InfinityLoader size={12} /> {t`Asking the agent again…`}
        </p>
      ) : decidable ? (
        <>
          {/* Held changes are drawn inline, locked, with their kind's tag. */}
          {edits.length > 0 ? (
            <InlineEdits className="annotation-review-text" text={props.original} edits={edits} onToggle={props.onToggle} />
          ) : <p className="annotation-review-status">{t`The agent suggests leaving the passage as it is.`}</p>}
          {props.reason && <p className="annotation-review-reason">{t`Agent: ${props.reason}`}</p>}
        </>
      ) : state === "asked" ? (
        <p className="annotation-review-status">{t`The agent asks: ${props.question ?? ""}`}</p>
      ) : (
        <p className="annotation-review-status">{t`This proposal has been decided.`}</p>
      )}
      {props.error && <InlineMessage level="error" className="annotation-review-error">{props.error}</InlineMessage>}
      {retry.open ? (
        <div className="annotation-review-retry">
          <Textarea
            autoFocus
            rows={2}
            value={retry.guidance}
            placeholder={t`What should the agent change? (optional)`}
            aria-label={t`What should the agent change?`}
            onChange={(event) => send({ type: "write", guidance: event.target.value })}
            onKeyDown={onGuidanceKeyDown}
          />
          <div className="annotation-review-actions">
            <Button size="compact" variant="tinted" onClick={askAgain}>{t`Ask again`}</Button>
            <Button size="compact" variant="ghost" onClick={() => send({ type: "cancel" })}>{t`Cancel`}</Button>
          </div>
        </div>
      ) : (
        <div className="annotation-review-actions">
          {decidable && (
            <>
              <Button
                size="compact"
                variant="tinted"
                data-annotation-accept=""
                disabled={!props.canAccept}
                onClick={props.onAccept}
              >
                {t`Accept`} <kbd>{ACCEPT_KEYS}</kbd>
              </Button>
              <Button size="compact" variant="ghost" onClick={props.onReject}>
                {t`Reject`} <kbd>{REJECT_KEYS}</kbd>
              </Button>
            </>
          )}
          {state !== "running" && (
            <Button size="compact" variant="ghost" onClick={() => send({ type: "open" })}>
              <RotateCcw size={13} />
              {t`Try again…`}
            </Button>
          )}
          {position && total > 1 && (
            <Button
              size="compact"
              variant="ghost"
              className="annotation-review-next"
              onClick={() => props.onNavigate(1)}
            >
              <span className="annotation-review-next-label">{t`${position} of ${total}`}</span>
              <ArrowDown size={13} />
              {t`next`}
            </Button>
          )}
        </div>
      )}
    </div>
  );
}
