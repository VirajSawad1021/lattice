/**
 * How the visual editor draws a task item (spec "Task lists", R-BLK-19), read
 * through the editor's own stylesheets over the editor's own DOM: in a plain
 * bulleted or numbered list, which GFM allows, its list's bullet or number,
 * then its box beside its text on one row; a checklist nested under an item
 * that draws a bullet draws one too, and only a checklist of its own draws
 * its boxes alone.
 */
import { readFileSync } from "node:fs";
import { act, cleanup, render, screen, waitFor } from "@testing-library/react";
import type { Editor } from "@tiptap/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { LatticeVisualMarkdownEditor } from "./lattice-visual-editor";

const invoke = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", async (importOriginal) => ({ ...(await importOriginal<typeof import("@tauri-apps/api/core")>()), invoke }));

const STYLESHEETS = ["./lattice-visual-editor.css", "./lattice-visual-chrome.css"].map((name) => readFileSync(new URL(name, import.meta.url), "utf8"));

function renderEditor(text: string) {
  for (const css of STYLESHEETS) {
    const style = document.createElement("style");
    style.dataset.testSheet = "";
    style.textContent = css;
    document.head.append(style);
  }
  render(<LatticeVisualMarkdownEditor text={text} activePath="notes.md" onChangeMarkdown={vi.fn(() => true)} onUndo={() => true} onRedo={() => true} />);
}

const surface = () => screen.getByRole("textbox", { name: "Markdown document editor" }) as HTMLElement & { editor: Editor };

/** The item whose own first paragraph reads `text`. */
const item = (text: string) => Array.from(surface().querySelectorAll("li"))
  .find((li) => li.querySelector(":scope > div > p, :scope > p")?.textContent === text)!;

/** The number each item of the list holding `text`'s item shows: an `<li>`'s `value` is its marker's number. */
const numbers = (text: string) => Array.from(item(text).parentElement!.children).map((li) => li.getAttribute("value"));

/** A rule's selectors, split at the commas outside `:is()` and `:not()`. */
function selectorList(text: string): string[] {
  const selectors: string[] = [];
  let depth = 0;
  let start = 0;
  [...text].forEach((char, index) => {
    if (char === "(") depth += 1;
    else if (char === ")") depth -= 1;
    else if (char === "," && depth === 0) {
      selectors.push(text.slice(start, index).trim());
      start = index + 1;
    }
  });
  return [...selectors, text.slice(start).trim()];
}

/** The rules that draw an `::after` on `element`, as a bullet does (jsdom computes no pseudo-element styles). */
const afterRules = (element: Element) => Array.from(document.styleSheets).flatMap((sheet) => Array.from(sheet.cssRules))
  .filter((rule): rule is CSSStyleRule => rule instanceof CSSStyleRule)
  .filter((rule) => selectorList(rule.selectorText).some((selector) => selector.endsWith("::after") && element.matches(selector.slice(0, -"::after".length))));

afterEach(() => {
  cleanup();
  document.head.querySelectorAll("style[data-test-sheet]").forEach((style) => style.remove());
});

describe("a task item in a plain list (R-BLK-19)", () => {
  it.each([
    ["bulleted", "- read the reviews\n- [ ] answer reviewer 2\n- after\n"],
    ["numbered", "1. read the reviews\n2. [ ] answer reviewer 2\n3. after\n"],
  ])("draws its list's marker, then its box beside its text, in a %s list", (_kind, text) => {
    renderEditor(text);
    const task = item("answer reviewer 2");

    expect(Array.from(task.children).map((child) => child.tagName)).toEqual(["LABEL", "DIV"]);
    expect(getComputedStyle(task).display).toBe("flex");
    expect(afterRules(task)).not.toEqual([]);
    expect(getComputedStyle(item("read the reviews")).display).not.toBe("flex");
  });

  it("leaves the bullet of the plain items beside it", () => {
    renderEditor("- read the reviews\n- [ ] answer reviewer 2\n");
    expect(afterRules(item("read the reviews"))).not.toEqual([]);
  });
});

// From the ask: a box chosen in a second-level bullet item took the item's bullet away.
describe("a checklist's items", () => {
  it.each([
    ["a plain item", "- methods\n  - [ ] answer reviewer 2\n"],
    ["a task item of a bulleted list", "- read the reviews\n- [ ] revise\n  - [ ] answer reviewer 2\n"],
  ])("draw a bullet beside their box when nested under %s", (_holder, text) => {
    renderEditor(text);
    expect(afterRules(item("answer reviewer 2"))).not.toEqual([]);
  });

  it.each([
    ["at the top level", "- [ ] answer reviewer 2\n- [ ] resubmit\n"],
    ["nested in a checklist of its own", "- [ ] revise\n  - [ ] answer reviewer 2\n"],
  ])("draw their boxes alone in a checklist %s", (_where, text) => {
    renderEditor(text);
    expect(afterRules(item("answer reviewer 2"))).toEqual([]);
  });
});

// A row has no list marker, and a browser counts only items with one: the items after a task item read one short.
describe("a numbered list holding a task item", () => {
  it.each([
    ["1. intro\n2. [ ] methods\n3. results\n", ["1", "2", "3"]],
    ["0. intro\n1. [ ] methods\n2. results\n", ["0", "1", "2"]],
  ])("numbers every item as its Markdown does: %j", (text, expected) => {
    renderEditor(text);
    expect(numbers("methods")).toEqual(expected);
  });

  it("numbers its items again when one is removed", async () => {
    renderEditor("1. intro\n2. [ ] methods\n3. results\n");
    const { editor } = surface();
    let list = -1;
    editor.state.doc.descendants((node, pos) => {
      if (list < 0 && node.type.name === "orderedList") list = pos;
      return list < 0;
    });
    const first = editor.state.doc.nodeAt(list)!.firstChild!;
    act(() => { editor.view.dispatch(editor.state.tr.delete(list + 1, list + 1 + first.nodeSize)); });
    await waitFor(() => expect(numbers("methods")).toEqual(["1", "2"]));
  });
});
