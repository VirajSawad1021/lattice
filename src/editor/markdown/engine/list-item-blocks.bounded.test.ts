import type { Node as PmNode } from "@tiptap/pm/model";
import { describe, expect, it } from "vitest";
import { engineSchema } from "./engine-schema";
import { openMarkdown, serializeMarkdown } from "./markdown-document";

// Rule, the ask (insert images and other block styles inside a list item, nested under that item) and the spec's
// Saving rules (what the editor writes reads back as what it shows): a list item holding its text, or none, followed
// by up to two blocks of its own - an image written as HTML or as Markdown, code, a quote, a table, a separator,
// another paragraph or a nested list - is written so the file opens again with that item holding the same blocks in
// the same order, the item after it still an item of its own, and nothing kept as Markdown source.
//
// Bounded check: every such item of up to two blocks from the eight kinds, with text and without, in a list with one
// more item after it. An item without text never opens with a paragraph or an image: Markdown has no spelling for empty
// text above one, and the editor puts an image chosen in an empty item in as the item's text. The expected item is the
// one the document was built from, never read from the engine.

const KINDS = ["text", "image", "markdownImage", "code", "quote", "table", "separator", "list"] as const;
type Kind = (typeof KINDS)[number];
const OPENS_TEXTLESS: readonly Kind[] = ["code", "quote", "table", "separator", "list"];
const MAX_BLOCKS = 2;
/** With text: 1 + 8 + 8 × 8 block sequences; without: 1 + 5 + 5 × 8. */
const CASES = (1 + 8 + 64) + (1 + 5 + 40);

type Json = { type: string; attrs?: Record<string, unknown>; content?: Json[]; text?: string };
type ShownItem = { text: string; blocks: string[] };

const paragraph = (text: string): Json => ({ type: "paragraph", content: text ? [{ type: "text", text }] : [] });
const cell = (type: string, text: string): Json => ({ type, content: [paragraph(text)] });

function blockOf(kind: Kind): Json {
  switch (kind) {
    case "text": return paragraph("more");
    case "image": return { type: "paragraph", content: [{ type: "image", attrs: { src: "a.png", html: true } }] };
    case "markdownImage": return { type: "paragraph", content: [{ type: "image", attrs: { src: "b.png" } }] };
    case "code": return { type: "codeBlock", content: [{ type: "text", text: "x" }] };
    case "quote": return { type: "blockquote", content: [paragraph("q")] };
    case "table": return {
      type: "table",
      content: [
        { type: "tableRow", content: [cell("tableHeader", "h"), cell("tableHeader", "i")] },
        { type: "tableRow", content: [cell("tableCell", "c"), cell("tableCell", "d")] },
      ],
    };
    case "separator": return { type: "horizontalRule" };
    case "list": return { type: "bulletList", content: [{ type: "listItem", content: [paragraph("child")] }] };
  }
}

/** How each kind shows: an image by its address, any other block by its type and text. */
const SHOWN: Record<Kind, string> = {
  text: "paragraph:more",
  image: "image:a.png",
  markdownImage: "image:b.png",
  code: "codeBlock:x",
  quote: "blockquote:q",
  table: "table:hicd",
  separator: "horizontalRule:",
  list: "bulletList:child",
};

function sequences(length: number, first: readonly Kind[]): Kind[][] {
  if (length === 0) return [[]];
  return first.flatMap((kind) => sequences(length - 1, KINDS).map((rest) => [kind, ...rest]));
}

function showBlock(block: PmNode): string {
  const only = block.type.name === "paragraph" && block.childCount === 1 ? block.firstChild! : null;
  if (only?.type.name === "image") return `image:${only.attrs.src}`;
  return `${block.type.name}:${block.textContent}`;
}

function show(doc: PmNode): (ShownItem[] | string)[] {
  return doc.children.map((node) => node.type.name === "bulletList"
    ? node.children.map((item) => ({ text: item.firstChild?.textContent ?? "", blocks: item.children.slice(1).map(showBlock) }))
    : showBlock(node));
}

describe("blocks in a list item", () => {
  it(`read back as written, for every item of up to ${MAX_BLOCKS} blocks with text and without`, () => {
    const schema = engineSchema();
    const opened = openMarkdown("- Step one\n- Step two\n", schema);
    if ("unavailable" in opened) throw new Error(opened.unavailable);
    let cases = 0;
    const failures: string[] = [];
    for (const text of ["Step one", ""]) {
      for (let length = 0; length <= MAX_BLOCKS; length += 1) {
        for (const kinds of sequences(length, text ? KINDS : OPENS_TEXTLESS)) {
          cases += 1;
          const item: Json = { type: "listItem", content: [paragraph(text), ...kinds.map(blockOf)] };
          const list: Json = { type: "bulletList", content: [item, { type: "listItem", content: [paragraph("Step two")] }] };
          const doc = schema.nodeFromJSON({ type: "doc", content: [list] });
          const written = serializeMarkdown(doc, opened.baseline);
          const reopened = openMarkdown(written.text, schema);
          const shown = "unavailable" in reopened ? reopened.unavailable : show(reopened.doc);
          const want = [[{ text, blocks: kinds.map((kind) => SHOWN[kind]) }, { text: "Step two", blocks: [] }]];
          if (!written.verified || JSON.stringify(shown) !== JSON.stringify(want)) {
            failures.push(`${JSON.stringify(written.text)} verified=${written.verified}\n  shown ${JSON.stringify(shown)}\n  want  ${JSON.stringify(want)}`);
          }
        }
      }
    }
    expect(cases).toBe(CASES);
    expect(failures).toEqual([]);
  });
});
