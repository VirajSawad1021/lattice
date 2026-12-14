import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { invoke } from "@tauri-apps/api/core";
import { BibFormatButton } from "./bib-format-button";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("../app/notify", () => ({ showError: vi.fn(), showNotice: vi.fn() }));
afterEach(cleanup);
beforeEach(() => vi.mocked(invoke).mockReset());

const change = { key: "raffel2020exploring", before: "@article{raffel2020exploring,\n url={x}}", after: "@article{raffel2020exploring,\n}" };

it("previews first and writes only what was previewed when the writer applies it", async () => {
  vi.mocked(invoke).mockResolvedValueOnce({ path: "refs.bib", changes: [change], unchanged: 3, unavailable: null });
  render(<BibFormatButton path="refs.bib" />);
  fireEvent.click(screen.getByRole("button", { name: "Format .bib" }));
  await screen.findByText(/1 entries would change/);
  expect(invoke).toHaveBeenCalledTimes(1);
  expect(invoke).toHaveBeenLastCalledWith("preview_bibliography_format", { path: "refs.bib" });
  vi.mocked(invoke).mockResolvedValueOnce(1);
  fireEvent.click(screen.getByRole("button", { name: "Apply" }));
  await waitFor(() => expect(invoke).toHaveBeenLastCalledWith("apply_bibliography_format", { path: "refs.bib", previewed: [change] }));
});

it("cannot apply when the formatter is unavailable", async () => {
  vi.mocked(invoke).mockResolvedValueOnce({ path: "refs.bib", changes: [], unchanged: 0, unavailable: "bibtex-tidy is missing" });
  render(<BibFormatButton path="refs.bib" />);
  fireEvent.click(screen.getByRole("button", { name: "Format .bib" }));
  await screen.findByText("bibtex-tidy is missing");
  expect(screen.getByRole("button", { name: "Apply" })).toBeDisabled();
});
