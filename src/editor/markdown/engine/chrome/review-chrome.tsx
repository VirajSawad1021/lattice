/**
 * Review in the visual engine (spec R-SRC-5–9):
 *
 * - A comment highlight shows its thread on hover or focus, and a local
 *   annotation's pin on hover. The card sits over the whole passage, pin
 *   included, and stays while the pointer is anywhere on it or crossing the
 *   gap to the card; Escape, a scroll, a click or unmounting closes it, and a
 *   click opens the thread (a pin's, through `onOpenAnnotation` when the
 *   host gives it).
 * - A tracked change offers "Suggested change" with its author and Accept or
 *   Reject. Opened by hovering, it survives the pointer crossing the gap to
 *   it; opened with Enter, it takes focus and gives it back on Escape.
 * - "Comment" opens "Add comment" for the selection, which stays marked while
 *   the comment is written and follows edits made meanwhile. The comment is
 *   anchored in Markdown offsets; a selection with no exact place, or whose
 *   text changed, is refused with a message. Escape or a click outside
 *   closes it like a popover; words already written are kept and come back
 *   when the same passage is commented on again. Cancel discards them.
 * - Where the host writes notes with the source's note form
 *   (`annotationComposer`), the same request opens that form instead: the
 *   quote with where it is, the intent chips, Save and Save and revise now.
 *   A note may carry an intent alone, and the intent is kept with the words.
 *   The host's own Annotate selection opens it on the selection too.
 *
 * Clean implementation for Lattice; spec: docs/visual-editor-spec.md.
 */
/* eslint-disable react-refresh/only-export-components -- the Comment request and the composer it opens belong together */
import { useEffect, useEffectEvent, useLayoutEffect, useRef, useState, type CSSProperties } from "react";
import { createPortal } from "react-dom";
import { useLingui } from "@lingui/react/macro";
import type { Editor } from "@tiptap/core";
import { AllSelection, NodeSelection, TextSelection } from "@tiptap/pm/state";
import type { TrackedChange } from "../../../../overleaf/use-overleaf-realtime";
import { BlockSelection } from "../block-selection";
import { computePosition, flip, offset, shift } from "@floating-ui/dom";
import { Button } from "../../../../components/ui/button";
import { hueColor } from "../../../../components/ui/collab-colors";
import { Textarea } from "../../../../components/ui/textarea";
import { CommentPreview } from "../../../comments/comment-card";
import { AnnotationForm } from "../../../comments/annotation-form";
import type { AnnotationIntent, NoteProgress } from "../../../comments/editor-comment-data";
import { commentCardId, commentDraft, setCommentDraft } from "../source-overlays";
import { useChromeRequest, type ChromeHost } from "./chrome-host";
import type { SourceMap } from "../source-map";
import { popupMotionClassName } from "../../../../components/ui/popup-motion";
import { notifyError } from "../../../../telemetry/app-notify";
import { useDismissOnOutsidePointer } from "../../../../hooks/use-dismiss-on-outside-pointer";

function place(element: HTMLElement, anchor: { getBoundingClientRect: () => DOMRect }, placement: "top" | "bottom" = "top") {
  void computePosition(anchor, element, {
    placement,
    strategy: "fixed",
    middleware: [offset(6), flip({ padding: 8 }), shift({ padding: 8 })],
  }).then(({ x, y, placement: side }) => {
    element.style.left = `${x}px`;
    element.style.top = `${y}px`;
    // The side it landed on, after any flip: the entrance travels from it.
    element.dataset.side = side.split("-")[0];
  });
}

const markOf = (target: EventTarget | null, attribute: string) =>
  (target instanceof Element ? target.closest<HTMLElement>(`[${attribute}]`) : null);

/** The comment whose highlight, or annotation pin (source-overlays.ts), is at `target`. */
function commentAt(target: EventTarget | null): { id: string; mark: HTMLElement; pin: boolean } | null {
  const pin = markOf(target, "data-lx-comment-pin");
  if (pin) return { id: pin.dataset.lxCommentPin!, mark: pin, pin: true };
  const mark = markOf(target, "data-lx-comment");
  return mark ? { id: mark.dataset.lxComment!, mark, pin: false } : null;
}

/** The smallest box holding every rect, `margin` wider on each side. */
function around(rects: DOMRect[], margin = 0): DOMRect {
  const left = Math.min(...rects.map((rect) => rect.left)) - margin;
  const top = Math.min(...rects.map((rect) => rect.top)) - margin;
  const right = Math.max(...rects.map((rect) => rect.right)) + margin;
  const bottom = Math.max(...rects.map((rect) => rect.bottom)) + margin;
  return new DOMRect(left, top, right - left, bottom - top);
}

/**
 * The box around a comment's passage and its pin: every piece the editor
 * drew of it, as many as its formatting split it into. Null once none is
 * drawn (the passage was edited away).
 */
export function passageBox(surface: HTMLElement, id: string): DOMRect | null {
  const key = CSS.escape(id);
  const rects = [...surface.querySelectorAll(`[data-lx-comment="${key}"], [data-lx-comment-pin="${key}"]`)]
    .map((piece) => piece.getBoundingClientRect())
    // A piece with no box is not laid out; its zero rect would stretch the box to the window's corner.
    .filter((rect) => rect.width > 0 || rect.height > 0);
  return rects.length ? around(rects) : null;
}

/**
 * Closes a card the pointer opened once the pointer is off its way to it:
 * outside the box around the card and what it is about (`about`), 4px
 * wider, which takes in the gap the card is placed across, or out of the
 * page. Leaving the mark itself closes nothing, or the pointer could never
 * cross that gap. `card` is null while nothing the pointer opened is shown:
 * a card opened from the keyboard or by focus stays however the pointer
 * moves.
 */
function useCloseOffTheWay(card: HTMLElement | null, about: () => DOMRect | null, close: () => void) {
  const moved = useEffectEvent((event: PointerEvent) => {
    const anchor = about();
    if (!card || !anchor) return close();
    const box = around([anchor, card.getBoundingClientRect()], 4);
    if (event.clientX < box.left || event.clientX > box.right || event.clientY < box.top || event.clientY > box.bottom) close();
  });
  const left = useEffectEvent(close);
  useEffect(() => {
    if (!card) return;
    const move = (event: PointerEvent) => moved(event);
    // Off the page the pointer sends no moves, so its leaving closes the card.
    const out = (event: MouseEvent) => {
      if (!event.relatedTarget) left();
    };
    window.addEventListener("pointermove", move);
    document.addEventListener("mouseout", out);
    return () => {
      window.removeEventListener("pointermove", move);
      document.removeEventListener("mouseout", out);
    };
  }, [card]);
}

/** The thread card for the comment highlight under the pointer or focus. */
export function CommentCard({ editor, host }: { editor: Editor; host: ChromeHost }) {
  // `pointer`: opened by hovering, so the pointer moving off its way closes it.
  const [open, setOpen] = useState<{ id: string; pointer: boolean } | null>(null);
  const [card, setCard] = useState<HTMLDivElement | null>(null);
  // The highlight names this card in its own attributes (R-SRC-7): the editor draws it, so it is never touched here.
  const id = open ? commentCardId(open.id) : "";

  useEffect(() => {
    const surface = editor.view.dom;
    // Each piece of the passage the pointer crosses fires again; the card
    // already open for it is left as it is.
    const hover = (event: MouseEvent) => {
      const hit = commentAt(event.target);
      if (hit) setOpen((current) => (current?.id === hit.id && current.pointer ? current : { id: hit.id, pointer: true }));
    };
    const focus = (event: FocusEvent) => {
      const hit = commentAt(event.target);
      if (hit) setOpen((current) => (current?.id === hit.id ? current : { id: hit.id, pointer: false }));
    };
    const key = (event: KeyboardEvent) => {
      if (event.key === "Escape" && markOf(event.target, "data-lx-comment")) setOpen(null);
    };
    const click = (event: MouseEvent) => {
      const hit = commentAt(event.target);
      if (!hit) return;
      setOpen(null);
      const { onEditorCommentClick, onOpenAnnotation } = host.props();
      const opens = hit.pin ? (onOpenAnnotation ?? onEditorCommentClick) : onEditorCommentClick;
      opens?.(hit.id);
    };
    const close = () => setOpen(null);
    surface.addEventListener("mouseover", hover);
    surface.addEventListener("focusin", focus);
    surface.addEventListener("keydown", key);
    surface.addEventListener("click", click);
    document.addEventListener("scroll", close, true);
    return () => {
      surface.removeEventListener("mouseover", hover);
      surface.removeEventListener("focusin", focus);
      surface.removeEventListener("keydown", key);
      surface.removeEventListener("click", click);
      document.removeEventListener("scroll", close, true);
    };
  }, [editor, host]);

  const comment = open ? host.props().editorComments?.find((candidate) => candidate.id === open.id) ?? null : null;
  useLayoutEffect(() => {
    if (!card || !open || !comment) return;
    const surface = editor.view.dom;
    place(card, { getBoundingClientRect: () => passageBox(surface, open.id) ?? new DOMRect() });
  }, [card, comment, editor, open]);
  useCloseOffTheWay(open?.pointer ? card : null, () => (open ? passageBox(editor.view.dom, open.id) : null), () => setOpen(null));

  if (!open || !comment) return null;
  return createPortal(
    <div
      ref={setCard}
      id={id}
      role="tooltip"
      className={`lx-md-comment-card ${popupMotionClassName}`}
      style={{ position: "fixed", left: 0, top: 0 }}
    >
      <CommentPreview comments={[comment]} />
    </div>,
    document.body,
  );
}

/** Accept or Reject for the tracked change under the pointer, or focused and opened with Enter. */
export function ChangePopover({ editor, host }: { editor: Editor; host: ChromeHost }) {
  const { t } = useLingui();
  const [open, setOpen] = useState<{ id: string; mark: HTMLElement; keyboard: boolean } | null>(null);
  const [popover, setPopover] = useState<HTMLDivElement | null>(null);

  useEffect(() => {
    const surface = editor.view.dom;
    const hover = (event: MouseEvent) => {
      const mark = markOf(event.target, "data-lx-change");
      if (mark) setOpen((current) => (current?.keyboard ? current : { id: mark.dataset.lxChange!, mark, keyboard: false }));
    };
    const key = (event: KeyboardEvent) => {
      const mark = markOf(event.target, "data-lx-change");
      if (!mark || event.key !== "Enter") return;
      event.preventDefault();
      setOpen({ id: mark.dataset.lxChange!, mark, keyboard: true });
    };
    surface.addEventListener("mouseover", hover);
    surface.addEventListener("keydown", key);
    return () => {
      surface.removeEventListener("mouseover", hover);
      surface.removeEventListener("keydown", key);
    };
  }, [editor]);

  useCloseOffTheWay(open && !open.keyboard ? popover : null, () => open?.mark.getBoundingClientRect() ?? null, () => setOpen(null));

  const actions = host.props().overleafTrackChangeActions;
  // Always the latest suggestion with this id: canonical updates move and rewrite them.
  const change = open ? host.props().overleafChanges?.find((candidate) => candidate.id === open.id) ?? null : null;
  useLayoutEffect(() => {
    if (!popover || !open) return;
    place(popover, open.mark);
    if (open.keyboard) popover.querySelector("button")?.focus();
  }, [open, popover]);

  if (!open || !change || !actions) return null;
  const shown: TrackedChange = change;
  const close = (restoreFocus: boolean) => {
    setOpen(null);
    if (restoreFocus) (editor.view.dom.querySelector<HTMLElement>(`[data-lx-change="${CSS.escape(open.id)}"]`) ?? open.mark).focus();
  };
  const act = (run: (value: TrackedChange) => void) => {
    run(shown);
    close(open.keyboard);
  };
  return createPortal(
    <div
      ref={setPopover}
      role="dialog"
      aria-label={t`Suggested change`}
      className={`lx-md-change-popover ${popupMotionClassName}`}
      style={{ position: "fixed", left: 0, top: 0, "--lx-md-change-color": hueColor(change.hue) } as CSSProperties}
      onKeyDown={(event) => {
        if (event.key !== "Escape") return;
        event.preventDefault();
        close(true);
      }}
    >
      <span className="lx-md-change-author">
        <span className="lx-md-change-dot" aria-hidden="true" />
        {actions.authorName(change.userId)}
      </span>
      {actions.canAct() && (
        <span className="lx-md-change-actions">
          <Button variant="ghost" size="compact" onClick={() => act(actions.onAccept)}>{t`Accept`}</Button>
          <Button variant="ghost" size="compact" onClick={() => act(actions.onReject)}>{t`Reject`}</Button>
        </span>
      )}
    </div>,
    document.body,
  );
}

/** Ask for a comment on the current selection (the toolbar's Comment). */
export function requestComment(host: ChromeHost) {
  host.ask({ kind: "comment" });
}

/**
 * The selection's text range: a node selection below the top level (a task
 * item's, between its siblings) has no text position of its own at its
 * edges, where the source map has no place, so its first and last text
 * positions inside the block are used instead, and so are those of several
 * blocks selected together, from the first's start to the last's end. A leaf
 * block (a display formula, a rule) has no text position inside it at all,
 * so its own from/to is kept, as it is whenever the search for one lands
 * outside the blocks (a near position can cross into a neighbour). A range or
 * All selection keeps its own `from`/`to`.
 */
export function selectionTextRange(editor: Editor): { from: number; to: number } {
  const { selection, doc } = editor.state;
  if (!(selection instanceof NodeSelection || selection instanceof BlockSelection)) return { from: selection.from, to: selection.to };
  const { from: nodeFrom, to: nodeTo } = selection;
  if (selection instanceof NodeSelection && selection.node.isLeaf) return { from: nodeFrom, to: nodeTo };
  const from = TextSelection.near(doc.resolve(Math.min(nodeFrom + 1, doc.content.size)), 1).from;
  const to = TextSelection.near(doc.resolve(Math.max(nodeTo - 1, 0)), -1).to;
  if (from < nodeFrom || from > nodeTo || to < nodeFrom || to > nodeTo) return { from: nodeFrom, to: nodeTo };
  return { from: Math.min(from, to), to: Math.max(from, to) };
}

/** The passage the composer is open on; `from` is its Markdown offset, null where it has no exact place. */
type Draft = { quote: string; whole: boolean; from: number | null };

/** Where the draft range sits in the Markdown, or why it cannot be placed. */
function anchorDraft(editor: Editor, host: ChromeHost, draft: Draft | null) {
  const map = host.sourceMap(true);
  const range = commentDraft(editor.state);
  if (!map || !range) return { error: "locate" as const };
  if (draft?.whole ?? editor.state.selection instanceof AllSelection) {
    return { from: 0, to: map.text.length, quote: map.text };
  }
  const exactFrom = map.positionToOffset(range.from);
  const exactTo = map.positionToOffset(range.to, "before");
  if (exactFrom == null || exactTo == null || exactTo <= exactFrom) return { error: "locate" as const };
  const { doc } = editor.state;
  const { from, to } = doc.resolve(range.from).sameParent(doc.resolve(range.to))
    ? { from: exactFrom, to: exactTo }
    : wholeLines(map, range, exactFrom, exactTo);
  const quote = map.text.slice(from, to);
  if (draft && quote !== draft.quote) return { error: "changed" as const };
  return { from, to, quote };
}

/**
 * A passage spanning more than one block (list items, paragraphs), taken out
 * to whole source lines at the ends the selection covers: the first line's
 * indent and markers (`  - *`) when the selection starts at that line's first
 * character shown, and the last line's closing syntax when it ends at that
 * line's last one. The note then quotes, and the agent can rewrite, those
 * blocks' Markdown whole, rather than a passage that starts inside one
 * item's syntax and ends inside another's. `range` is the selection in the
 * editor; `from` and `to` are its exact offsets in `map`'s text.
 */
function wholeLines(map: SourceMap, range: { from: number; to: number }, from: number, to: number) {
  const { text } = map;
  let lineStart = text.lastIndexOf("\n", from - 1) + 1;
  if (lineStart === 0 && text.charCodeAt(0) === 0xfeff) lineStart = 1;
  let lineEnd = text.indexOf("\n", to);
  if (lineEnd < 0) lineEnd = text.length;
  else if (text[lineEnd - 1] === "\r") lineEnd -= 1;
  return {
    from: lineStart < from && map.offsetToPosition(lineStart, "forward") === range.from ? lineStart : from,
    to: lineEnd > to && map.offsetToPosition(lineEnd, "backward") === range.to ? lineEnd : to,
  };
}

export function CommentComposer({ editor, host }: { editor: Editor; host: ChromeHost }) {
  const { t } = useLingui();
  const request = useChromeRequest(host);
  const [draft, setDraft] = useState<Draft | null>(null);
  const [error, setError] = useState<"locate" | "changed" | null>(null);
  const [body, setBody] = useState("");
  const [intent, setIntent] = useState<AnnotationIntent | undefined>();
  const [progress, setProgress] = useState<NoteProgress>(null);
  // Set while Overleaf is taking the comment, which cannot be called back:
  // the composer holds it until it lands or fails, keeping what was typed.
  const savingRef = useRef(false);
  // Torn down with its editor (a tab or view switch) while Overleaf was
  // still taking the comment: what the send reports then has no composer.
  const goneRef = useRef(false);
  useEffect(() => {
    goneRef.current = false;
    return () => { goneRef.current = true; };
  }, []);
  const [dialog, setDialog] = useState<HTMLDivElement | null>(null);
  // Words left in a composer closed by Escape or a click outside, with the
  // Markdown range they were written on: reopening on that range restores them.
  const keptRef = useRef<{ from: number; to: number; body: string; intent?: AnnotationIntent } | null>(null);
  // The host's Annotate selection count last seen; null until the first
  // read, which is where counting starts and opens nothing.
  const askedRef = useRef<number | undefined | null>(null);

  // Runs after every render: the count arrives as a prop, which the host
  // keeps current before passive effects run.
  useEffect(() => {
    const asked = host.props().annotationComposer?.request;
    const seen = askedRef.current;
    askedRef.current = asked;
    if (typeof seen !== "number" || typeof asked !== "number" || asked === seen) return;
    if (!editor.state.selection.empty) requestComment(host);
  });

  // A comment request marks the selection and opens the composer for it.
  useEffect(() => {
    if (request?.kind !== "comment" || savingRef.current) return;
    host.clear();
    const { selection } = editor.state;
    const whole = selection instanceof AllSelection;
    editor.view.dispatch(setCommentDraft(editor.state.tr, whole ? { from: 0, to: editor.state.doc.content.size } : selectionTextRange(editor)));
    const anchored = anchorDraft(editor, host, null);
    // A blank passage takes no note, as the source's Annotate opens nothing on one.
    if (host.props().annotationComposer && !("error" in anchored) && !anchored.quote.trim()) {
      editor.view.dispatch(setCommentDraft(editor.state.tr, null));
      return;
    }
    const kept = keptRef.current;
    const restore = !("error" in anchored) && kept?.from === anchored.from && kept.to === anchored.to;
    // Opening the composer from a request is this effect's whole job.
    setBody(restore ? kept.body : "");
    setIntent(restore ? kept.intent : undefined);
    setProgress(null);
    if ("error" in anchored) {
      setError(anchored.error ?? null);
      setDraft({ quote: "", whole, from: null });
    } else {
      setError(null);
      setDraft({ quote: anchored.quote, whole, from: anchored.from });
    }
  }, [editor, host, request]);

  useLayoutEffect(() => {
    if (!dialog || !draft) return;
    const range = commentDraft(editor.state);
    const at = editor.view.coordsAtPos(range?.from ?? editor.state.selection.from);
    place(dialog, { getBoundingClientRect: () => new DOMRect(at.left, at.top, 1, at.bottom - at.top) }, "bottom");
  }, [dialog, draft, editor]);

  const close = (refocus: boolean) => {
    setDraft(null);
    setError(null);
    setProgress(null);
    editor.view.dispatch(setCommentDraft(editor.state.tr, null));
    if (refocus) editor.view.focus();
  };
  // Escape or a click outside: close, keeping what was written for the same passage.
  const dismiss = (refocus: boolean) => {
    if (savingRef.current) return;
    const anchored = body.trim() || intent ? anchorDraft(editor, host, draft) : null;
    keptRef.current = anchored && !("error" in anchored) ? { from: anchored.from, to: anchored.to, body, intent } : null;
    close(refocus);
  };
  // The press still lands where it was aimed (the caret, a button), so the
  // editor is not refocused under it.
  useDismissOnOutsidePointer(draft ? dialog : null, () => dismiss(false));

  if (!draft) return null;
  const annotation = host.props().annotationComposer;
  // Cancel or a sent comment: what this passage kept is used up; words kept
  // for another passage stay.
  const finish = () => {
    const anchored = anchorDraft(editor, host, draft);
    const kept = keptRef.current;
    if (kept && !("error" in anchored) && kept.from === anchored.from && kept.to === anchored.to) keptRef.current = null;
    close(true);
  };
  const submit = (revise = false) => {
    const text = body.trim();
    if (!(text || (annotation && intent)) || savingRef.current) return;
    const anchored = anchorDraft(editor, host, draft);
    if ("error" in anchored) {
      setError(anchored.error ?? "locate");
      return;
    }
    host.props().onCreateComment?.(anchored.from, anchored.to, text, (next) => {
      savingRef.current = Boolean(next?.saving);
      if (goneRef.current) {
        if (next?.error) notifyError(t`Comments`, next.error);
        return;
      }
      if (next) setProgress(next);
      else finish();
    }, annotation ? { quote: anchored.quote, intent, revise } : undefined);
  };
  const saving = Boolean(progress?.saving);
  const message = error === "changed"
    ? t`The selected text changed. Select it again before commenting.`
    : error && t`Cannot precisely locate this selection in Markdown source. Switch to Source view to add a comment.`;
  // The form handles Escape (dismissing, as a popover does) and its own save keys.
  if (annotation) return createPortal(
    <div
      ref={setDialog}
      role="dialog"
      aria-label={t`Annotate`}
      className={`lx-md-comment-composer is-annotation ${popupMotionClassName}`}
      style={{ position: "fixed", left: 0, top: 0 }}
    >
      <AnnotationForm
        quote={draft.quote}
        location={draft.from == null ? null : annotation.location(draft.from)}
        body={body}
        intent={intent}
        error={message || progress?.error || null}
        status={progress?.saving}
        ready={!saving && error !== "locate"}
        canRevise={annotation.canRevise}
        onBodyChange={setBody}
        onIntentChange={setIntent}
        onCancel={() => dismiss(true)}
        onSave={submit}
      />
    </div>,
    document.body,
  );
  return createPortal(
    <div
      ref={setDialog}
      role="dialog"
      aria-label={t`Add comment`}
      className={`lx-md-comment-composer ${popupMotionClassName}`}
      style={{ position: "fixed", left: 0, top: 0 }}
      onKeyDown={(event) => {
        if (event.key !== "Escape" || event.nativeEvent.isComposing) return;
        event.preventDefault();
        dismiss(true);
      }}
    >
      {draft.quote && <blockquote className="lx-md-comment-quote">{draft.quote}</blockquote>}
      {message && <p className="lx-md-comment-error" role="alert">{message}</p>}
      {progress?.error && <p className="lx-md-comment-error" role="alert">{progress.error}</p>}
      {progress?.saving && <p className="lx-md-comment-status" role="status">{progress.saving}</p>}
      <Textarea
        autoFocus
        aria-label={t`Comment`}
        value={body}
        rows={3}
        onChange={(event) => setBody(event.target.value)}
        onKeyDown={(event) => {
          if (event.nativeEvent.isComposing) return;
          if (event.key === "Enter" && (event.metaKey || event.ctrlKey)) {
            event.preventDefault();
            submit();
          }
        }}
      />
      <span className="lx-md-comment-actions">
        <Button variant="ghost" size="compact" disabled={saving} onClick={finish}>{t`Cancel`}</Button>
        <Button variant="tinted" size="compact" disabled={saving || !body.trim() || error === "locate"} onClick={() => submit()}>{t`Add comment`}</Button>
      </span>
    </div>,
    document.body,
  );
}
