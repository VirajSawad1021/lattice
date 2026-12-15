/**
 * Insert citation's picker (issue #1842): it starts on the command Settings
 * › Editor chose, and Tab, Shift+Tab or a press on a command switches it for
 * one citation without changing that choice.
 */
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, expect, it, vi } from "vitest";
import { CITATION_COMMAND_KEY } from "../editor/latex/citation-command";
import { CitationPicker } from "./citation-picker";

const items = [{ id: "knuth1984", label: "knuth1984", detail: "The TeXbook, Donald E. Knuth, 1984" }];

afterEach(() => {
  cleanup();
  localStorage.clear();
});

function openPicker() {
  const onInsert = vi.fn();
  render(<CitationPicker open items={items} onClose={vi.fn()} onInsert={onInsert} />);
  return { input: screen.getByRole("searchbox", { name: "Insert citation" }), onInsert };
}

it("starts on the command Settings chose and writes it", () => {
  localStorage.setItem(CITATION_COMMAND_KEY, JSON.stringify({ command: "parencite", template: "" }));
  const { input, onInsert } = openPicker();
  expect(input).toHaveAttribute("placeholder", "Insert \\parencite{…}");
  expect(screen.getByRole("radio", { name: "\\parencite" })).toHaveAttribute("aria-checked", "true");
  fireEvent.keyDown(input, { key: "Enter" });
  expect(onInsert).toHaveBeenCalledWith("\\parencite{knuth1984}");
});

it("switches the command for one citation with Tab and Shift+Tab, and opens on the chosen one again", () => {
  const { input, onInsert } = openPicker();
  expect(input).toHaveAttribute("placeholder", "Insert \\cite{…}");
  fireEvent.keyDown(input, { key: "Tab" });
  expect(input).toHaveAttribute("placeholder", "Insert \\parencite{…}");
  fireEvent.keyDown(input, { key: "Tab", shiftKey: true });
  fireEvent.keyDown(input, { key: "Tab", shiftKey: true });
  expect(input).toHaveAttribute("placeholder", "Insert ~\\cite{…}");
  fireEvent.keyDown(input, { key: "Enter" });
  expect(onInsert).toHaveBeenCalledWith("~\\cite{knuth1984}");

  cleanup();
  expect(openPicker().input).toHaveAttribute("placeholder", "Insert \\cite{…}");
  expect(localStorage.getItem(CITATION_COMMAND_KEY)).toBeNull();
});

it("switches to a command pressed under the list, the writer's own template among them", () => {
  localStorage.setItem(CITATION_COMMAND_KEY, JSON.stringify({ command: "cite", template: "\\autocite[p.~5]{key}" }));
  const { input, onInsert } = openPicker();
  fireEvent.click(screen.getByRole("radio", { name: "Custom" }));
  expect(input).toHaveAttribute("placeholder", "Insert \\autocite[p.~5]{…}");
  fireEvent.keyDown(input, { key: "Enter" });
  expect(onInsert).toHaveBeenCalledWith("\\autocite[p.~5]{knuth1984}");
});
