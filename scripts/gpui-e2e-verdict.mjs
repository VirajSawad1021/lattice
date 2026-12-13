#!/usr/bin/env node
/**
 * `node scripts/gpui-e2e-verdict.mjs --platform macos|windows|linux RESULT.json`:
 * whether a GPUI e2e run failed anything that passes on main.
 *
 * `scripts/gpui-e2e-known-failures.json` lists the steps that fail on main
 * on the hosted runners, each with its platforms, the reason and its owner:
 * the pre-release batch for a test or environment failure, or the task that
 * owns the fix for a product bug. Main is red on them today, so a plain `.passed` check
 * failed every branch and every red needed a hand diff against main. This
 * fails only for:
 *
 *   - a step that failed and is not listed for this platform;
 *   - a run that did not finish (`error` in the result, or no result).
 *
 * The listed steps that failed are reported apart, and a listed step that
 * passed is reported as one to take off the list; a listed stop
 * (`the <module> module runs to its end`) passed when a run that finished
 * recorded the module's steps and no stop for it. Everything that passes on
 * main stays enforced: a step joins the list only with the main run that
 * shows it failing.
 *
 * An entry with `"tier": "flaky"` is a step that passes on main more often
 * than not but fails the hosted runners now and then for reasons outside the
 * change (a clipboard read, a dialog's focus, a TeX package fetched on first
 * use). Such a step that fails is rerun with its module (with `--rerun-app`)
 * and is flaky when it passes there. One that fails both times is a warning
 * on a branch, listed in the summary, and fails the run under
 * `--strict-flaky`, which gpui.yml passes on main, so a step that really
 * broke still turns main red with the commit that broke it. A flaky-tier step
 * that passes is not reported as one to take off the list.
 *
 * `--baseline FILE` adds the e2e steps a local main baseline record fails
 * (scripts/gpui-main-baseline.mjs's known-failures@<sha>.json) to the known
 * ones, for a run on a developer's Mac rather than a hosted runner.
 *
 * With $LATTICE_E2E_VERDICT_OUT set, the verdict is also saved there as
 * `{ fresh, rest }`: the failures the checked-in list does not excuse (the
 * new ones left after the rerun, and those only `--baseline` excused), and whether
 * everything else passed (the run finished, no flaky-tier step counted, the
 * quit saved). `--rejudge SAVED --baseline FILE` judges that saved verdict
 * again with FILE's failing steps known too, without running anything: ci:local
 * judges a branch's whole e2e against an older baseline first and records the
 * merge base's own only when new failures are left (scripts/ci-local.mjs).
 *
 * `--rerun-app BIN --fixture DIR` reruns, once, the modules of the steps that
 * failed and are not listed (`--only`, in a fresh copy of the fixture), and a
 * step that passes the second time is reported as flaky rather than new. The
 * hosted Windows runner fails a different handful of steps on most runs; one
 * rerun tells those from a change that broke a step. A module that stopped
 * part way (`the <module> module runs to its end`) is flaky the same way when
 * the rerun runs it to its end, and the rerun alone judges the module's steps
 * the stop kept from running. A run that did not finish is not rerun.
 *
 * `--check-quit` also checks what the scenario cannot check from inside:
 * once the app has quit, the file holds the text typed just before
 * (`after_quit`), as gpui/script/e2e and gpui.yml do. With
 * $GITHUB_STEP_SUMMARY set, the verdict is written there too.
 */
import { spawnSync } from "node:child_process";
import { appendFileSync, cpSync, mkdtempSync, readFileSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { parseE2e } from "./gpui-main-baseline.mjs";
import { isMain } from "./lib/util.mjs";

const repo = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
export const PLATFORMS = ["macos", "windows", "linux"];

export function knownFailures(file = path.join(repo, "scripts", "gpui-e2e-known-failures.json")) {
  return JSON.parse(readFileSync(file, "utf8")).steps;
}

export const TIERS = ["failing", "flaky"];

/** The per-platform issues that once stood as every macOS, Windows and Linux entry's owner; a task of one cause owns an entry, never one of these. */
export const UMBRELLAS = ["LEO-14", "LEO-15", "LEO-129"];

/**
 * The owner of every step that fails for a test or environment reason rather
 * than a product bug: one pre-release batch, which one task takes before a
 * release. A product bug's entry names the task that owns its fix instead.
 */
export const BATCH_OWNER = "pre-release";

/** The known `steps` with no owner on `platform`: no followup, or an umbrella one. The batch owner counts as an owner. */
export function unowned(steps, entries, platform) {
  const owner = new Map(entries.filter((entry) => entry.platforms.includes(platform)).map((entry) => [entry.step, entry.followup]));
  return steps.filter((step) => !owner.get(step) || UMBRELLAS.includes(owner.get(step)));
}

const passes = (verdict) => !verdict.error && verdict.total > 0 && verdict.fresh.length === 0 && (!verdict.strict || verdict.quarantined.length === 0);

/**
 * The run's failures split into new ones, known ones and flaky-tier ones
 * (`quarantined`: still to rerun, or failed again after the rerun), and the
 * known failing steps that passed. `strict` fails the run on a flaky-tier
 * step that failed.
 */
export function judge(result, entries, platform, { strict = false } = {}) {
  const parsed = parseE2e(result);
  const tiers = new Map(entries.filter((entry) => entry.platforms.includes(platform)).map((entry) => [entry.step, entry.tier ?? "failing"]));
  const ran = new Set((result?.steps ?? []).map((step) => step.step));
  // A module that runs to its end records no step by its stop's name, so a
  // listed stop would never read as passed and stay on the list for good.
  for (const module of finishedModules(result)) ran.add(stopOf(module));
  const known = parsed.failing.filter((step) => tiers.get(step) === "failing");
  const quarantined = parsed.failing.filter((step) => tiers.get(step) === "flaky");
  const fresh = parsed.failing.filter((step) => !tiers.has(step));
  const fixed = [...tiers].filter(([step, tier]) => tier === "failing" && ran.has(step) && !parsed.failing.includes(step)).map(([step]) => step);
  const verdict = { total: parsed.total, error: parsed.error ?? null, known, fresh, fixed, flaky: [], quarantined, strict };
  return { ...verdict, ok: passes(verdict) };
}

/** The modules to rerun for the new failures: `smoke` for a step outside any module. */
export function rerunModules(result, fresh) {
  const modules = new Set();
  for (const step of result?.steps ?? []) {
    if (fresh.includes(step.step) && step.passed !== true) modules.add(step.module ?? "smoke");
  }
  return [...modules];
}

/** The step `run_modules` (gpui/crates/lattice-gpui/src/scenario/e2e.rs) records, failed, for a module that stopped part way; it never records it passed. */
const stopOf = (module) => `the ${module} module runs to its end`;

/** The prefix of the steps `run_modules` records, failed, when a module's starting state could not be restored; like the stop, a module's rerun that ran it to its end settles them. */
const HARNESS = "harness: ";

/** A step that says its module did not run (or not to its end): its stop, or a restore it could not make. */
const stopsModule = (step) => Boolean(step.module) && (step.step === stopOf(step.module) || step.step.startsWith(HARNESS));

/**
 * The modules a run ran to their end: it recorded steps of theirs and no
 * stop. Only a run that finished says so: a scenario that stops in a
 * module's setup records its own stop under that module's name.
 */
function finishedModules(run) {
  if (!run || run.error) return new Set();
  const ran = new Set();
  const stopped = new Set();
  for (const step of run.steps ?? []) {
    if (step.module) (stopsModule(step) ? stopped : ran).add(step.module);
  }
  return new Set([...ran].filter((module) => !stopped.has(module)));
}

/**
 * The verdict once the rerun is in: a new or flaky-tier failure that passed
 * there is flaky, and so is a module's stop when the rerun ran that module to
 * its end. The steps a stopped module never reached in `result` have no first
 * run, so a rerun that finished judges them alone, with `entries` for
 * `platform` as `judge` does: one that fails there and no list excuses is new.
 */
export function settle(verdict, rerun, { result, entries, platform }) {
  const retried = [...verdict.fresh, ...verdict.quarantined];
  const first = result?.steps ?? [];
  const stops = first.filter((step) => stopsModule(step) && retried.includes(step.step));
  const stopped = new Set(stops.map((step) => step.module));
  const finished = finishedModules(rerun);
  const passed = new Set([...(rerun?.steps ?? []).filter((step) => step.passed === true).map((step) => step.step), ...stops.filter((step) => finished.has(step.module)).map((step) => step.step)]);
  const reached = new Set(first.map((step) => step.step));
  const skipped = rerun && !rerun.error ? (rerun.steps ?? []).filter((step) => stopped.has(step.module) && !reached.has(step.step)) : [];
  const late = judge({ steps: skipped }, entries, platform, { strict: verdict.strict });
  const settled = {
    ...verdict,
    fresh: [...verdict.fresh.filter((step) => !passed.has(step)), ...late.fresh],
    quarantined: [...verdict.quarantined.filter((step) => !passed.has(step)), ...late.quarantined],
    known: [...verdict.known, ...late.known],
    fixed: [...verdict.fixed, ...late.fixed],
    flaky: retried.filter((step) => passed.has(step)),
  };
  return { ...settled, ok: passes(settled) };
}

export function rerun(app, fixture, modules, env = process.env) {
  const dir = mkdtempSync(path.join(tmpdir(), "gpui-e2e-rerun-"));
  const project = path.join(dir, "e2e-project");
  const out = path.join(dir, "rerun.json");
  cpSync(fixture, project, { recursive: true });
  console.log(`gpui-e2e-verdict: rerunning ${modules.join(", ")} once`);
  spawnSync(app, [project, "--scenario", "e2e", "--only", modules.join(","), "--out", out], { stdio: "inherit", env, timeout: 15 * 60_000 });
  try {
    return JSON.parse(readFileSync(out, "utf8"));
  } catch {
    console.log("gpui-e2e-verdict: the rerun wrote no result");
    return null;
  }
}

/** A saved verdict (`{ fresh, rest }`) judged again with `failing` known too: whether it passes, and the new failures still left. */
export function rejudge(saved, failing) {
  const known = new Set(failing);
  const fresh = saved.fresh.filter((step) => !known.has(step));
  return { ok: saved.rest === true && fresh.length === 0, fresh };
}

function main() {
  const argv = process.argv.slice(2);
  const platform = argv.includes("--platform") ? argv[argv.indexOf("--platform") + 1] : null;
  const value = (flag) => (argv.includes(flag) ? argv[argv.indexOf(flag) + 1] : null);
  const baselineFile = value("--baseline");
  if (argv.includes("--rejudge")) {
    const baseline = JSON.parse(readFileSync(baselineFile, "utf8"));
    const verdict = rejudge(JSON.parse(readFileSync(value("--rejudge"), "utf8")), baseline.e2e?.failing ?? []);
    console.log(verdict.ok ? `gpui-e2e-verdict: every new failure also fails in ${path.basename(baselineFile)}` : `gpui-e2e-verdict: still failing against ${path.basename(baselineFile)}: ${verdict.fresh.join("; ") || "the run itself (it did not finish, a flaky-tier step counted, or the quit did not save)"}`);
    process.exitCode = verdict.ok ? 0 : 1;
    return;
  }
  const app = value("--rerun-app");
  const fixture = value("--fixture");
  const file = argv.filter((arg, index) => !arg.startsWith("--") && !["--platform", "--baseline", "--rerun-app", "--fixture"].includes(argv[index - 1])).at(-1);
  if (Boolean(app) !== Boolean(fixture)) throw new Error("--rerun-app and --fixture go together");
  if (!PLATFORMS.includes(platform) || !file) throw new Error("usage: gpui-e2e-verdict.mjs --platform macos|windows|linux [--check-quit] [--strict-flaky] [--baseline FILE] [--rerun-app BIN --fixture DIR] RESULT.json");
  let result = null;
  try {
    result = JSON.parse(readFileSync(file, "utf8"));
  } catch {
    // judge() reports the missing result.
  }
  const entries = knownFailures();
  if (baselineFile) {
    const record = JSON.parse(readFileSync(baselineFile, "utf8"));
    for (const step of record.e2e?.failing ?? []) {
      entries.push({ step, platforms: [platform], reason: "fails in this machine's main baseline", followup: path.basename(baselineFile) });
    }
  }
  let verdict = judge(result, entries, platform, { strict: argv.includes("--strict-flaky") });
  const retry = [...verdict.fresh, ...verdict.quarantined];
  if (app && retry.length && !verdict.error) verdict = settle(verdict, rerun(app, fixture, rerunModules(result, retry)), { result, entries, platform });
  const reasons = new Map(entries.filter((entry) => entry.platforms.includes(platform)).map((entry) => [entry.step, entry]));
  const twice = app ? "failed twice" : "failed, not rerun";
  const lines = [`${verdict.total} steps on ${platform}: ${verdict.fresh.length} new failure(s), ${verdict.flaky.length} flaky (passed on a rerun), ${verdict.quarantined.length} of the flaky tier ${twice}${verdict.strict ? " (counted on main)" : " (not counted on a branch)"}, ${verdict.known.length} known (scripts/gpui-e2e-known-failures.json), ${verdict.fixed.length} known that passed.`];
  if (verdict.error || !result) lines.push(`The scenario did not finish: ${verdict.error ?? "no result was written"}`);
  let quitSaved = true;
  if (argv.includes("--check-quit")) {
    const quit = result?.after_quit;
    let saved = false;
    try {
      saved = Boolean(quit?.file) && readFileSync(quit.file, "utf8").includes(quit.text);
    } catch {
      // Not saved.
    }
    if (!saved) {
      verdict.ok = false;
      quitSaved = false;
      lines.push(`Quitting did not save ${quit?.file ?? "the document"}.`);
    }
  }
  console.log(lines.join("\n"));
  if (process.env.LATTICE_E2E_VERDICT_OUT) {
    // A step only the baseline excused is judged again too: a rejudge against
    // a newer baseline that passes it must not keep the older one's excuse.
    const listed = new Set(knownFailures().filter((entry) => entry.platforms.includes(platform)).map((entry) => entry.step));
    const fresh = [...verdict.fresh, ...verdict.known.filter((step) => !listed.has(step))];
    writeFileSync(process.env.LATTICE_E2E_VERDICT_OUT, `${JSON.stringify({ fresh, rest: quitSaved && passes({ ...verdict, fresh: [] }) })}\n`);
  }
  for (const step of verdict.fresh) console.log(`::error title=New e2e failure (${platform})::${step}`);
  for (const step of verdict.flaky) console.log(`::warning title=Flaky e2e step (${platform})::${step} (failed, then passed when its module ran again)`);
  for (const step of verdict.quarantined) {
    const why = `${step} (${twice}; flaky tier, ${reasons.get(step).followup}: ${reasons.get(step).reason})`;
    console.log(verdict.strict ? `::error title=Flaky-tier e2e step ${twice} on main (${platform})::${why}` : `::warning title=Flaky-tier e2e step ${twice} (${platform})::${why}`);
  }
  if (verdict.known.length) {
    console.log("::group::Known failures on main (not counted)");
    for (const step of verdict.known) console.log(`${step}  [${reasons.get(step).followup}: ${reasons.get(step).reason}]`);
    console.log("::endgroup::");
  }
  for (const step of verdict.fixed) console.log(`::notice title=Known e2e failure passed (${platform})::${step} (take it off scripts/gpui-e2e-known-failures.json once it passes on main)`);
  if (process.env.GITHUB_STEP_SUMMARY) {
    const list = (title, steps, note = () => "") => (steps.length ? [`### ${title} (${steps.length})`, "", ...steps.map((step) => `- ${step}${note(step)}`), ""] : []);
    appendFileSync(
      process.env.GITHUB_STEP_SUMMARY,
      [
        `## GPUI e2e on ${platform}: ${verdict.ok ? "passed" : "FAILED"}`,
        "",
        ...lines,
        "",
        ...list("New failures", verdict.fresh),
        ...list("Flaky: failed, then passed on a rerun of its module", verdict.flaky),
        ...list(`Flaky tier, ${twice}${verdict.strict ? ": counted on main" : ": not counted on a branch"}`, verdict.quarantined, (step) => ` — ${reasons.get(step).followup}`),
        ...list("Known failures on main, not counted", verdict.known, (step) => ` — ${reasons.get(step).followup}`),
        ...list("Known failures that passed this run", verdict.fixed),
      ].join("\n") + "\n",
    );
  }
  process.exitCode = verdict.ok ? 0 : 1;
}

if (isMain(import.meta.url)) {
  try {
    main();
  } catch (error) {
    console.error(`gpui-e2e-verdict: ${error.message}`);
    process.exit(1);
  }
}
