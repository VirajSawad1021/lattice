/**
 * Repairs a composition that WebKit commits twice ("abc" + Return giving "abcabc").
 *
 * WebKit commits by deleting the marked text and then inserting the final
 * text. When the marked text is all that an item holds and the item is the
 * only one in its list, the delete removes the whole list from the parent
 * item; prosemirror-view then redraws the list from the document, which still
 * holds the marked text, in a new text node. The insert that follows lands
 * after that text, so the document ends with the marked text and the final
 * text one after the other. A trace from a MacBook shows this order, all in
 * one task: a `deleteCompositionText` that removes the list, the list drawn
 * again, an `insertFromComposition` that grows the text node from 3 to 6
 * characters, then `compositionend`. ProseMirror reads the grown text node
 * after the `input` event, so the document holds both copies by
 * `compositionend`.
 *
 * A clean commit grows the document by the final text alone, from an empty
 * selection. A doubled one grows it by the last marked text plus the final
 * text. So the marked text is deleted only when the document grew by exactly
 * that much and reads marked text then final text where the composition began;
 * the same letters already standing after the caret do not look like a double.
 *
 * The repair has to land before the browser paints: on a timer, both copies
 * show for a few frames and one then vanishes. It runs in a microtask queued
 * at `compositionend`, after ProseMirror's own handler has ended the
 * composition and still inside the commit's task. When ProseMirror reads the
 * commit only after `compositionend` (DOM changes still pending then), the
 * transaction that reads it in carries the repair instead.
 */
import { Extension } from "@tiptap/core";
import type { Node as PmNode } from "@tiptap/pm/model";
import { Plugin } from "@tiptap/pm/state";

/** ProseMirror reads DOM changes still pending at `compositionend` within 20 ms; past this, a change is not the commit. */
const LATE_READ_MS = 50;

type Commit = { start: number; size: number; marked: string; final: string };

function doubled(doc: PmNode, commit: Commit) {
  const length = commit.marked.length + commit.final.length;
  if (doc.content.size - commit.size !== length) return false;
  return doc.textBetween(commit.start, commit.start + length, "", "") === commit.marked + commit.final;
}

export const CompositionCommit = Extension.create({
  name: "compositionCommit",
  addProseMirrorPlugins() {
    let started = 0;
    let startSize = 0;
    let replacing = false;
    let marked = "";
    let pending: Commit | null = null;
    return [new Plugin({
      appendTransaction(transactions, _old, state) {
        // Only ProseMirror's own reading of the composition carries its meta; a key or paste after the commit never does.
        if (!pending || !transactions.some((transaction) => transaction.docChanged && transaction.getMeta("composition"))) return null;
        const commit = pending;
        if (!doubled(state.doc, commit)) return null;
        pending = null;
        return state.tr.delete(commit.start, commit.start + commit.marked.length);
      },
      props: {
        handleDOMEvents: {
          compositionstart: (view) => {
            started = view.state.selection.from;
            startSize = view.state.doc.content.size;
            replacing = !view.state.selection.empty;
            marked = "";
            pending = null;
            return false;
          },
          compositionupdate: (_view, event) => {
            marked = (event as CompositionEvent).data ?? "";
            return false;
          },
          compositionend: (view, event) => {
            const commit: Commit = { start: started, size: startSize, marked, final: (event as CompositionEvent).data ?? "" };
            marked = "";
            if (!commit.marked || !commit.final || replacing) return false;
            pending = commit;
            queueMicrotask(() => {
              if (pending !== commit || view.isDestroyed || !doubled(view.state.doc, commit)) return;
              pending = null;
              view.dispatch(view.state.tr.delete(commit.start, commit.start + commit.marked.length));
            });
            setTimeout(() => {
              if (pending === commit) pending = null;
            }, LATE_READ_MS);
            return false;
          },
        },
      },
    })];
  },
});
