import { describe, expect, it } from "vitest";
import { pauseProblems } from "./check-e2e-pauses.mjs";

// The rule's source: the captain's ask (LATT-299) that the e2e scenario wait for conditions, with real-time waits kept only when they say why.
describe("pauseProblems", () => {
  it("refuses a fixed pause", () => {
    expect(pauseProblems("self.pause(cx, Duration::from_millis(300)).await;\n")).toEqual([expect.objectContaining({ line: 1 })]);
  });

  it("accepts a condition wait and a real-time wait with a reason, across lines", () => {
    const source = `self.flushed(cx).await;
self.wait_for(cx, Duration::from_secs(5), |_, _| true).await;
self.real_time(
    cx,
    REPEAT_DELAY,
    "the held key repeats only after the system's repeat delay",
)
.await;
`;
    expect(pauseProblems(source)).toEqual([]);
  });

  it("refuses a real-time wait with no reason or a one-word reason", () => {
    expect(pauseProblems('self.real_time(cx, D, "wait").await;')).toHaveLength(1);
    expect(pauseProblems("self.real_time(cx, D, REASON).await;")).toHaveLength(1);
  });

  it("refuses a bare sleep unless a real-time comment explains it", () => {
    expect(pauseProblems("sleep(cx, D).await;")).toHaveLength(1);
    expect(pauseProblems("// real-time: the poll loop ticks every 50 ms\nsleep(cx, D).await;")).toEqual([]);
  });

  it("ignores a pause named in a comment or a string", () => {
    expect(pauseProblems('// no .pause(cx) here\nlet s = ".pause(";\n')).toEqual([]);
  });
});
