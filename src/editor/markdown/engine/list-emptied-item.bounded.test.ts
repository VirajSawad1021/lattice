import type { Node as PmNode } from "@tiptap/pm/model";
import { Transform } from "@tiptap/pm/transform";
import { describe, expect, it } from "vitest";
import { engineSchema } from "./engine-schema";
import { openMarkdown, serializeMarkdown, type OpenedMarkdown } from "./markdown-document";

// Rules, from the bug that clearing the text of a list item with nested items saved "1. 1. Collect papers", which
// reopened as Markdown source instead of a list. Markdown has no empty text, so the editor writes such an item as its
// other blocks alone, on the marker's line:
//  1. Clearing the text of a list item above a block it holds saves a file that reopens as the same list, with that
//     item's text empty and the block as it was.
//  2. Typing the text back in saves the file exactly as it was before, except that a `*` list whose item opens with a
//     `***` divider is saved with `-`, since Markdown reads "* ***" as one divider.
//
// Bounded check: every kind of block an item holds under its text below, in each list spelling, with the cleared item
// first or last of two, at the top level or nested in another item. The expected document is typed per block and
// spelling, never read from the engine; the expected file after typing the text back is the file as first written.

const SPELLINGS = [
  { name: "numbered", marker: "1. ", indent: "   ", list: "orderedList", quote: "" },
  { name: "numbered with )", marker: "1) ", indent: "   ", list: "orderedList", quote: "" },
  { name: "-", marker: "- ", indent: "  ", list: "bulletList", quote: "" },
  { name: "*", marker: "* ", indent: "  ", list: "bulletList", quote: "" },
  { name: "+", marker: "+ ", indent: "  ", list: "bulletList", quote: "" },
  { name: "numbered, in a quote", marker: "1. ", indent: "   ", list: "orderedList", quote: "> " },
];
type Spelling = (typeof SPELLINGS)[number];

/** What a document shows: its lists with each item's text and blocks, and every other block by its content. */
type Shown =
  | { list: string; items: { text: string; blocks: Shown[] }[] }
  | { heading: number; text: string }
  | { blockquote: Shown[] }
  | { [type: string]: string };

const HEADINGS = [1, 2, 3, 4, 5, 6].map((level) => ({
  name: `a level ${level} heading`,
  lines: () => [`${"#".repeat(level)} Methods`],
  shown: (): Shown => ({ heading: level, text: "Methods" }),
}));
const BLOCKS: { name: string; lines: (spelling: Spelling) => string[]; shown: (spelling: Spelling) => Shown }[] = [
  {
    name: "a nested list",
    lines: (spelling) => [`${spelling.marker}Collect papers`],
    shown: (spelling) => ({ list: spelling.list, items: [{ text: "Collect papers", blocks: [] }] }),
  },
  { name: "code", lines: () => ["```", "plot(results)", "```"], shown: () => ({ codeBlock: "plot(results)" }) },
  { name: "a quote", lines: () => ["> Ask the reviewers first."], shown: () => ({ blockquote: [{ paragraph: "Ask the reviewers first." }] }) },
  { name: "display math", lines: () => ["$$", "E = mc^2", "$$"], shown: () => ({ latticeMathBlock: "E = mc^2" }) },
  ...HEADINGS,
  { name: "a divider", lines: () => ["***"], shown: () => ({ horizontalRule: "" }) },
];
const CASES = BLOCKS.length * SPELLINGS.length * 2 * 2;

/** The file: "Survey plan" holding the block, beside "Experiments" in a list marked `pairMarker`, optionally both nested under "Project". */
function markdown(block: (typeof BLOCKS)[number], spelling: Spelling, clearedFirst: boolean, nested: boolean, pairMarker = spelling.marker): string {
  const depth = nested ? 1 : 0;
  const item = (text: string, level: number, marker = pairMarker) => `${spelling.indent.repeat(level)}${marker}${text}`;
  const surveyPlan = [item("Survey plan", depth), ...block.lines(spelling).map((line) => `${spelling.indent.repeat(depth + 1)}${line}`)];
  const pair = clearedFirst ? [...surveyPlan, item("Experiments", depth)] : [item("Experiments", depth), ...surveyPlan];
  const lines = nested ? [item("Project", 0, spelling.marker), ...pair] : pair;
  return `${lines.map((line) => `${spelling.quote}${line}`).join("\n")}\n`;
}

/** The document the file shows once "Survey plan" is cleared. */
function expected(block: (typeof BLOCKS)[number], spelling: Spelling, clearedFirst: boolean, nested: boolean): Shown[] {
  const cleared = { text: "", blocks: [block.shown(spelling)] };
  const experiments = { text: "Experiments", blocks: [] };
  const pair: Shown = { list: spelling.list, items: clearedFirst ? [cleared, experiments] : [experiments, cleared] };
  const top = nested ? { list: spelling.list, items: [{ text: "Project", blocks: [pair] }] } : pair;
  return [spelling.quote ? { blockquote: [top] } : top];
}

function show(node: PmNode): Shown {
  const type = node.type.name;
  if (["bulletList", "orderedList", "taskList"].includes(type)) {
    return {
      list: type,
      items: node.children.map((item) => ({
        text: item.firstChild?.type.name === "paragraph" ? item.firstChild.textContent : `(${item.firstChild?.type.name})`,
        blocks: item.children.slice(1).map(show),
      })),
    };
  }
  if (type === "heading") return { heading: Number(node.attrs.level), text: node.textContent };
  if (type === "blockquote") return { blockquote: node.children.map(show) };
  return { [type]: String(node.attrs.tex ?? node.textContent) };
}

const schema = engineSchema();
const open = (text: string): OpenedMarkdown => {
  const opened = openMarkdown(text, schema);
  if ("unavailable" in opened) throw new Error(`${JSON.stringify(text)} did not open`);
  return opened;
};

describe("an item's text cleared above a block it holds", () => {
  it("reopens as the same list with the item's text empty, and typed back in saves the file as it was", () => {
    const failures: string[] = [];
    let cases = 0;
    for (const block of BLOCKS) {
      for (const spelling of SPELLINGS) {
        for (const clearedFirst of [true, false]) {
          for (const nested of [false, true]) {
            cases += 1;
            const source = markdown(block, spelling, clearedFirst, nested);

            // Rule 1: clear "Survey plan", save, reopen.
            const opened = open(source);
            let at = -1;
            opened.doc.descendants((node, pos) => {
              if (at < 0 && node.isText && node.text === "Survey plan") at = pos;
              return at < 0;
            });
            const written = serializeMarkdown(new Transform(opened.doc).delete(at, at + "Survey plan".length).doc, opened.baseline).text;
            const reopened = open(written);
            const shown = reopened.doc.children.map(show);
            if (JSON.stringify(shown) !== JSON.stringify(expected(block, spelling, clearedFirst, nested))) {
              failures.push(`${JSON.stringify(source)} with "Survey plan" cleared: saved as ${JSON.stringify(written)}, reads back as ${JSON.stringify(shown)}`);
              continue;
            }

            // Rule 2: type the text back where it was and save again. Its text starts past the item and its paragraph.
            let item = -1;
            reopened.doc.descendants((node, pos) => {
              if (item < 0 && /^(listItem|taskItem)$/.test(node.type.name) && node.firstChild?.content.size === 0 && node.childCount > 1) item = pos;
              return item < 0;
            });
            const again = serializeMarkdown(new Transform(reopened.doc).insert(item + 2, schema.text("Survey plan")).doc, reopened.baseline).text;
            // "* ***" is one divider, not an item, so the cleared item's list can only be saved with "-" (the one case
            // Markdown cannot spell), and the file keeps that "-" once the text is back.
            const kept = block.name === "a divider" && spelling.marker === "* " ? markdown(block, spelling, clearedFirst, nested, "- ") : source;
            if (again !== kept) failures.push(`${JSON.stringify(source)} with "Survey plan" cleared: saved as ${JSON.stringify(written)}, typed back in as ${JSON.stringify(again)}`);
          }
        }
      }
    }
    expect(failures.slice(0, 20)).toEqual([]);
    // Every block, spelling, place and depth above is a case; a change that skips some fails here.
    expect(cases).toBe(CASES);
  });
});

// The boundary of rule 1: under an item's text, "---" or "===" makes that text a heading (CommonMark's setext
// underline). Reading it as an item with no text above a heading would show the item's own text as a heading.
it.each(["---", "==="])("does not show an item's text underlined with %s as a heading", (underline) => {
  const headings: string[] = [];
  open(`- Survey plan\n  ${underline}\n- Experiments\n`).doc.descendants((node) => {
    if (node.type.name === "heading") headings.push(node.textContent);
  });
  expect(headings).toEqual([]);
});
