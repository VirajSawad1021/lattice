import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { invoke } from "@tauri-apps/api/core";
import { CitationFormatSettings } from "./citation-format-settings";
import { defaultCitationFormat, parseCitationFormat } from "../papers/citation-format";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
afterEach(cleanup);
beforeEach(() => { vi.mocked(invoke).mockReset().mockResolvedValue(defaultCitationFormat); });

it("shows the captain's defaults and saves a picked preset and name order", async () => {
  render(<CitationFormatSettings />);
  await waitFor(() => expect(invoke).toHaveBeenCalledWith("get_citation_format"));
  expect(screen.getByRole("tab", { name: "Common" })).toHaveAttribute("aria-selected", "true");
  expect(screen.getByRole("tab", { name: "Last, First" })).toHaveAttribute("aria-selected", "true");
  fireEvent.click(screen.getByRole("tab", { name: "Custom" }));
  expect(invoke).toHaveBeenLastCalledWith("set_citation_format", { format: { ...defaultCitationFormat, preset: "custom" } });
  fireEvent.click(await screen.findByRole("checkbox", { name: "URL" }));
  expect(invoke).toHaveBeenLastCalledWith("set_citation_format", {
    format: { ...defaultCitationFormat, preset: "custom", customFields: ["volume", "number", "pages", "doi", "arxiv"] },
  });
});

it("reads a reply that is not a setting as the defaults", () => {
  expect(parseCitationFormat({ openalex: "anonymous" })).toEqual(defaultCitationFormat);
  expect(parseCitationFormat({ preset: "minimal", nameOrder: "bogus" })).toMatchObject({ preset: "minimal", nameOrder: "last-first" });
});
