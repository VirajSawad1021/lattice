import type { JSONContent } from "@tiptap/core";
import type { Phrasing } from "./inline-syntax";

type Mark = NonNullable<JSONContent["marks"]>[number];

/**
 * The mark for a paired inline HTML tag (inline-syntax.ts `htmlTags`). It
 * records the marks outside it as read, so the writer can put them back in the
 * order they were authored (document-to-markdown `nest`).
 */
export function htmlTagMark(node: Phrasing, outer: Mark[]): Mark {
  const outerMarks = outer.map((mark) => mark.type).join(" ") || null;
  return { type: "latticeHtmlTag", attrs: { tag: node.tag, openTag: node.openTag, closeTag: node.closeTag, outerMarks } };
}

/** `<br>`, `<br/>` and `<br />` are a hard break that keeps its spelling. */
export function htmlBreak(tag: string): JSONContent | null {
  return /^<br[ \t]*\/?>$/i.test(tag) ? { type: "hardBreak", attrs: { markup: tag } } : null;
}
