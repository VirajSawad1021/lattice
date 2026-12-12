import type { ListItem } from "mdast";
import { parseMarkdownTree } from "./markdown-syntax";

type Positioned = { position?: { start: { offset?: number }; end: { offset?: number } } };
const start = (node: Positioned) => node.position?.start.offset;
const end = (node: Positioned) => node.position?.end.offset;

/** A line of list markers only, such as "-", "1." or "- -": empty items, each the first child of the one before. */
const EMPTY_ITEMS_LINE = /^( *)(?:\d{1,9}[.)]|[-+*])(?: +(?:\d{1,9}[.)]|[-+*]))*[ \t]*$/;

/**
 * An item whose first nested item is empty, as earlier versions of the editor
 * wrote it: a line of markers right under the item's text ("  -", "   1.",
 * "  - -" for an empty item whose own first child is empty); the editor now
 * puts a blank line above "  -" and "   1." (markdown-syntax.ts). CommonMark
 * lets no empty item interrupt a paragraph, so it reads that line as a setext
 * underline (the text becomes a heading, which an item cannot hold, so the
 * whole list would be kept as source) or as more of the text ("1." joins the
 * item's words, and the children after it too; the inner "-" of "- -" becomes
 * a child's text). The item is read again from its own lines with a blank
 * line before that line, where CommonMark reads the empty items. The blank
 * line is only for reading: the item keeps its own spacing and the file its
 * bytes. Returns the item read again and the source its positions index
 * into; null for any other item.
 */
export function itemWithEmptyItems(item: ListItem, source: string, definitions: string): { item: ListItem; source: string } | null {
  const head = item.children[0];
  const setext = head?.type === "heading" && head.depth === 2;
  if (!head || (head.type !== "paragraph" && !setext)) return null;
  const from = start(item);
  const to = end(item);
  const headEnd = end(head);
  if (from == null || to == null || headEnd == null) return null;
  // The item's lines without what its containers put before its column: other items' indents, blockquote markers.
  const column = from - (source.lastIndexOf("\n", from - 1) + 1);
  const ownLines = (upTo: number): string[] | null => {
    const lines: string[] = [];
    for (const [index, line] of source.slice(from, upTo).split("\n").entries()) {
      let cut = 0;
      while (index > 0 && cut < column && (line[cut] === " " || line[cut] === ">")) cut += 1;
      if (index > 0 && cut < column && line[cut] === "\t") return null;
      lines.push(line.slice(cut));
    }
    return lines;
  };
  // Only the head's lines and the one after it can hold the marker line: "  - -" right after the head starts a
  // child, whose text is then the inner "-".
  const afterHead = source.indexOf("\n", headEnd + 1);
  const near = ownLines(afterHead < 0 ? to : Math.min(afterHead, to));
  const marker = near && /^(?:\d{1,9}[.)]|[-+*])( +)\S/.exec(near[0]!);
  if (!near || !marker) return null;
  const spaces = marker[1]!.length;
  const indent = marker[0].length - 1 - spaces + (spaces > 4 ? 1 : spaces);
  const headLines = source.slice(from, headEnd).split("\n").length;
  let at = -1;
  for (let index = 1; index < near.length && at < 0; index += 1) {
    const depth = EMPTY_ITEMS_LINE.exec(near[index]!)?.[1]!.length ?? -1;
    if (depth < indent || depth > indent + 3) continue;
    // Inside a setext heading only its underline, a lone "-", is a marker.
    if (setext && index < headLines && (index !== headLines - 1 || near[index]!.trim() !== "-")) continue;
    at = index;
  }
  const lines = at < 0 ? null : ownLines(to);
  if (!lines) return null;
  const text = [...lines.slice(0, at), "", ...lines.slice(at)].join("\n");
  const reading = text + definitions;
  const [list, after] = parseMarkdownTree(reading).children;
  if (list?.type !== "list" || list.children.length !== 1 || (end(list) ?? Infinity) > text.length) return null;
  if (after && (start(after) ?? 0) < text.length) return null;
  const reread = list.children[0]!;
  // The marker line now starts the item's first nested list, right after its text.
  const childAt = lines.slice(0, at).join("\n").length + 2 + EMPTY_ITEMS_LINE.exec(lines[at]!)![1]!.length;
  if (reread.children[0]?.type !== "paragraph" || reread.children[1]?.type !== "list" || start(reread.children[1]) !== childAt) return null;
  return { item: reread, source: reading };
}
