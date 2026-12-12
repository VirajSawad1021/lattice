import type { Node as PmNode } from "@tiptap/pm/model";
import { Transform } from "@tiptap/pm/transform";
import { expect, it } from "vitest";
import { engineSchema } from "./engine-schema";
import { openMarkdown, serializeMarkdown, type OpenedMarkdown } from "./markdown-document";

// From a reported bug: a numbered list like this opened as Markdown source. Its last sentence,
// `**队内交流（拉高均值）**与**队间探索（保留方差）**`, reads in CommonMark as one bold run holding a bold 与 (a `**`
// after `）` and before 与 can only open), and two bold marks on one text failed the schema.
const LIST = [
  "1. **亚线性缩放（Stepping on Toes）**",
  "   - [Toby Ord 的 *Swarm Scaling*](https://www.tobyord.com/writing/swarm-scaling) 用参数 $\\lambda$ 度量协调摩擦，估计 $\\lambda \\approx 0.48\\text{–}0.68$。",
  "2. **拓扑甜点**",
  "   - 并行小队平衡了**队内交流（拉高均值）**与**队间探索（保留方差）**。",
  "",
].join("\n");
const RUN = "队内交流（拉高均值）与队间探索（保留方差）";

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

it("opens a list holding a bold run inside a bold run as a list", () => {
  expect(kinds(open(LIST).doc)).toEqual(["orderedList"]);
});

it("draws a bold run holding a bold run as one bold run", () => {
  expect(marksOf(open(LIST).doc, RUN)).toEqual(["bold"]);
});

// Once the list is edited it is written again, and the inner run's `**` go: the run is written as the one bold run it
// reads as, so it reads back the same.
it("writes the run as one bold run when the list is edited", () => {
  const { doc, baseline } = open(LIST);
  let at = -1;
  doc.descendants((node, pos) => {
    if (at < 0 && node.isText && node.text!.includes("协调摩擦")) at = pos + node.text!.indexOf("协调摩擦");
    return at < 0;
  });
  const saved = serializeMarkdown(new Transform(doc).replaceWith(at, at + 4, schema.text("协调成本")).doc, baseline);
  expect(saved.verified).toBe(true);
  expect(saved.text).toBe(LIST.replace("协调摩擦", "协调成本").replace("**队内交流（拉高均值）**与**", "**队内交流（拉高均值）与"));
  const reopened = open(saved.text).doc;
  expect(kinds(reopened)).toEqual(["orderedList"]);
  expect(marksOf(reopened, RUN)).toEqual(["bold"]);
});
