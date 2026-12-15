/**
 * Settings › Editor › Citation command (issue #1842): the command Insert
 * citation writes, kept for every window and the next launch, and the
 * writer's own template while Custom is chosen.
 */
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, expect, it } from "vitest";
import { CITATION_COMMAND_KEY } from "../editor/latex/citation-command";
import { CitationCommandSettings } from "./citation-command-settings";

afterEach(() => {
  cleanup();
  localStorage.clear();
});

const stored = () => JSON.parse(localStorage.getItem(CITATION_COMMAND_KEY) ?? "null");

async function choose(option: string) {
  const trigger = screen.getByRole("combobox", { name: "Citation command" });
  trigger.focus();
  fireEvent.keyDown(trigger, { key: "ArrowDown" });
  fireEvent.click(await screen.findByRole("option", { name: option }));
}

it("keeps the command chosen, and starts Custom from it", async () => {
  render(<CitationCommandSettings />);
  expect(screen.getByRole("combobox", { name: "Citation command" })).toHaveTextContent("\\cite{…}");

  await choose("\\textcite{…}");
  expect(stored()).toEqual({ command: "textcite", template: "" });

  await choose("Custom…");
  expect(stored()).toEqual({ command: "custom", template: "\\textcite{key}" });
  const template = screen.getByRole("textbox", { name: "Citation template" });
  expect(template).toHaveValue("\\textcite{key}");

  fireEvent.change(template, { target: { value: "\\autocite[p.~5]{key}" } });
  expect(stored()).toEqual({ command: "custom", template: "\\autocite[p.~5]{key}" });
  expect(screen.queryByRole("status")).not.toBeInTheDocument();
});

it("says a template without {key} writes \\cite until it has one", () => {
  localStorage.setItem(CITATION_COMMAND_KEY, JSON.stringify({ command: "custom", template: "\\autocite{}" }));
  render(<CitationCommandSettings />);
  expect(screen.getByRole("status")).toHaveTextContent(
    "Write {key} on one line where the citation key goes. Until then, Insert citation writes \\cite{…}.",
  );
});
