import { describe, expect, it } from "vitest";
import { latexFigureInsertion, markdownAssetInsertion, rewriteMovedDocumentAssetPaths } from "./figure-insertion";

describe("figure insertion", () => {
  it("creates editable LaTeX figure blocks with stable labels, or a custom width, caption, placement, and label", () => {
    const edit = latexFigureInsertion("before\nafter", 7, ["figures/Native UMM-converted.pdf"]);
    expect(edit.text).toBe(
      "\n\\begin{figure}[t]\n  \\centering\n  \\includegraphics[width=\\linewidth]{\\detokenize{figures/Native UMM-converted.pdf}}\n  \\caption{Describe the figure.}\n  \\label{fig:native-umm}\n\\end{figure}\n\n",
    );
    expect(edit.text.slice(0, edit.cursorOffset).endsWith("Describe the figure.")).toBe(true);

    const { text } = latexFigureInsertion("body", 0, ["figures/plot.pdf"], {
      width: "0.5\\linewidth",
      placement: "ht",
      caption: "A plot",
      label: "fig:plot",
    });
    for (const part of ["\\begin{figure}[ht]", "width=0.5\\linewidth", "\\caption{A plot}", "\\label{fig:plot}"]) {
      expect(text).toContain(part);
    }
  });

  it.each([
    ["a relative image link for renderable figures", "# Notes\nNext", 8, "figures/Native UMM.svg", "\n![Native UMM](<../figures/Native UMM.svg>)\n\n"],
    ["a regular link for PDF files", "", 0, "figures/result.pdf", "[result.pdf](<../figures/result.pdf>)\n"],
  ])("inserts Markdown assets as %s", (_name, source, position, path, expected) => {
    expect(markdownAssetInsertion(source, position, [path], "notes/method.md").text).toBe(expected);
  });

  // An image pasted on a list item's line of the source editor stood at the left margin above the item, which ended
  // the list and split it in two; it stays in the item, where the visual editor puts it.
  const image = "![screenshot](<figures/screenshot.png>)";
  it.each([
    ["under the text of a bullet item", "- 第一项\n- 第二项\n\n段落。\n", 0, `- 第一项\n\n  ${image}\n- 第二项\n\n段落。\n`],
    [
      "under a nested task item's text, at its column",
      "1. Setup\n   - [ ] Install\n2. Run\n",
      1,
      `1. Setup\n   - [ ] Install\n\n     ${image}\n2. Run\n`,
    ],
    ["under the last line of an item's wrapped text", "- A long item\n  that wraps\n- Next\n", 1, `- A long item\n  that wraps\n\n  ${image}\n- Next\n`],
    ["on the line of an item with no text yet", "- 第一项\n- \n", 1, `- 第一项\n- ${image}\n`],
    [
      "before a block nested in an item, at its indentation",
      "- 第一项\n\n  ![first](<figures/first.png>)\n",
      2,
      `- 第一项\n\n  ${image}\n\n  ![first](<figures/first.png>)\n`,
    ],
    ["before a paragraph after the list, at the margin", "- 第一项\n\n段落。\n", 2, `- 第一项\n\n${image}\n\n段落。\n`],
  ])("puts an image pasted on a list's line %s", (_name, source, line, expected) => {
    const position = source.split("\n").slice(0, line).reduce((offset, text) => offset + text.length + 1, 0);
    const edit = markdownAssetInsertion(source, position, ["figures/screenshot.png"], "notes.md");
    expect(source.slice(0, edit.from) + edit.text + source.slice(edit.from)).toBe(expected);
    expect(edit.text.slice(0, edit.cursorOffset).trimEnd().endsWith(image)).toBe(true);
  });
});

describe("moved document image paths", () => {
  const assets = new Set([
    "figures/plot.png",
    "figures/Native UMM.svg",
    "figures/My Plot.png",
    "figures/scaled-dot-product-attention.png",
    "chapters/local.png",
  ]);
  const lines = (...parts: string[]) => parts.join("\n");
  // Plain links, fenced examples, and commented images are never rebased.
  const untouched = [
    "[Download](figures/plot.png)", "```md", "![Example](figures/plot.png)", "```",
    "<!-- ![Commented](figures/plot.png) -->",
  ];

  it.each([
    [
      "rebases Markdown image destinations while preserving titles and external URLs",
      "notes.md",
      "chapters/notes.md",
      lines(
        "![Plot](figures/plot.png)",
        '![Native](<figures/Native UMM.svg> "Overview")',
        "![Remote](https://example.com/plot.png)",
        "![Encoded](figures/My%20Plot.png)",
        '<img src="figures/scaled-dot-product-attention.png" alt="Attention" width={223} />',
        ...untouched,
      ),
      lines(
        "![Plot](../figures/plot.png)",
        '![Native](<../figures/Native UMM.svg> "Overview")',
        "![Remote](https://example.com/plot.png)",
        "![Encoded](../figures/My%20Plot.png)",
        '<img src="../figures/scaled-dot-product-attention.png" alt="Attention" width={223} />',
        ...untouched,
      ),
    ],
    ["rebases Markdown images when moving back to the project root", "chapters/notes.md", "notes.md", "![Plot](../figures/plot.png)", "![Plot](figures/plot.png)"],
    [
      "keeps project-root LaTeX paths stable and rebases document-relative paths",
      "chapters/method.tex",
      "chapters/archive/method.tex",
      lines(
        "\\includegraphics{figures/plot.png}",
        "\\includegraphics[width=\\linewidth]{\\detokenize{../figures/Native UMM.svg}}",
        "% \\includegraphics{../figures/plot.png}",
      ),
      lines(
        "\\includegraphics{figures/plot.png}",
        "\\includegraphics[width=\\linewidth]{\\detokenize{../../figures/Native UMM.svg}}",
        "% \\includegraphics{../figures/plot.png}",
      ),
    ],
    ["leaves missing paths unchanged", "notes.md", "chapters/notes.md", "![Missing](missing.png)", "![Missing](missing.png)"],
    ["leaves non-document files unchanged", "notes.txt", "chapters/notes.txt", "![Plot](figures/plot.png)", "![Plot](figures/plot.png)"],
  ])("%s", (_name, from, to, source, expected) => {
    expect(rewriteMovedDocumentAssetPaths(source, from, to, assets)).toBe(expected);
  });
});
