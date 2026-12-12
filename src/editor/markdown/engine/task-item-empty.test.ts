import type { Node as PmNode } from "@tiptap/pm/model";
import { Transform } from "@tiptap/pm/transform";
import { describe, expect, it } from "vitest";
import { engineSchema } from "./engine-schema";
import { openMarkdown, serializeMarkdown, type OpenedMarkdown } from "./markdown-document";

// The bug: clearing the text of a task item saved it without its box ("-" for "- [ ] Survey plan"), since GFM has no
// spelling for a task item with no text, so the file reopened with a plain item where the task was.
// task-item-empty.bounded.test.ts checks the round trip over every small list; these pin how the empty item is spelled
// and which spellings the reader takes as one.

const schema = engineSchema();
const open = (text: string): OpenedMarkdown => {
  const opened = openMarkdown(text, schema);
  if ("unavailable" in opened) throw new Error(opened.unavailable);
  return opened;
};
/** `text` opened, with the item text `words` deleted, and saved: the Markdown the editor writes. */
function clear(text: string, ...words: string[]): string {
  const opened = open(text);
  const edit = new Transform(opened.doc);
  for (const word of words) {
    let at = -1;
    edit.doc.descendants((node, pos) => {
      if (at < 0 && node.isText && node.text === word) at = pos;
      return at < 0;
    });
    edit.delete(at, at + word.length);
  }
  return serializeMarkdown(edit.doc, opened.baseline).text;
}
/** Each item of a document in reading order: its list, its box, and its own text. */
function items(doc: PmNode): string[] {
  const found: string[] = [];
  doc.descendants((node, _pos, parent) => {
    if (node.type.name !== "listItem" && node.type.name !== "taskItem") return true;
    const box = node.type.name === "taskItem" ? `[${node.attrs.checked ? (node.attrs.marker ?? "x") : " "}]` : "no box";
    found.push(`${parent!.type.name} ${box} ${JSON.stringify(node.firstChild!.textContent)}`);
    return true;
  });
  return found;
}

describe("a task item whose text is cleared", () => {
  it.each([
    {
      list: "a task list",
      text: "- [ ] Survey plan\n- [x] Experiments\n",
      saved: "- [ ]\n- [x] Experiments\n",
      read: ['taskList [ ] ""', 'taskList [x] "Experiments"'],
    },
    {
      list: "a task list with a nested task",
      text: "- [ ] Survey plan\n  - [ ] Collect papers\n- [x] Experiments\n",
      saved: "- [ ]\n  - [ ] Collect papers\n- [x] Experiments\n",
      read: ['taskList [ ] ""', 'taskList [ ] "Collect papers"', 'taskList [x] "Experiments"'],
    },
    {
      list: "a checked uppercase box",
      text: "- [X] Survey plan\n- [ ] Experiments\n",
      saved: "- [X]\n- [ ] Experiments\n",
      read: ['taskList [X] ""', 'taskList [ ] "Experiments"'],
    },
    {
      list: "a numbered list",
      text: "1) [ ] Survey plan\n2) Experiments\n",
      saved: "1) [ ]\n2) Experiments\n",
      read: ['orderedList [ ] ""', 'orderedList no box "Experiments"'],
    },
  ])("is saved as its box alone and reopens with it ($list)", ({ text, saved, read }) => {
    const written = clear(text, "Survey plan");
    expect(written).toBe(saved);
    expect(items(open(written).doc)).toEqual(read);
  });

  // An empty first nested item stands a blank line below the box: tight under it, its lone "-" is a setext underline to
  // CommonMark (list-empty-nested-item.test.ts).
  it("keeps its box over an emptied first nested item", () => {
    const written = clear("- [ ] Survey plan\n  - Collect papers\n- [ ] Experiments\n", "Survey plan", "Collect papers");
    expect(written).toBe("- [ ]\n\n  -\n- [ ] Experiments\n");
    expect(items(open(written).doc)).toEqual(['taskList [ ] ""', 'bulletList no box ""', 'taskList [ ] "Experiments"']);
  });
});

describe("a box alone on an item's line", () => {
  // GitHub reads `- [ ] ` as an empty box, and the source editor's Task List button writes it for an empty line.
  it("opens as a task item with no text, with or without a space after it", () => {
    expect(items(open("- [ ] \n- [x]\n- [X]\t\n").doc)).toEqual(['taskList [ ] ""', 'taskList [x] ""', 'taskList [X] ""']);
  });

  it("stays text when its bracket is escaped", () => {
    expect(items(open("- \\[ ]\n").doc)).toEqual(['bulletList no box "[ ]"']);
  });

  it("is escaped when typed as a plain item's text, so it reopens as text", () => {
    const opened = open("- Survey plan\n");
    const written = serializeMarkdown(new Transform(opened.doc).replaceWith(3, 3 + "Survey plan".length, schema.text("[ ]")).doc, opened.baseline).text;
    expect(items(open(written).doc)).toEqual(['bulletList no box "[ ]"']);
  });
});
