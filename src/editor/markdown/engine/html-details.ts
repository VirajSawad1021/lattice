/**
 * An HTML `<details>` whose body holds Markdown. CommonMark splits it into the
 * opening tag (with its `<summary>`), the Markdown blocks, and the closing tag,
 * so it is read as one range: the opening tag through `</summary>` is kept
 * verbatim as the fold's head, the blocks between are its editable body.
 *
 * Clean implementation for Lattice; spec: docs/visual-editor-spec.md.
 */
import type { RootContent } from "mdast";
import { DETAILS, findClosingTag, readOpenTag, type ComponentProp } from "./mdx-components";

const SUMMARY = /^\s*<summary(?:\s[^>]*)?>[\s\S]*?<\/summary>/;

export type DetailsRange = { to: number; last: number; props: ComponentProp[]; openTag: string; closeTag: string; inner: string };

const offsets = (node: RootContent) => ({ from: node.position?.start.offset ?? 0, to: node.position?.end.offset ?? 0 });

/**
 * The `<details>` opened by `children[index]` and closed by a later sibling
 * that the closing tag ends. Null when everything inside is HTML (the whole
 * element then stays one drawn HTML block) or the tag does not end a sibling.
 */
export function detailsRange(children: readonly RootContent[], index: number, source: string): DetailsRange | null {
  const child = children[index]!;
  if (child.type !== "html") return null;
  const { from, to: childEnd } = offsets(child);
  if (!source.startsWith("<details", from)) return null;
  const open = readOpenTag(source, from);
  if (!open || open.name !== DETAILS || open.selfClosing) return null;
  const summary = SUMMARY.exec(source.slice(open.end, childEnd));
  const headEnd = open.end + (summary ? summary[0].length : 0);
  const close = findClosingTag(source, DETAILS, headEnd);
  if (!close) return null;
  let last = index;
  while (last < children.length && offsets(children[last]!).to < close.end) last += 1;
  const owner = children[last];
  if (!owner || last === index || source.slice(close.end, offsets(owner).to).trim()) return null;
  const to = offsets(owner).to;
  return { to, last, props: open.props, openTag: source.slice(from, headEnd), closeTag: source.slice(close.start, to), inner: source.slice(headEnd, close.start) };
}
