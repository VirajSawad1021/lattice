import { DOMSerializer } from "@tiptap/pm/model";
import { EditorState } from "@tiptap/pm/state";
import { describe, expect, it } from "vitest";
import { engineSchema } from "./engine-schema";
import { openMarkdown, serializeMarkdown } from "./markdown-document";

// LATT-574: inline <kbd>, <sub>, <sup>, <mark>, <small> and <br> in Markdown draw as text and write back as authored.
const schema = engineSchema();

function open(text: string) {
  const result = openMarkdown(text, schema);
  if ("unavailable" in result) throw new Error(result.unavailable);
  return result;
}

function render(doc: ReturnType<typeof open>["doc"]) {
  const element = document.createElement("div");
  element.append(DOMSerializer.fromSchema(schema).serializeFragment(doc.content));
  return element;
}

describe("inline HTML tags in Markdown", () => {
  const source = "Press <kbd>Ctrl</kbd>+<kbd>C</kbd>, then H<sub>2</sub>O and x<sup>2</sup> with <mark>this</mark> and <small>fine print</small>.<br>Next line.";

  it("draws each tag as its element, and a <br> as a line break, with no source chips", () => {
    const { doc } = open(source);
    const view = render(doc);
    expect([...view.querySelectorAll("kbd")].map((node) => node.textContent)).toEqual(["Ctrl", "C"]);
    expect(view.querySelector("sub")?.textContent).toBe("2");
    expect(view.querySelector("sup")?.textContent).toBe("2");
    expect(view.querySelector("mark")?.textContent).toBe("this");
    expect(view.querySelector("small")?.textContent).toBe("fine print");
    expect(view.querySelector("br")).not.toBeNull();
    expect(view.querySelector("[data-lattice-raw-inline]")).toBeNull();
  });

  it("writes an untouched document back byte for byte", () => {
    const { doc, baseline } = open(source);
    const written = serializeMarkdown(doc, baseline);
    expect(written.verified).toBe(true);
    expect(written.text).toBe(source);
  });

  it("keeps tags, their case and the <br> spelling when text beside them is edited", () => {
    const text = "Use <KBD>Esc</KBD> to quit<br />\nthen <sup><kbd>x</kbd></sup>.";
    const { doc, baseline } = open(text);
    const changed = EditorState.create({ doc }).tr.insertText("!", 1).doc;
    const written = serializeMarkdown(changed, baseline);
    expect(written.verified).toBe(true);
    expect(written.text).toBe(`!${text}`);
  });

  it("leaves a tag with attributes, or without a partner, as raw HTML", () => {
    const text = 'A <kbd class="k">x</kbd> and <sub>open only.';
    const view = render(open(text).doc);
    expect(view.querySelector("kbd")).toBeNull();
    expect(view.querySelectorAll("[data-lattice-raw-inline]").length).toBeGreaterThan(0);
  });
});
