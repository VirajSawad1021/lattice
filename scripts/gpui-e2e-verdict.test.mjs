// @vitest-environment node
// The rules these tests state are the verdict's header in gpui-e2e-verdict.mjs
// and the GPUI e2e section of docs/agent-validation.md.
import { spawnSync } from "node:child_process";
import { chmodSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { describe, expect, it } from "vitest";
import { BATCH_OWNER, PLATFORMS, TIERS, UMBRELLAS, judge, knownFailures, rejudge, rerunModules, settle, unowned } from "./gpui-e2e-verdict.mjs";

// Step names and modules as a main run of the e2e scenario records them.
const OPENS = "the project opens through lattice-core, adopted with main.tex as its main document";
const BUILDS = "build succeeds and the PDF shows";
const [newOne, newTwo] = ["quick open ranks a typed name first and ↩ opens it", "quick open's :3 goes to line 3 of the file on screen"];
const TREE = ["opening a file in a closed folder selects its row alone and opens the folder to it", "⌘-click adds a row without opening it, and ⇧-click selects the rows shown between"];
const PDF_OUTLINE = "PDF: the Outline lists the headings, and a row opens its line and marks it in the PDF";
const FLOATS = [
  "the palette's Floats opens the panel with the chapter's floats listed",
  "Figures and Tables list their own floats, in the order the document reads them",
  "the pointer resting on a float's row opens its preview card",
  "the filter narrows the tab by label and caption, says no float matches, and clears",
  "the panel comes back on the tab it was left on",
  "a float dragged from its row into the source writes \\ref{label} where it is dropped",
  "a click on a float's row writes \\ref{label} at the source's caret, one undo step",
];
const FLOATS_STOP = "the floats module runs to its end";
const knownOnBoth = "typing in Settings' search finds a setting and Enter reveals its row";
const knownOnWindows = "a second root document's build shows its PDF, and main.tex keeps its last PDF in a tab of its own";
const flakyOnMacos = "find: typing the query finds every match and the counter reads 1/4";

const entries = [
  { step: knownOnBoth, platforms: ["macos", "windows"], reason: "failed in every main run", followup: "LEO-14" },
  { step: knownOnWindows, platforms: ["windows"], reason: "failed in every main run", followup: "LEO-15" },
  { step: flakyOnMacos, platforms: ["macos"], tier: "flaky", reason: "failed in one main run of three", followup: "LEO-14" },
];
const step = (name, passed, module = null) => ({ step: name, passed, module });
const run = (steps, extra = {}) => ({ passed: false, steps: Object.entries(steps).map(([name, passed]) => step(name, passed)), ...extra });

describe("gpui-e2e-verdict", () => {
  it("fails only on a step that is not a known failure on this platform", () => {
    const result = run({ [knownOnBoth]: false, [knownOnWindows]: false, [BUILDS]: true });
    expect(judge(result, entries, "windows")).toMatchObject({ ok: true, known: [knownOnBoth, knownOnWindows], fresh: [] });
    expect(judge(result, entries, "macos")).toMatchObject({ ok: false, known: [knownOnBoth], fresh: [knownOnWindows] });
  });

  it("reports a known failure that passed, without failing", () => {
    expect(judge(run({ [knownOnBoth]: true }), entries, "macos")).toMatchObject({ ok: true, fixed: [knownOnBoth] });
  });

  it("fails a run that did not finish or wrote nothing", () => {
    expect(judge(run({ [BUILDS]: true }, { error: "the file did not open in an editor" }), entries, "macos").ok).toBe(false);
    expect(judge(null, entries, "macos").ok).toBe(false);
  });

  it("reruns the modules of the new failures, the smoke flow for a step outside one", () => {
    const result = { steps: [
      step(TREE[0], false, "tree_selection"),
      step(TREE[1], false, "tree_selection"),
      step(BUILDS, false),
      step(knownOnBoth, false, "settings"),
      step(PDF_OUTLINE, true, "pdf"),
    ] };
    expect(rerunModules(result, [TREE[0], TREE[1], BUILDS])).toEqual(["tree_selection", "smoke"]);
  });

  it("calls a new failure that passed on the rerun flaky, and one that failed again new", () => {
    const result = run({ [newOne]: false, [newTwo]: false, [BUILDS]: true });
    const verdict = judge(result, entries, "macos");
    const context = { result, entries, platform: "macos" };
    expect(settle(verdict, run({ [newOne]: true, [newTwo]: false }), context)).toMatchObject({ ok: false, fresh: [newTwo], flaky: [newOne] });
    expect(settle(verdict, run({ [newOne]: true, [newTwo]: true }), context)).toMatchObject({ ok: true, fresh: [], flaky: [newOne, newTwo] });
    expect(settle(verdict, null, context)).toMatchObject({ ok: false, fresh: [newOne, newTwo], flaky: [] });
  });

  it("reruns a flaky-tier failure: flaky when it passes, a warning on a branch and a failure on main when it fails again", () => {
    const result = run({ [flakyOnMacos]: false, [BUILDS]: true });
    const context = { result, entries, platform: "macos" };
    const branch = judge(result, entries, "macos");
    expect(branch).toMatchObject({ ok: true, quarantined: [flakyOnMacos], fresh: [], known: [] });
    expect(settle(branch, run({ [flakyOnMacos]: true }), context)).toMatchObject({ ok: true, quarantined: [], flaky: [flakyOnMacos] });
    expect(settle(branch, run({ [flakyOnMacos]: false }), context)).toMatchObject({ ok: true, quarantined: [flakyOnMacos], flaky: [] });
    const main = judge(result, entries, "macos", { strict: true });
    expect(main.ok).toBe(false);
    expect(settle(main, run({ [flakyOnMacos]: true }), context).ok).toBe(true);
    expect(settle(main, run({ [flakyOnMacos]: false }), context).ok).toBe(false);
    expect(settle(main, null, context)).toMatchObject({ ok: false, quarantined: [flakyOnMacos] });
    expect(judge(result, entries, "windows")).toMatchObject({ ok: false, fresh: [flakyOnMacos] });
  });

  it("does not report a flaky-tier step that passed as one to take off the list", () => {
    expect(judge(run({ [flakyOnMacos]: true, [knownOnBoth]: true }), entries, "macos")).toMatchObject({ ok: true, fixed: [knownOnBoth] });
  });

  // A module that runs to its end records no step by its stop's name, so the
  // macOS stops of five modules stayed listed after fifteen nightlies in a row
  // ran each of those modules to its end: none listed them as passed.
  it("reports a listed module stop as passed when a finished run recorded the module's steps and no stop", () => {
    const listed = [{ step: FLOATS_STOP, platforms: ["macos"], reason: "an earlier step of the floats module failed", followup: "LEO-14" }];
    const ranToEnd = { passed: false, steps: [step(OPENS, true), step(FLOATS[0], true, "floats"), step(FLOATS[1], false, "floats")] };
    expect(judge(ranToEnd, listed, "macos")).toMatchObject({ known: [], fixed: [FLOATS_STOP] });
    const stopped = { passed: false, steps: [step(OPENS, true), step(FLOATS[0], true, "floats"), step(FLOATS_STOP, false, "floats")] };
    expect(judge(stopped, listed, "macos")).toMatchObject({ known: [FLOATS_STOP], fixed: [] });
    const unrestored = { passed: false, steps: [step(OPENS, true), step("harness: the starting state before the floats module is restored", false, "floats")] };
    expect(judge(unrestored, listed, "macos").fixed).toEqual([]);
    // A run that left the module out, or did not finish, says nothing of its stop.
    expect(judge({ passed: true, steps: [step(OPENS, true), step(TREE[0], true, "tree_selection")] }, listed, "macos").fixed).toEqual([]);
    expect(judge({ ...ranToEnd, error: "the window closed" }, listed, "macos").fixed).toEqual([]);
  });

  // A branch's gate failed on "the floats module runs to its end" as a new
  // failure although the floats module, rerun on a fresh fixture, passed every
  // step: a module that runs to its end records no step by that name.
  it("calls a module that stopped once flaky when its rerun runs it to its end", () => {
    const result = { passed: false, steps: [
      step(OPENS, true),
      step(BUILDS, true),
      step(FLOATS[0], true, "floats"),
      step(FLOATS[1], true, "floats"),
      { step: FLOATS_STOP, passed: false, detail: { error: "the float's row is laid out" }, module: "floats" },
    ] };
    const verdict = judge(result, entries, "macos");
    expect(verdict).toMatchObject({ ok: false, fresh: [FLOATS_STOP] });
    expect(rerunModules(result, verdict.fresh)).toEqual(["floats"]);
    const rerun = { passed: true, modules: ["floats"], steps: [step(OPENS, true), step(BUILDS, true), ...FLOATS.map((name) => step(name, true, "floats"))] };
    expect(settle(verdict, rerun, { result, entries, platform: "macos" })).toMatchObject({ ok: true, fresh: [], flaky: [FLOATS_STOP] });
  });

  // A module whose starting state could not be restored records a failed
  // `harness:` step and runs none of its steps: its rerun on a fresh fixture
  // settles it the way it settles a stop.
  it("calls a module whose start could not be restored once flaky when its rerun runs it to its end", () => {
    const HARNESS_STEP = "harness: the starting state before the floats module is restored";
    const result = { passed: false, steps: [step(OPENS, true), step(BUILDS, true), step(HARNESS_STEP, false, "floats")] };
    const verdict = judge(result, entries, "macos");
    expect(verdict).toMatchObject({ ok: false, fresh: [HARNESS_STEP] });
    expect(rerunModules(result, verdict.fresh)).toEqual(["floats"]);
    const rerun = { passed: true, modules: ["floats"], steps: [step(OPENS, true), step(BUILDS, true), ...FLOATS.map((name) => step(name, true, "floats"))] };
    expect(settle(verdict, rerun, { result, entries, platform: "macos" })).toMatchObject({ ok: true, fresh: [], flaky: [HARNESS_STEP] });
  });

  // Bounded check: every way a first run and its rerun can record a module of
  // three steps (stopped after none, one, two or all three of them, or not
  // stopped; each recorded step passed or failed; a rerun missing, one that
  // never ran the module, finished, or not finished), every listing of each step and of the stop (none,
  // failing, flaky), with and without --strict-flaky. The expected verdict is
  // worked out from the rule: each step's last run decides it, a stop's last
  // run being whether the finished rerun ran its module to its end, and the
  // steps the stop kept from running have only the rerun.
  it("passes a run only when every step no list excuses passed in its last run, for every record of a three-step module", () => {
    const module = "floats";
    const names = FLOATS.slice(0, 3);
    const records = [];
    for (const stop of [null, 0, 1, 2, 3]) {
      const count = stop ?? names.length;
      for (let bits = 0; bits < 2 ** count; bits += 1) {
        const steps = names.slice(0, count).map((name, index) => step(name, (bits & (1 << index)) !== 0, module));
        records.push(stop === null ? steps : [...steps, step(FLOATS_STOP, false, module)]);
      }
    }
    const firsts = records.map((steps) => ({ passed: false, steps: [step(OPENS, true), ...steps] }));
    const reruns = [
      null,
      { passed: true, modules: ["tree_selection"], steps: [step(OPENS, true), step(TREE[0], true, "tree_selection")] },
      // The scenario stopped in the module's setup: its own stop carries the module's name.
      { passed: false, error: "the file did not open in an editor", steps: [step(OPENS, true), step("the e2e scenario runs to its end", false, module)] },
      ...records.flatMap((steps) => [
        { passed: false, modules: [module], steps: [step(OPENS, true), ...steps] },
        { passed: false, modules: [module], error: "the window closed", steps: [step(OPENS, true), ...steps, step("the e2e scenario runs to its end", false)] },
      ]),
    ];
    const listed = [...names, FLOATS_STOP];
    const sorted = (steps) => [...steps].sort();
    let cases = 0;
    const wrong = [];
    for (let listing = 0; listing < 3 ** listed.length; listing += 1) {
      const tiers = new Map(listed.map((name, index) => [name, [null, "failing", "flaky"][Math.floor(listing / 3 ** index) % 3]]).filter(([, tier]) => tier));
      const listEntries = [...tiers].map(([name, tier]) => ({ step: name, platforms: ["macos"], ...(tier === "flaky" ? { tier } : {}), reason: "failed in a main run", followup: "LEO-14" }));
      for (const strict of [false, true]) {
        for (const first of firsts) {
          for (const again of reruns) {
            cases += 1;
            // The rule, step by step.
            const finished = again !== null && !again.error;
            const inRerun = new Map((again?.steps ?? []).map((recorded) => [recorded.step, recorded.passed]));
            const ranToEnd = finished && again.steps.some((recorded) => recorded.module === module) && !inRerun.has(FLOATS_STOP);
            const last = new Map();
            const retried = [];
            for (const recorded of first.steps) {
              if (recorded.passed) last.set(recorded.step, true);
              else if (tiers.get(recorded.step) !== "failing") {
                retried.push(recorded.step);
                last.set(recorded.step, recorded.step === FLOATS_STOP ? ranToEnd : inRerun.get(recorded.step) === true);
              }
            }
            const reached = new Set(first.steps.map((recorded) => recorded.step));
            if (retried.includes(FLOATS_STOP) && finished) {
              for (const recorded of again.steps) if (recorded.module === module && !reached.has(recorded.step)) last.set(recorded.step, recorded.passed);
            }
            const failedLast = [...last].filter(([, passed]) => !passed).map(([name]) => name);
            const want = {
              fresh: sorted(failedLast.filter((name) => !tiers.has(name))),
              quarantined: sorted(failedLast.filter((name) => tiers.get(name) === "flaky")),
              flaky: sorted(retried.filter((name) => last.get(name))),
            };
            want.ok = want.fresh.length === 0 && (!strict || want.quarantined.length === 0);
            // The verdict, as the script reaches it.
            let verdict = judge(first, listEntries, "macos", { strict });
            if (verdict.fresh.length + verdict.quarantined.length > 0) verdict = settle(verdict, again, { result: first, entries: listEntries, platform: "macos" });
            const got = { fresh: sorted(verdict.fresh), quarantined: sorted(verdict.quarantined), flaky: sorted(verdict.flaky), ok: verdict.ok };
            if (JSON.stringify(got) !== JSON.stringify(want) && wrong.length < 3) wrong.push({ first: first.steps, rerun: again, tiers: [...tiers], strict, got, want });
          }
        }
      }
    }
    expect(cases).toBe(3 ** 4 * 2 * 23 * (3 + 2 * 23));
    expect(wrong).toEqual([]);
  });

  it.skipIf(process.platform === "win32")("passes a run whose only new failure passes when the app runs its module again", () => {
    const dir = mkdtempSync(path.join(tmpdir(), "verdict-"));
    try {
      const fixture = path.join(dir, "fixture");
      mkdirSync(fixture);
      writeFileSync(path.join(fixture, "main.tex"), "x");
      const app = path.join(dir, "app");
      // Writes a passing result for whatever --only names, and records the call.
      writeFileSync(app, `#!/bin/sh\necho "$@" > "${dir}/args"\nwhile [ "$1" != "--out" ]; do shift; done\nprintf '{"passed":true,"steps":[{"step":"${TREE[0]}","passed":true}]}' > "$2"\n`);
      chmodSync(app, 0o755);
      const result = path.join(dir, "result.json");
      writeFileSync(result, JSON.stringify({ passed: false, steps: [step(TREE[0], false, "tree_selection"), step(BUILDS, true)] }));
      const verdict = spawnSync(process.execPath, [path.join(import.meta.dirname, "gpui-e2e-verdict.mjs"), "--platform", "macos", "--rerun-app", app, "--fixture", fixture, result], { encoding: "utf8", env: { ...process.env, GITHUB_STEP_SUMMARY: "" } });
      expect(verdict.stdout).toContain("0 new failure(s), 1 flaky");
      expect(verdict.stdout).toContain(`::warning title=Flaky e2e step (macos)::${TREE[0]}`);
      expect(verdict.status).toBe(0);
      expect(spawnSync("cat", [path.join(dir, "args")], { encoding: "utf8" }).stdout).toMatch(/--scenario e2e --only tree_selection --out /);
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });

  it("passes a saved verdict again only when the baseline also fails every new failure and nothing else failed", () => {
    expect(rejudge({ fresh: [newOne, newTwo], rest: true }, [newOne, newTwo, BUILDS])).toEqual({ ok: true, fresh: [] });
    expect(rejudge({ fresh: [newOne, newTwo], rest: true }, [newOne])).toEqual({ ok: false, fresh: [newTwo] });
    expect(rejudge({ fresh: [newOne], rest: false }, [newOne])).toEqual({ ok: false, fresh: [] });
  });

  it("saves the verdict for a later --rejudge, which passes only against a baseline failing the same new steps", () => {
    const dir = mkdtempSync(path.join(tmpdir(), "verdict-"));
    try {
      const script = path.join(import.meta.dirname, "gpui-e2e-verdict.mjs");
      const result = path.join(dir, "result.json");
      const saved = path.join(dir, "saved.json");
      writeFileSync(result, JSON.stringify(run({ [newOne]: false, [BUILDS]: true })));
      const first = spawnSync(process.execPath, [script, "--platform", "macos", result], { encoding: "utf8", env: { ...process.env, GITHUB_STEP_SUMMARY: "", LATTICE_E2E_VERDICT_OUT: saved } });
      expect(first.status).toBe(1);
      expect(JSON.parse(readFileSync(saved, "utf8"))).toEqual({ fresh: [newOne], rest: true });
      const again = (failing) => {
        const baseline = path.join(dir, "baseline.json");
        writeFileSync(baseline, JSON.stringify({ e2e: { failing } }));
        return spawnSync(process.execPath, [script, "--rejudge", saved, "--baseline", baseline], { encoding: "utf8" });
      };
      expect(again([newOne]).status).toBe(0);
      const still = again([BUILDS]);
      expect(still.status).toBe(1);
      expect(still.stdout).toContain(`still failing against baseline.json: ${newOne}`);
      // A step an older baseline excused is judged again by the newer one.
      const older = path.join(dir, "older.json");
      writeFileSync(older, JSON.stringify({ e2e: { failing: [newOne] } }));
      writeFileSync(result, JSON.stringify(run({ [newOne]: false, [newTwo]: false })));
      spawnSync(process.execPath, [script, "--platform", "macos", "--baseline", older, result], { encoding: "utf8", env: { ...process.env, GITHUB_STEP_SUMMARY: "", LATTICE_E2E_VERDICT_OUT: saved } });
      expect(JSON.parse(readFileSync(saved, "utf8")).fresh.toSorted()).toEqual([newOne, newTwo].toSorted());
      expect(again([newTwo]).status).toBe(1);
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });

  it.skipIf(process.platform === "win32")("warns on a checked-in flaky-tier step that fails twice, and fails on it with --strict-flaky", () => {
    const entry = knownFailures().find((candidate) => candidate.tier === "flaky");
    const [name, platform] = [entry.step, entry.platforms[0]];
    const dir = mkdtempSync(path.join(tmpdir(), "verdict-"));
    try {
      const fixture = path.join(dir, "fixture");
      mkdirSync(fixture);
      const app = path.join(dir, "app");
      writeFileSync(app, `#!/bin/sh\nwhile [ "$1" != "--out" ]; do shift; done\nprintf '%s' '${JSON.stringify({ passed: false, steps: [{ step: name, passed: false }] })}' > "$2"\n`);
      chmodSync(app, 0o755);
      const result = path.join(dir, "result.json");
      writeFileSync(result, JSON.stringify({ passed: false, steps: [step(name, false, "documents"), step(BUILDS, true)] }));
      const verdict = (...flags) => spawnSync(process.execPath, [path.join(import.meta.dirname, "gpui-e2e-verdict.mjs"), "--platform", platform, ...flags, "--rerun-app", app, "--fixture", fixture, result], { encoding: "utf8", env: { ...process.env, GITHUB_STEP_SUMMARY: "" } });
      const branch = verdict();
      expect(branch.stdout).toContain(`::warning title=Flaky-tier e2e step failed twice (${platform})::${name}`);
      expect(branch.status).toBe(0);
      const main = verdict("--strict-flaky");
      expect(main.stdout).toContain(`::error title=Flaky-tier e2e step failed twice on main (${platform})::${name}`);
      expect(main.status).toBe(1);
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });

  it("gives every checked-in entry a platform, a reason and an owner, once per platform", () => {
    const list = knownFailures();
    expect(list.length).toBeGreaterThan(0);
    for (const entry of list) {
      expect(entry.platforms.length, entry.step).toBeGreaterThan(0);
      expect(entry.platforms.every((platform) => PLATFORMS.includes(platform)), entry.step).toBe(true);
      expect(entry.reason.trim(), entry.step).not.toBe("");
      expect(entry.followup, entry.step).toMatch(/^([A-Z]+-\d+|pre-release)$/);
      expect(UMBRELLAS, `${entry.step} hangs on a per-platform umbrella issue`).not.toContain(entry.followup);
      expect(TIERS, entry.step).toContain(entry.tier ?? "failing");
    }
    // A step may have one entry per platform (known on one, flaky on the other), never two for one platform.
    const pairs = list.flatMap((entry) => entry.platforms.map((platform) => `${platform} ${entry.step}`));
    expect(new Set(pairs).size).toBe(pairs.length);
  });

  it("names the known steps whose owner is an umbrella or missing", () => {
    const entries = [
      { step: "a", platforms: ["macos"], followup: "LEO-14" },
      { step: "b", platforms: ["macos"], followup: "LATT-309" },
      { step: "c", platforms: ["macos"] },
    ];
    expect(unowned(["a", "b", "c"], entries, "macos")).toEqual(["a", "c"]);
  });

  it("counts a step in the pre-release batch as owned", () => {
    const entries = [
      { step: "a", platforms: ["macos"], followup: BATCH_OWNER },
      { step: "b", platforms: ["windows"], followup: BATCH_OWNER },
    ];
    expect(unowned(["a"], entries, "macos")).toEqual([]);
    expect(unowned(["a"], entries, "windows")).toEqual(["a"]);
  });
});
