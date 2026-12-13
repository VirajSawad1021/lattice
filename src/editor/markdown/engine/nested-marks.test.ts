import type { Node as PmNode } from "@tiptap/pm/model";
import { Transform } from "@tiptap/pm/transform";
import { expect, it } from "vitest";
import { engineSchema } from "./engine-schema";
import { openMarkdown, serializeMarkdown, type OpenedMarkdown } from "./markdown-document";

// A list whose bold sentence holds a bold word: CommonMark reads `**…by Friday **noon** at the latest**` as one bold
// run holding a bold run, and two bold marks on one text failed the schema, so the list opened as Markdown source.
const NESTED = "1. **Reviews are due by Friday **noon** at the latest**\n2. Draft the rebuttal\n";
const NESTED_RUN = "Reviews are due by Friday noon at the latest";

// From a reported bug: a numbered list like this opened as Markdown source. In plain CommonMark its last sentence,
// `**队内交流（拉高均值）**与**队间探索（保留方差）**`, is a bold run holding a bold 与 (a `**` after `）` and before 与
// can only open); the reader's CJK-friendly emphasis reads it as the two bold runs around a plain 与 its author wrote.
const LIST = [
  "1. **亚线性缩放（Stepping on Toes）**",
  "   - [Toby Ord 的 *Swarm Scaling*](https://www.tobyord.com/writing/swarm-scaling) 用参数 $\\lambda$ 度量协调摩擦，估计 $\\lambda \\approx 0.48\\text{–}0.68$。",
  "2. **拓扑甜点**",
  "   - 并行小队平衡了**队内交流（拉高均值）**与**队间探索（保留方差）**。",
  "",
].join("\n");

const schema = engineSchema();
const open = (text: string): OpenedMarkdown => {
  const opened = openMarkdown(text, schema);
  if ("unavailable" in opened) throw new Error(opened.unavailable);
  return opened;
};
const kinds = (doc: PmNode) => doc.children.map((node) => (node.type.name === "latticeRawBlock" ? `raw:${String(node.attrs.kind)}` : node.type.name));
/** The marks of the text node that is exactly `text`. */
function marksOf(doc: PmNode, text: string): string[] {
  const found: string[][] = [];
  doc.descendants((node) => {
    if (!found.length && node.isText && node.text === text) found.push(node.marks.map((mark) => mark.type.name));
    return !found.length;
  });
  if (!found.length) throw new Error(`no text node ${JSON.stringify(text)}`);
  return found[0]!;
}
/** `doc` with the first `from` in its text replaced by `to`. */
function replaced(doc: PmNode, from: string, to: string): PmNode {
  let at = -1;
  doc.descendants((node, pos) => {
    if (at < 0 && node.isText && node.text!.includes(from)) at = pos + node.text!.indexOf(from);
    return at < 0;
  });
  return new Transform(doc).replaceWith(at, at + from.length, schema.text(to)).doc;
}

it("opens a list holding a bold run inside a bold run as a list", () => {
  expect(kinds(open(NESTED).doc)).toEqual(["orderedList"]);
});

it("draws a bold run holding a bold run as one bold run", () => {
  expect(marksOf(open(NESTED).doc, NESTED_RUN)).toEqual(["bold"]);
});

// Once the list is edited it is written again, and the inner run's `**` go: the run is written as the one bold run it
// reads as, so it reads back the same.
it("writes the run as one bold run when the list is edited", () => {
  const { doc, baseline } = open(NESTED);
  const saved = serializeMarkdown(replaced(doc, "Draft", "Send"), baseline);
  expect(saved.verified).toBe(true);
  expect(saved.text).toBe("1. **Reviews are due by Friday noon at the latest**\n2. Send the rebuttal\n");
  const reopened = open(saved.text).doc;
  expect(kinds(reopened)).toEqual(["orderedList"]);
  expect(marksOf(reopened, NESTED_RUN)).toEqual(["bold"]);
});

it("opens the reported list as a list, its sentence as two bold runs around a plain 与", () => {
  const { doc } = open(LIST);
  expect(kinds(doc)).toEqual(["orderedList"]);
  expect(marksOf(doc, "队内交流（拉高均值）")).toEqual(["bold"]);
  expect(marksOf(doc, "与")).toEqual([]);
  expect(marksOf(doc, "队间探索（保留方差）")).toEqual(["bold"]);
});

// The list is written again when another of its items is edited; the sentence keeps its bytes rather than taking
// `&#x4E0E;` for the 与 that plain CommonMark would need to close the first run.
it("keeps the sentence as written when another item of the list is edited", () => {
  const { doc, baseline } = open(LIST);
  const saved = serializeMarkdown(replaced(doc, "协调摩擦", "协调成本"), baseline);
  expect(saved.verified).toBe(true);
  expect(saved.text).toBe(LIST.replace("协调摩擦", "协调成本"));
});
