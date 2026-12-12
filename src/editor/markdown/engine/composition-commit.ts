/**
 * Repairs a composition that WebKit commits twice ("abc" + Return giving "abcabc").
 *
 * WebKit commits by deleting the marked text and then inserting the final
 * text. When the marked text is all that an item holds and the item is the
 * only one in its list, the delete removes the whole list from the parent
 * item; prosemirror-view then redraws the list from the document, which still
 * holds the marked text, in a new text node. The insert that follows lands
 * after that text, so the document ends with the marked text and the final
 * text one after the other. A trace from a MacBook shows this order: a
 * `deleteCompositionText` that removes the list, the list drawn again, then an
 * `insertFromComposition` that grows the text node from 3 to 6 characters.
 *
 * A clean commit grows the document by the final text alone, from an empty
 * selection. A doubled one grows it by the last marked text plus the final
 * text. So the marked text is deleted only when the document grew by exactly
 * that much and reads marked text then final text where the composition began;
 * the same letters already standing after the caret do not look like a double.
 */
import { Extension } from "@tiptap/core";
import { Plugin } from "@tiptap/pm/state";

/** Prosemirror-view reads a change made just after `compositionend` for 20 ms; waiting longer sees the committed text. */
const SETTLE_MS = 50;

export const CompositionCommit = Extension.create({
  name: "compositionCommit",
  addProseMirrorPlugins() {
    let started = 0;
    let startSize = 0;
    let replacing = false;
    let marked = "";
    return [new Plugin({
      props: {
        handleDOMEvents: {
          compositionstart: (view) => {
            started = view.state.selection.from;
            startSize = view.state.doc.content.size;
            replacing = !view.state.selection.empty;
            marked = "";
            return false;
          },
          compositionupdate: (_view, event) => {
            marked = (event as CompositionEvent).data ?? "";
            return false;
          },
          compositionend: (view, event) => {
            const final = (event as CompositionEvent).data ?? "";
            const start = started;
            const duplicate = marked;
            marked = "";
            const wasReplacing = replacing;
            const size = startSize;
            if (!duplicate || !final || wasReplacing) return false;
            setTimeout(() => {
              if (view.isDestroyed || view.composing) return;
              const { doc } = view.state;
              if (doc.content.size - size !== duplicate.length + final.length) return;
              const end = start + duplicate.length + final.length;
              if (doc.textBetween(start, end, "", "") !== duplicate + final) return;
              view.dispatch(view.state.tr.delete(start, start + duplicate.length));
            }, SETTLE_MS);
            return false;
          },
        },
      },
    })];
  },
});
