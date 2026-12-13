import type { ReactNode } from "react";
import { useLingui } from "@lingui/react/macro";
import { comboText, parseKeyName } from "../../app/key-combos";
import { Button } from "../../components/ui/button";
import { Textarea } from "../../components/ui/textarea";
import { ANNOTATION_INTENTS, type AnnotationIntent } from "./editor-comment-data";
import "./annotations.css";
import { useIntentLabels } from "./use-intent-labels";

/* eslint-disable lingui/no-unlocalized-strings -- key names, drawn as glyphs */
const SAVE_KEYS = comboText(parseKeyName("Mod-Enter"));
const REVISE_KEYS = comboText(parseKeyName("Mod-Shift-Enter"));
/* eslint-enable lingui/no-unlocalized-strings */

/**
 * The note itself: the quoted passage in the highlighter's amber with where
 * it is, a line for what should change, the optional intent chips, and Save
 * or Save and revise now. Shared by the source, the PDF and the visual
 * editor's composers, which close on Esc or a click anywhere outside them,
 * as a popover does, so the note draws no button for it. A key that ends an
 * input method's composition (choosing a candidate) is the method's, never
 * the form's.
 */
export function AnnotationForm(props: {
  quote: string;
  location: ReactNode;
  body: string;
  intent?: AnnotationIntent;
  error: string | null;
  /** What saving is waiting for, shown until it is done. */
  status?: string | null;
  /** False while there is nowhere to save to yet (the PDF selection is still being mapped). */
  ready?: boolean;
  /** The agent can be asked now; otherwise only Save is offered. */
  canRevise: boolean;
  /** An Overleaf comment carries words alone: no intents, and Save says where it goes. */
  overleaf?: boolean;
  onBodyChange: (body: string) => void;
  onIntentChange: (intent: AnnotationIntent | undefined) => void;
  onCancel: () => void;
  onSave: (revise: boolean) => void;
}) {
  const { t } = useLingui();
  const labels = useIntentLabels();
  const ready = props.ready !== false;
  const saveable = ready && Boolean(props.body.trim() || (!props.overleaf && props.intent));
  return (
    <div
      className="annotation-form"
      onKeyDown={(event) => {
        if (event.nativeEvent.isComposing) return;
        if (event.key === "Escape") {
          event.preventDefault();
          props.onCancel();
        } else if (event.key === "Enter" && (event.metaKey || event.ctrlKey)) {
          event.preventDefault();
          if (saveable) props.onSave(event.shiftKey && props.canRevise);
        }
      }}
    >
      <blockquote className="annotation-quote">
        <span className="annotation-quote-text">{props.quote.trim() || t`(empty span)`}</span>
        <span className="annotation-quote-location">{props.location}</span>
      </blockquote>
      <Textarea
        autoFocus
        rows={2}
        className="annotation-note-field"
        aria-label={t`Annotation`}
        placeholder={t`What should change here?`}
        value={props.body}
        onChange={(event) => props.onBodyChange(event.target.value)}
      />
      {!props.overleaf && <div className="annotation-intents" role="group" aria-label={t`What the agent should do`}>
        {ANNOTATION_INTENTS.map((intent) => (
          <button
            type="button"
            key={intent}
            className="annotation-intent"
            aria-pressed={props.intent === intent}
            onClick={() => props.onIntentChange(props.intent === intent ? undefined : intent)}
          >
            {labels[intent]}
          </button>
        ))}
      </div>}
      {props.error && <p role="alert" className="annotation-form-error">{props.error}</p>}
      {props.status && <p role="status" className="annotation-form-status">{props.status}</p>}
      <div className="annotation-form-actions">
        <Button size="compact" variant="tinted" disabled={!saveable} onClick={() => props.onSave(false)}>
          {props.overleaf ? t`Comment on Overleaf` : t`Save`} <kbd>{SAVE_KEYS}</kbd>
        </Button>
        {props.canRevise && (
          <Button size="compact" variant="ghost" disabled={!saveable} onClick={() => props.onSave(true)}>
            {t`Save and revise now`} <kbd>{REVISE_KEYS}</kbd>
          </Button>
        )}
      </div>
    </div>
  );
}
