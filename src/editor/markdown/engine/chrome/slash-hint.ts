/**
 * The slash menu's hint (spec R-CHR-1): the empty paragraph holding the caret
 * reads "Type / for commands…" in the secondary ink, the slash drawn as a key,
 * until anything is typed in it.
 *
 * The hint is drawn beside the surface, placed over the line as the caret is
 * (drawn-caret.ts), never inside the paragraph. A placeholder in the
 * paragraph's own `::before` holds plain text only, so it cannot draw the key;
 * an element inside the paragraph would be part of the DOM ProseMirror and an
 * input method edit, and the first keystroke would take it out from beside
 * the text being composed. Outside the surface, nothing in the paragraph
 * changes when the hint comes or goes.
 *
 * Clean implementation for Lattice; spec: docs/visual-editor-spec.md.
 */
import { msg } from "@lingui/core/macro";
import { Extension } from "@tiptap/core";
import { Plugin, PluginKey, TextSelection, type EditorState } from "@tiptap/pm/state";
import type { EditorView } from "@tiptap/pm/view";
import { i18n } from "../../../../i18n";

/**
 * Stands in for the key in the translated sentence, so the key is drawn as a
 * key wherever a language puts it. A private-use character: no translation
 * holds one of its own.
 */
const KEY_MARK = "\u{E000}";

/**
 * Where an empty line is the text of the block around it, the hint would only
 * crowd it: a list item's text, which the item's marker already introduces,
 * and a table cell, narrower than the sentence.
 */
const QUIET_BLOCKS = new Set(["listItem", "taskItem", "tableCell", "tableHeader"]);

/** The start of the empty paragraph the hint belongs in, or null where it shows nowhere. */
function slashHintAt(state: EditorState): number | null {
  const { selection } = state;
  if (!(selection instanceof TextSelection) || !selection.empty) return null;
  const { $from } = selection;
  if ($from.parent.type.name !== "paragraph" || $from.parent.content.size > 0) return null;
  for (let depth = $from.depth - 1; depth > 0; depth -= 1) {
    if (QUIET_BLOCKS.has($from.node(depth).type.name)) return null;
  }
  return $from.start();
}

/** The hint's sentence in the interface language, with `KEY_MARK` where the key goes. */
function hintSentence(): string {
  const key = KEY_MARK;
  return i18n._(msg`Type ${key} for commands…`);
}

class SlashHintView {
  private readonly hint: HTMLElement;
  private readonly host: HTMLElement;
  private readonly resize: ResizeObserver | null;
  private readonly stopLocale: () => void;
  private frame: number | null = null;
  private composing = false;
  /** The placement and type last written, so a refresh that changes nothing writes nothing. */
  private placed = "";
  private readonly sync = () => {
    if (this.target() === null) this.hide();
    else this.frame ??= requestAnimationFrame(() => {
      this.frame = null;
      this.place();
    });
  };
  private readonly compositionStart = () => {
    this.composing = true;
    this.hide();
  };
  private readonly compositionEnd = () => {
    this.composing = false;
    this.sync();
  };

  constructor(private readonly view: EditorView) {
    // The surface's parent, where the drawn caret lives too: outside the DOM
    // ProseMirror edits. The caret stands above the hint (z-index), so it
    // shows over the hint's first letter.
    this.host = view.dom.parentElement ?? view.dom;
    this.host.setAttribute("data-lx-md-hint-host", "");
    this.hint = document.createElement("div");
    this.hint.className = "lx-md-slash-hint";
    this.hint.setAttribute("aria-hidden", "true");
    this.hint.hidden = true;
    this.write();
    this.host.append(this.hint);
    for (const type of ["focus", "blur"]) view.dom.addEventListener(type, this.sync);
    view.dom.addEventListener("compositionstart", this.compositionStart);
    view.dom.addEventListener("compositionend", this.compositionEnd);
    window.addEventListener("focus", this.sync);
    window.addEventListener("blur", this.sync);
    // A panel resized, or a block above the line drawn or loaded.
    this.resize = typeof ResizeObserver === "undefined" ? null : new ResizeObserver(this.sync);
    this.resize?.observe(view.dom);
    this.stopLocale = i18n.on("change", () => {
      this.write();
      this.placed = "";
      this.sync();
    });
    this.sync();
  }

  update() {
    this.sync();
  }

  destroy() {
    if (this.frame != null) cancelAnimationFrame(this.frame);
    for (const type of ["focus", "blur"]) this.view.dom.removeEventListener(type, this.sync);
    this.view.dom.removeEventListener("compositionstart", this.compositionStart);
    this.view.dom.removeEventListener("compositionend", this.compositionEnd);
    window.removeEventListener("focus", this.sync);
    window.removeEventListener("blur", this.sync);
    this.resize?.disconnect();
    this.stopLocale();
    this.host.removeAttribute("data-lx-md-hint-host");
    this.hint.remove();
  }

  /**
   * Where the hint goes, read from the state and focus alone (no layout), so
   * typing along a line that holds text costs nothing: the caret is shown
   * in the focused, editable surface, and no input method is composing.
   */
  private target(): number | null {
    const { view } = this;
    if (this.composing || view.composing || !view.editable) return null;
    if (!document.hasFocus() || document.activeElement !== view.dom) return null;
    return slashHintAt(view.state);
  }

  private write() {
    const sentence = hintSentence();
    const at = sentence.indexOf(KEY_MARK);
    // A translation without the key still shows its words.
    if (at < 0) {
      this.hint.textContent = sentence;
      return;
    }
    const key = document.createElement("kbd");
    key.textContent = "/";
    this.hint.replaceChildren(sentence.slice(0, at), key, sentence.slice(at + KEY_MARK.length));
  }

  private hide() {
    if (this.hint.hidden) return;
    this.hint.hidden = true;
    this.placed = "";
  }

  /** Puts the hint on the caret's line, in the paragraph's own type, as wide as the paragraph leaves it. */
  private place() {
    const line = this.measure();
    if (!line) {
      this.hide();
      return;
    }
    const { left, top, lineHeight, width, type } = line;
    const key = [left, top, lineHeight, width, type.fontFamily, type.fontSize, type.letterSpacing].join("|");
    if (key !== this.placed) {
      this.placed = key;
      Object.assign(this.hint.style, {
        transform: `translate(${left}px, ${top}px)`,
        // Without layout (a block not drawn) there is no width to keep to.
        maxWidth: width > 0 ? `${width}px` : "",
        lineHeight: `${lineHeight}px`,
        fontFamily: type.fontFamily,
        fontSize: type.fontSize,
        letterSpacing: type.letterSpacing,
      });
    }
    if (this.hint.hidden) this.hint.hidden = false;
  }

  /** The empty line's place in the host and its paragraph's type, or null where the hint shows nowhere. */
  private measure() {
    const { view } = this;
    const at = this.target();
    if (at === null) return null;
    let coords: { top: number; bottom: number; left: number };
    try {
      coords = view.coordsAtPos(at);
    } catch {
      return null;
    }
    const { node } = view.domAtPos(at);
    const block = node instanceof HTMLElement ? node : node.parentElement;
    if (!block) return null;
    const type = getComputedStyle(block);
    const host = this.host.getBoundingClientRect();
    // "normal" reads as NaN; the line the caret marks is then the measure.
    const lineHeight = parseFloat(type.lineHeight) || coords.bottom - coords.top;
    return {
      left: coords.left - host.left,
      // Centred on the line the caret marks, as the drawn caret is.
      top: (coords.top + coords.bottom) / 2 - lineHeight / 2 - host.top,
      lineHeight,
      width: block.getBoundingClientRect().right - (parseFloat(type.paddingRight) || 0) - coords.left,
      type,
    };
  }
}

export const SlashHint = Extension.create({
  name: "latticeSlashHint",
  addProseMirrorPlugins() {
    return [new Plugin({ key: new PluginKey("latticeSlashHint"), view: (view) => new SlashHintView(view) })];
  },
});
