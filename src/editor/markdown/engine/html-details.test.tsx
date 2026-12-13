/**
 * An HTML `<details>` with Markdown inside, drawn as a fold (LATT-574 item 3).
 *
 * Clean implementation for Lattice; spec: docs/visual-editor-spec.md.
 */
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { LatticeVisualMarkdownEditor } from "./lattice-visual-editor";

afterEach(cleanup);

describe("HTML details block", () => {
  it("folds closed until its summary is pressed, and shows the Markdown body formatted", async () => {
    render(<LatticeVisualMarkdownEditor text={"<details>\n<summary>More info</summary>\n\nHidden **bold** text.\n\n</details>"} activePath="notes.md" onChangeMarkdown={vi.fn(() => true)} onUndo={() => true} onRedo={() => true} />);
    const toggle = await screen.findByRole("button", { name: "More info" });
    expect(toggle).toHaveAttribute("aria-expanded", "false");
    fireEvent.click(toggle);
    expect(toggle).toHaveAttribute("aria-expanded", "true");
    expect(screen.getByRole("group", { name: "More info" }).querySelector("strong")).toHaveTextContent("bold");
  });
});
