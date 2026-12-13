import { readFileSync } from "node:fs";
import { IDLE_CPU_FLOOR, repeatsAgree, summarize } from "./stats.mjs";

/** The report side of ab-bench: the summary of a run's samples, its Markdown table and the 10% repeat check of two runs. */
const METRICS = [
  // Both modes launch into the fixture project, so the launch's settled screen is the project open.
  ["launch", "Start into the project to first window (ms; cold only after purge)", (s) => s.measured.launch?.firstChangeMs],
  ["launchSettled", "Start into the project to settled: the project open (ms)", (s) => s.measured.launch?.settledMs],
  ["markdownSource", "Open large.md as source, Quick Open to settled (ms)", (s) => s.measured.markdownSource?.settledMs],
  ["markdownVisual", "Switch large.md to Visual, to settled (ms)", (s) => s.measured.markdownVisual?.settledMs],
  ["bigPdf", "Open a 200-page PDF, Quick Open to settled (ms)", (s) => s.measured.bigPdf?.settledMs],
  ["compile", "Compile to PDF (ms)", (s) => s.measured.compile?.ms],
  ["workingMemory", "Memory after the steps (light: with the fixture project open), processes the app started (MiB)", (s) => s.workingMemoryMiB],
  ["workingFootprint", "Footprint at that moment, as Activity Monitor counts memory (MiB)", (s) => s.workingFootprintMiB],
  ["idleMemory", "Memory after 60 s idle (MiB)", (s) => s.idleMemoryMiB],
  ["idleCpu", "Idle CPU over 60 s (% of one core)", (s) => s.idleCpuPercent],
];

export function summaryOf(samples) {
  const summary = {};
  for (const [id, , pick] of METRICS) {
    summary[id] = {};
    for (const which of ["A", "B"]) {
      const sessions = samples.filter((s) => s.which === which);
      const values = sessions.map(pick).filter((v) => typeof v === "number");
      // of: the kept sessions, so a reading that some sessions did not give (a screen still changing when its window
      // ended) is seen to be missing from the median, which then leaves out the slowest sessions.
      summary[id][which] = values.length ? { ...summarize(values), of: sessions.length } : null;
    }
  }
  return summary;
}

const count = (s) => (s.of > s.n ? `n=${s.n} of ${s.of}` : `n=${s.n}`);
const fmt = (s) => (s ? `${s.median.toFixed(s.median < 10 ? 2 : 0)} (${s.min.toFixed(s.min < 10 ? 2 : 0)}–${s.max.toFixed(s.max < 10 ? 2 : 0)}, ${count(s)})` : "not measured");

/** The machine the numbers come from, said with them: a hosted runner is a small virtual Mac, so its times are slower and noisier than a person's Mac. */
export function machineLine(machine) {
  if (!machine) return null;
  const where = machine.runner ? `a GitHub-hosted macOS runner (${[machine.runner.image, machine.runner.imageVersion].filter(Boolean).join(" ") || "image unknown"})` : `a ${machine.model}`;
  const line = `**Machine**: ${where}: ${machine.chip}, ${machine.cores} cores, ${machine.memoryGiB} GiB`;
  if (!machine.virtual) return `${line}.`;
  return `${line}, a virtual machine with virtual graphics. Both apps ran on it one at a time, so the comparison is fair, but its times are slower and noisier than a person's Mac would give.`;
}

// Runs before the redraw (scripts/ab-bench/redraw.mjs) carry no screenRedraw field.
const NO_REDRAW = "**No screen redraw**: on a virtual Mac, a frame the native app draws with no key pressed can wait for another change on the screen, so its project open, Markdown source and PDF times can read seconds slower than the app drew them (docs/ab-benchmark.md).";

export function tableOf(result, sizes) {
  const partial = result.complete === true ? [] : [`**Partial run**: it stopped after ${result.samples.length} kept sessions; do not quote these numbers.`, ""];
  if (result.mode === "light") partial.push("**Light mode**: launch into the fixture project is timed to the first window from the window list with no purge, so it is a warm-cache launch. Memory and CPU are summed over the app's processes; the classic app's memory includes its Node agent sidecar and any agent command-line tools that sidecar starts with the account's sign-ins, so it depends on which tools the account has. The project open, Markdown, PDF and compile times need the full mode, which runs on a GitHub-hosted runner.", "");
  const machine = machineLine(result.machine);
  if (machine) partial.push(machine, "");
  if (result.mode === "full" && result.screenRedraw !== true) partial.push(NO_REDRAW, "");
  const label = (which) => (result.apps ? `${result.apps[which].version} (${result.apps[which].build})` : which);
  const rows = [`| Metric | A: ${label("A")} median (range) | B: ${label("B")} median (range) |`, "| --- | --- | --- |"];
  // A results file saved before a metric was added has no summary for it.
  for (const [id, label] of METRICS) rows.push(`| ${label} | ${fmt(result.summary[id]?.A)} | ${fmt(result.summary[id]?.B)} |`);
  if (sizes) {
    const [a, b] = sizes;
    rows.push(`| Installed size (MiB on disk) | ${a.installedMiB.toFixed(0)} | ${b.installedMiB.toFixed(0)} |`, `| DMG (MB) | ${a.dmgMB.toFixed(1)} | ${b.dmgMB.toFixed(1)} |`, `| Update archive (MB) | ${a.updateMB.toFixed(1)} | ${b.updateMB.toFixed(1)} |`);
  }
  return [...partial, ...rows].join("\n");
}

// Exits 3 when the only failures are medians more than 10% apart, and 2 when the two runs cannot be compared: one
// stopped early, only one kept the screen redrawing, a metric was measured in only one of them, or nothing was
// measured in both. Two hosted runners of one label have run the same steps up to twice as fast as each other, so the
// workflow warns on 3 and fails on any other non-zero exit, such as Node's 1 for an unreadable file.
export function compareCommand(first, second) {
  const results = [first, second].map((file) => JSON.parse(readFileSync(file, "utf8")));
  const [one, two] = results.map((result) => result.summary);
  let sound = true;
  let agreed = true;
  results.forEach((result, i) => {
    if (result.complete !== true) {
      sound = false;
      console.log(`FAIL ${[first, second][i]} is not a complete run (it stopped after ${result.samples.length} sessions)`);
    }
  });
  const redrew = results.map((result) => result.screenRedraw === true);
  if (results[0].mode === "full" && results[1].mode === "full" && redrew[0] !== redrew[1]) {
    sound = false;
    console.log(`FAIL only ${redrew[0] ? first : second} kept the screen redrawing, which changes the native app's times`);
  }
  let compared = 0;
  for (const [id, label] of METRICS) {
    for (const which of ["A", "B"]) {
      const [x, y] = [one[id]?.[which], two[id]?.[which]];
      if (!x && !y) continue;
      if (!x || !y) {
        sound = false;
        console.log(`FAIL ${label} ${which}: measured in only one of the two runs`);
        continue;
      }
      const agree = repeatsAgree(x.median, y.median, 0.1, id === "idleCpu" ? IDLE_CPU_FLOOR : 0);
      agreed &&= agree;
      compared += 1;
      console.log(`${agree ? "ok  " : "FAIL"} ${label} ${which}: ${x.median.toFixed(2)} vs ${y.median.toFixed(2)}`);
    }
  }
  if (compared === 0) {
    console.log("FAIL nothing was measured in both runs");
    sound = false;
  }
  process.exit(!sound ? 2 : agreed ? 0 : 3);
}
