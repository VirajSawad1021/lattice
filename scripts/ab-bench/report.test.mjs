// Intent: a table of numbers measured on a GitHub-hosted runner says they come from a small virtual
// Mac (3 M1 cores), so whoever quotes them can say so. The machine below is what the macos-15 runner
// reported; the expected lines are typed by hand.
import { spawnSync } from "node:child_process";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import os from "node:os";
import path from "node:path";
import { assert, test } from "vitest";
import { machineLine, summaryOf, tableOf } from "./report.mjs";

const runner = { model: "VirtualMac2,1", chip: "Apple M1 (Virtual)", cores: 3, memoryGiB: 7, virtual: true, runner: { image: "macos15", imageVersion: "20261207.0585.1" } };

test("a hosted runner's results name it as a 3-core M1 virtual machine, slower and noisier than a person's Mac", () => {
  assert.strictEqual(
    machineLine(runner),
    "**Machine**: a GitHub-hosted macOS runner (macos15 20261207.0585.1): Apple M1 (Virtual), 3 cores, 7 GiB, a virtual machine with virtual graphics. Both apps ran on it one at a time, so the comparison is fair, but its times are slower and noisier than a person's Mac would give.",
  );
});

test("a real Mac's results name the Mac without the virtual machine's caveat", () => {
  assert.strictEqual(machineLine({ model: "Mac14,3", chip: "Apple M2", cores: 8, memoryGiB: 16, virtual: false, runner: null }), "**Machine**: a Mac14,3: Apple M2, 8 cores, 16 GiB.");
});

test("the table says which machine it came from before its first row", () => {
  const table = tableOf({ complete: true, mode: "full", screenRedraw: true, machine: runner, summary: summaryOf([]) }).split("\n");
  assert.strictEqual(table[0], machineLine(runner));
  assert.match(table[2], /^\| Metric \|/);
});

// The bug this guards: on the runner the native app's big.pdf page came after more than 30 s in two sessions of
// eight, those sessions gave no settled reading, and the table's n=6 did not say that two slower sessions were left out.
test("a reading some sessions did not give is counted against the kept sessions", () => {
  // The native app's settled readings for big.pdf on one runner, in ms; null where the page did not settle in time.
  const settled = [null, 545, 638, 550, 21135, null, 489, 235];
  const samples = settled.map((ms, round) => ({ round: round + 1, which: "B", measured: { bigPdf: { firstChangeMs: 67, settledMs: ms } } }));
  const table = tableOf({ complete: true, mode: "full", machine: runner, summary: summaryOf(samples) }).split("\n");
  assert.include(table, "| Open a 200-page PDF, Quick Open to settled (ms) | not measured | 548 (235–21135, n=6 of 8) |");
});

// The bug this guards: once the footprint row was added, `table` threw on every results file saved before it, such as
// the runs behind the published comparison.
test("a results file saved before a metric existed tables that metric as not measured", () => {
  // The native app's working memory in one runner session, in MiB, from a results file without footprints.
  const summary = summaryOf([{ round: 1, which: "B", measured: {}, workingMemoryMiB: 567.5 }]);
  delete summary.workingFootprint;
  const table = tableOf({ complete: true, mode: "full", machine: runner, summary }).split("\n");
  assert.include(table, "| Memory after the steps (light: with the fixture project open), processes the app started (MiB) | not measured | 568 (568–568, n=1) |");
  assert.include(table, "| Footprint at that moment, as Activity Monitor counts memory (MiB) | not measured | not measured |");
});

// The bug this guards: every full run of the workflow ended failed because its two hosted machines differed in speed
// (one took 47% to 74% of the other's time), though both measured every step. Medians that differ exit 3, which the
// workflow reports as a warning; a run that cannot be compared exits 2, which fails it.
const CLI = path.resolve(import.meta.dirname, "..", "ab-bench.mjs");
// Two medians from one run's machines (ms and MiB): compile differed between them, memory agreed.
const machineOne = { compile: { A: { median: 2449.84 } }, workingMemory: { B: { median: 479.82 } } };
const machineTwo = { compile: { A: { median: 1618.78 } }, workingMemory: { B: { median: 477.24 } } };

function compare(one, two) {
  const dir = mkdtempSync(path.join(os.tmpdir(), "ab-bench-compare-"));
  try {
    const files = [one, two].map((result, i) => {
      const file = path.join(dir, `machine-${i + 1}.json`);
      writeFileSync(file, JSON.stringify(result));
      return file;
    });
    return spawnSync(process.execPath, [CLI, "compare", ...files], { encoding: "utf8" });
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

test("two complete runs whose medians differ exit 3 and name the medians that differ", () => {
  const run = compare({ complete: true, samples: [], summary: machineOne }, { complete: true, samples: [], summary: machineTwo });
  assert.strictEqual(run.status, 3);
  assert.deepStrictEqual(run.stdout.trim().split("\n"), [
    "FAIL Compile to PDF (ms) A: 2449.84 vs 1618.78",
    "ok   Memory after the steps (light: with the fixture project open), processes the app started (MiB) B: 479.82 vs 477.24",
  ]);
});

test("a run that stopped early cannot be compared and exits 2", () => {
  const run = compare({ complete: true, samples: [], summary: machineOne }, { complete: false, samples: new Array(5).fill({}), summary: machineTwo });
  assert.strictEqual(run.status, 2);
  assert.include(run.stdout, "is not a complete run (it stopped after 5 sessions)");
});

// The bug this guards: runs before the screen redraw read the native app's Markdown source and big.pdf opens at 8-21 s
// in some sessions, when the app had drawn them in under a second, and their tables did not say so.
test("a full run without the screen redraw says its native times can read slow, and one with it does not", () => {
  const without = tableOf({ complete: true, mode: "full", machine: runner, summary: summaryOf([]) });
  assert.include(without, "**No screen redraw**: on a virtual Mac, a frame the native app draws with no key pressed can wait for another change on the screen");
  const withRedraw = tableOf({ complete: true, mode: "full", screenRedraw: true, machine: runner, summary: summaryOf([]) });
  assert.notInclude(withRedraw, "No screen redraw");
  assert.notInclude(tableOf({ complete: true, mode: "light", machine: runner, summary: summaryOf([]) }), "No screen redraw");
});

test("a full run with the screen redraw cannot be compared with one from before it, and exits 2", () => {
  const run = compare({ complete: true, mode: "full", screenRedraw: true, samples: [], summary: machineOne }, { complete: true, mode: "full", samples: [], summary: machineOne });
  assert.strictEqual(run.status, 2);
  assert.match(run.stdout, /^FAIL only \S+machine-1\.json kept the screen redrawing/m);
  const both = compare({ complete: true, mode: "full", screenRedraw: true, samples: [], summary: machineOne }, { complete: true, mode: "full", screenRedraw: true, samples: [], summary: machineOne });
  assert.strictEqual(both.status, 0);
});
