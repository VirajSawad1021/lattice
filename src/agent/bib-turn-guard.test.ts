import { renderHook } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import {
  BIB_RECHECK_MS, beginBibTurn, bibTurnOpen, closeBibReview, endBibTurn, settleBibTurns, useBibReview,
} from "./bib-turn-guard";

const tauri = vi.hoisted(() => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({ invoke: tauri.invoke }));
const notify = vi.hoisted(() => ({ showError: vi.fn() }));
vi.mock("../app/notify", () => notify);

// LATT-282 agent-fallback: a turn's .bib changes are put back when it ends. LATT-296 review
// answer: on each idle report Lattice asks the agent service whether a turn is still live,
// and ends the guard only when none is.
const HELD = [{ id: "1", path: "refs.bib", baseline: "@misc{a,}\n", agent: "@misc{forged,}\n" }];
let root = 0;
const project = () => `/project-${root++}`;
const calls = (name: string) => tauri.invoke.mock.calls.filter(([command]) => command === name);
const review = (path: string) => renderHook(() => useBibReview(path)).result.current;

/** `ends` answers `agent_bib_guard_end` in order: null is a turn still live. */
function backend(ends: Array<typeof HELD | null> = [HELD], guarded = true) {
  tauri.invoke.mockImplementation(async (command: string) => {
    if (command === "agent_bib_guard_begin") return guarded;
    if (command === "agent_bib_guard_end") return ends.length > 1 ? ends.shift() : ends[0];
    return [];
  });
}

beforeEach(() => {
  vi.useFakeTimers();
  tauri.invoke.mockReset();
  notify.showError.mockReset();
});
afterEach(async () => {
  backend([[]]);
  await vi.runAllTimersAsync();
  for (let index = 0; index < root; index += 1) {
    await endBibTurn(`/project-${index}`);
    closeBibReview(`/project-${index}`);
  }
  vi.useRealTimers();
});

describe("the bibliography turn guard", () => {
  it("keeps guarding while the service names a live turn, and asks again on its own", async () => {
    backend([null, HELD]);
    const path = project();
    await beginBibTurn(path);
    await beginBibTurn(path);
    expect(calls("agent_bib_guard_begin")).toHaveLength(1);
    // The writer switched threads: the panel says idle, the other thread still runs.
    await endBibTurn(path);
    expect(bibTurnOpen(path)).toBe(true);
    expect(review(path)).toBeNull();
    await vi.advanceTimersByTimeAsync(BIB_RECHECK_MS);
    expect(calls("agent_bib_guard_end")).toHaveLength(2);
    expect(bibTurnOpen(path)).toBe(false);
    expect(review(path)).toEqual(HELD);
  });

  it("checks every guarded project on an idle report, each review kept to its project", async () => {
    backend();
    const left = project();
    const open = project();
    await beginBibTurn(left);
    settleBibTurns();
    await endBibTurn(left);
    expect(review(left)).toEqual(HELD);
    expect(review(open)).toBeNull();
  });

  it("guards again when a turn starts while the last one is being ended", async () => {
    backend();
    const path = project();
    await beginBibTurn(path);
    const ending = endBibTurn(path);
    const next = beginBibTurn(path);
    await Promise.all([ending, next]);
    expect(tauri.invoke.mock.calls.map(([command]) => command))
      .toEqual(["agent_bib_guard_begin", "agent_bib_guard_end", "agent_bib_guard_begin"]);
    expect(bibTurnOpen(path)).toBe(true);
  });

  it("leaves a project the sandbox already guards alone", async () => {
    backend([HELD], false);
    const path = project();
    await beginBibTurn(path);
    expect(bibTurnOpen(path)).toBe(false);
    await endBibTurn(path);
    expect(calls("agent_bib_guard_end")).toHaveLength(0);
  });

  // Each message says what to do (check the .bib files) and why.
  it("says so when the files cannot be recorded or put back", async () => {
    tauri.invoke.mockRejectedValueOnce(new Error("journal full"));
    const path = project();
    await beginBibTurn(path);
    expect(notify.showError).toHaveBeenLastCalledWith(expect.stringMatching(/will not review.*Check your \.bib files.*journal full/));
    await endBibTurn(path);
    // The turn after a failed begin is guarded again.
    await beginBibTurn(path);
    expect(calls("agent_bib_guard_begin")).toHaveLength(2);
    await endBibTurn(path);

    tauri.invoke.mockImplementation(async (command: string) => {
      if (command === "agent_bib_guard_end") throw new Error("read-only folder");
      return true;
    });
    await beginBibTurn(path);
    expect(await endBibTurn(path)).toBe("failed");
    expect(notify.showError).toHaveBeenLastCalledWith(expect.stringMatching(/Check your \.bib files.*read-only folder/));
    // LATT-296 review: the turn after a failed end is guarded again.
    tauri.invoke.mockClear();
    await beginBibTurn(path);
    expect(calls("agent_bib_guard_begin")).toHaveLength(1);
  });
});
