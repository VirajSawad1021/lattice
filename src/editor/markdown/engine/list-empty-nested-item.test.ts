import type { Node as PmNode } from "@tiptap/pm/model";
import { Transform } from "@tiptap/pm/transform";
import { describe, expect, it } from "vitest";
import { engineSchema } from "./engine-schema";
import { openMarkdown, serializeMarkdown, type OpenedMarkdown } from "./markdown-document";

// The captain's list (two items, an empty "  -" line between them), verbatim.
const CAPTAIN = [
  "- **中心化编排 RL（PARL）**：[*Kimi K2.5*](https://arxiv.org/abs/2602.02276) 训练可学习 Orchestrator，优化对象从总步数改为并行关键路径长度 **Critical Steps**；在训练早期引入实例化奖励 $r_{\\text{parallel}}$（破除串行坍缩）和子任务完成率奖励 $r_{\\text{finish}}$（抑制为刷并行度而滥开无用子 Agent 的伪并行），并随训练退火至纯任务绩效 $r_{\\text{perf}}$，最终实现动态调度多达 100 个并发子 Agent、端到端提速 **4.5×**。",
  "  -",
  "- **去中心化群体 RL（RLCR）**：[Hugging Face 的 *Swarms, Flocks, Gangs*](https://huggingface.co/blog/training-swarms) 用群体集体奖励（RLCR）+ 异步 GRPO + 延迟/时间预算限制训练 4 个共享小模型（Qwen3-0.6B），团队任务成功率从 **\\~6.6%** 跃升至 **>82%**，且自发涌现出极省 token 的精简通信协议。 ",
  "",
].join("\n");
const schema = engineSchema();
const kinds = (text: string) => {
  const opened = openMarkdown(text, schema);
  if ("unavailable" in opened) throw new Error(opened.unavailable);
  return opened.doc.children.map((n) => (n.type.name === "latticeRawBlock" ? `raw:${n.attrs.kind}` : n.type.name));
};

it("opens the captain's list as a list", () => {
  expect(kinds(CAPTAIN)).toEqual(["bulletList"]);
});

// Written tight, the lone "-" reads elsewhere as a setext underline: "first item" a heading, the empty item gone.
// Earlier versions wrote it so, as the captain's list above has it.
it("writes an empty nested item a blank line below the item's text, and reads it back as a list", () => {
  const opened = openMarkdown("- first item\n  - x\n- second\n", schema);
  if ("unavailable" in opened) throw new Error();
  let at = -1;
  opened.doc.descendants((node, pos) => { if (node.isText && node.text === "x") at = pos; });
  const written = serializeMarkdown(opened.doc.replace(at, at + 1, opened.doc.slice(0, 0)), opened.baseline).text;
  expect(written).toBe("- first item\n\n  -\n- second\n");
  expect(kinds(written)).toEqual(["bulletList"]);
});

const opened = (text: string) => {
  const result = openMarkdown(text, schema);
  if ("unavailable" in result) throw new Error(result.unavailable);
  return result.doc.toJSON();
};

// Rule, from a reported bug: an empty first child above its siblings ("  -" right under the item's text) keeps the
// list a list. The siblings are read again on their own; their references and footnotes still find the file's
// definitions, so a reference link stays a link and a footnote stays a footnote, never plain text.
it("resolves references in the children under an empty first child", () => {
  const doc = opened("- a\n  -\n  - see [r][x] and [^1]\n\n[x]: https://example.com\n\n[^1]: note\n");
  expect(doc.content[0].content[0].content[1].content[1].content[0].content).toEqual([
    { type: "text", text: "see " },
    { type: "latticeRawInline", attrs: { source: "[r][x]" } },
    { type: "text", text: " and " },
    { type: "latticeFootnoteReference", attrs: { label: "1" } },
  ]);
});

// Rule, from the same report: an item whose text was left empty above a quote or code ("- > quote", the block on the
// marker's line, as the editor writes it) opens as a list item with no text and that block, not as Markdown source.
it("opens an item with no text above a quote or code as a list item", () => {
  const items = (text: string) => opened(text).content.map((block: { type: string; content: { content: { type: string }[] }[] }) =>
    ({ type: block.type, items: block.content.map((item) => item.content.map((child) => child.type)) }));
  expect(items("- > quote\n- b\n")).toEqual([{ type: "bulletList", items: [["paragraph", "blockquote"], ["paragraph"]] }]);
  expect(items("- ```js\n  x = 1\n  ```\n- b\n")).toEqual([{ type: "bulletList", items: [["paragraph", "codeBlock"], ["paragraph"]] }]);
});

const open = (text: string): OpenedMarkdown => {
  const result = openMarkdown(text, schema);
  if ("unavailable" in result) throw new Error(result.unavailable);
  return result;
};
/** Where the text `word` sits in `doc`. */
function textAt(doc: PmNode, word: string): number {
  let at = -1;
  doc.descendants((node, pos) => {
    if (at < 0 && node.isText && node.text === word) at = pos;
    return at < 0;
  });
  if (at < 0) throw new Error(`no ${JSON.stringify(word)}`);
  return at;
}
/** `doc` with the text `word` replaced by `by`. */
function retype(doc: PmNode, word: string, by: string): PmNode {
  const at = textAt(doc, word);
  const edit = new Transform(doc);
  return (by ? edit.replaceWith(at, at + word.length, schema.text(by)) : edit.delete(at, at + word.length)).doc;
}
/** Open `text`, make `edit`, and save: the Markdown the editor writes. */
const save = (text: string, edit: (doc: PmNode) => PmNode) => {
  const opened = open(text);
  return serializeMarkdown(edit(opened.doc), opened.baseline).text;
};
const isList = (node: PmNode) => ["bulletList", "orderedList", "taskList"].includes(node.type.name);
/** Each item as it reads, in order: its level, its list's type and its text. */
function outline(text: string): string[] {
  const doc = open(text).doc;
  const lines: string[] = [];
  doc.descendants((node, pos, parent) => {
    if (node.type.name !== "listItem" && node.type.name !== "taskItem") return true;
    const $pos = doc.resolve(pos);
    let depth = -1;
    for (let level = 0; level <= $pos.depth; level += 1) if (isList($pos.node(level))) depth += 1;
    lines.push(`${depth} ${parent!.type.name} ${JSON.stringify(node.firstChild?.textContent ?? "")}`);
    return true;
  });
  return lines;
}

// Other CommonMark readers (GitHub, Obsidian, pandoc) read an empty first child under a numbered, "*" or "+" item,
// written right under the item's text, as more of that text ("Survey plan 1. 2. Draft …"): CommonMark lets no empty
// item interrupt a paragraph. These pin how the editor spells such a list instead, with a blank line above it;
// list-empty-first-child.bounded.test.ts checks that it reads back as the same items over every small outline.
describe("an empty first child under a numbered, * or + item", () => {
  it.each([
    {
      kind: "numbered",
      source: "1. Survey plan\n   1. Collect the core papers\n   2. Draft the related-work section\n2. Experiments\n",
      written: "1. Survey plan\n\n   1.\n   2. Draft the related-work section\n2. Experiments\n",
    },
    {
      kind: "numbered with )",
      source: "1) Survey plan\n   1) Collect the core papers\n   2) Draft the related-work section\n2) Experiments\n",
      written: "1) Survey plan\n\n   1)\n   2) Draft the related-work section\n2) Experiments\n",
    },
    {
      kind: "*",
      source: "* Survey plan\n  * Collect the core papers\n  * Draft the related-work section\n* Experiments\n",
      written: "* Survey plan\n\n  *\n  * Draft the related-work section\n* Experiments\n",
    },
    {
      kind: "+",
      source: "+ Survey plan\n  + Collect the core papers\n+ Experiments\n",
      written: "+ Survey plan\n\n  +\n+ Experiments\n",
    },
    {
      kind: "numbered, in a quote",
      source: "> 1. Survey plan\n>    1. Collect the core papers\n>    2. Draft the related-work section\n> 2. Experiments\n",
      written: "> 1. Survey plan\n>\n>    1.\n>    2. Draft the related-work section\n> 2. Experiments\n",
    },
  ])("is written with a blank line above it ($kind)", ({ source, written }) => {
    expect(save(source, (doc) => retype(doc, "Collect the core papers", ""))).toBe(written);
  });

  // CommonMark's same rule: a numbered list that starts past 1 cannot interrupt a paragraph either.
  it("reads back a numbered child list that starts past 1", () => {
    const saved = save("1. Survey plan\n   1. Collect the core papers\n2. Experiments\n", (doc) => {
      const $text = doc.resolve(textAt(doc, "Collect the core papers"));
      const nested = $text.before($text.depth - 2);
      return new Transform(doc).setNodeMarkup(nested, null, { ...doc.nodeAt(nested)!.attrs, start: 3 }).doc;
    });
    expect(saved).toBe("1. Survey plan\n\n   3. Collect the core papers\n2. Experiments\n");
    expect(outline(saved)).toEqual(['0 orderedList "Survey plan"', '1 orderedList "Collect the core papers"', '0 orderedList "Experiments"']);
  });

  it("keeps an item loose when another of its blocks stands after a blank line", () => {
    const source = "> 1. Survey plan\n>\n>    1.\n>    2. Draft the related-work section\n>\n>    Notes for later\n> 2. Experiments\n";
    expect(save(source, (doc) => retype(doc, "Experiments", "Experiments done"))).toBe(
      "> 1. Survey plan\n>\n>    1.\n>    2. Draft the related-work section\n>\n>    Notes for later\n> 2. Experiments done\n",
    );
  });
});
