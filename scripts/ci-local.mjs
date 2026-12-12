#!/usr/bin/env node
/**
 * `pnpm ci:local`: the CI tier for this branch, run on this Mac before a push.
 *
 * It asks scripts/ci-tier.mjs which CI jobs the branch's change needs, against
 * its merge base with origin/main (committed, uncommitted and untracked files,
 * as `pnpm gate:changed` reads them), prints that plan, and runs the local
 * stages that stand for those jobs, built by `pnpm gate:changed` and
 * `pnpm signoff`:
 *
 *   vitest, lint-build   the gate: lint, knip, tsc, i18n, perf evidence,
 *                        notices, rustfmt and the related Vitest tests (or,
 *                        for a Rust-only change, just the tests that read the
 *                        changed Rust sources)
 *   perf-bench           the production build's WebKit check and startup
 *                        budgets, and the bench harness when it changed
 *   rust                 rustfmt, clippy with warnings denied and `cargo test`
 *                        on the changed Tauri crates
 *   perf-bench           also the WebKit benchmark against its ceilings, as
 *                        CI's macOS perf-bench-webkit shards run it, only
 *                        when the benchmark's own tooling changed
 *                        (touchesWebkitBench): it measures the classic app,
 *                        frozen on macOS, and holds the in-app lock
 *   gpui                 rustfmt, the release build, the unit tests and the
 *                        e2e scenario, judged like CI's against
 *                        scripts/gpui-e2e-known-failures.json and against a
 *                        run of the merge base on this Mac. The e2e is the
 *                        smoke flow plus the modules the diff picks
 *                        (scripts/ci-local-select.mjs, one table from paths
 *                        to modules), or the whole scenario when a changed
 *                        file maps to none; only the whole one records this
 *                        machine's main baseline for the merge base
 *                        (scripts/gpui-main-baseline.mjs) when it has none,
 *                        in a scratch worktree of the merge base, and then
 *                        only when a step fails that the newest baseline of
 *                        an ancestor does not (localStages)
 *
 * The literature Worker, the Open Slide runtime, the research environment, the
 * Chromium benchmark, Linux and Windows run only in CI.
 *
 * Every Rust and GPUI build and unit-test stage waits while a perf
 * measurement or a hand test holds /tmp/lattice-inapp-test.lock, but not
 * while another run's GPUI e2e does (holderRunsE2e, --kind e2e): a waiting
 * gate builds meanwhile and queues only for its own e2e. Each runs as an
 * `inapp-lock build`, so a quiet holder queued behind that e2e waits for it
 * to end before measuring. They compile in the machine's
 * shared build tree under its build lock (scripts/gpui-build.mjs). Only the
 * stages that open windows take that lock: gpui-e2e and webkit-bench hold it
 * for their whole run through scripts/inapp-lock, so no hand test or quiet run
 * drives the screen under them, and gpui-main builds main first and takes it
 * only for each chunk of main's e2e (gpui-main-baseline.mjs --chunks).
 *
 * When every stage passes and the change needed a macOS job, it prints a
 * `CI-local: macos <tree> rust gpui e2e=… [webkit]` trailer naming the stages
 * that ran. Pushed on a commit whose tree is that one, it lets CI skip each
 * macOS job (Rust, GPUI, the WebKit benchmark) those stages cover for the
 * diff; anything they do not cover still runs there, and Linux and Windows
 * always do.
 *
 * After a merge of main, when HEAD is a passing gate plus clean merges of
 * main that touch none of the branch's files (mainMergeRegate), it runs only
 * the headless stages (the gate, the Rust and GPUI builds and unit tests)
 * and prints the gate's stages again with `regate=<gate sha>`.
 *
 * When everything since the newest gated commit on HEAD's first-parent line
 * is text (TEXT_ONLY in scripts/ci-local-select.mjs: the docs, the release
 * notes, the user guide and the i18n catalogs) and that gate's trailer
 * covers the rest of the branch, it runs the docs-only profile instead: the
 * gate's headless stages for the text files alone (the related tests, the
 * build, and the GPUI build and unit tests when a GPUI catalog changed), no
 * e2e and no WebKit benchmark, and prints `docs from=<gate>`. This holds on
 * a release path too, when the gate recorded the full gate. Any other file
 * since the gate means the stages the diff picks.
 *
 * A change to a release path (RELEASE_PATHS: release workflows, bundle and
 * signing configuration, the updater) always runs every stage, with no quick
 * re-gate, and its trailer records the full gate (`rust gpui e2e=full`), the
 * only one CI takes for a release path. The release itself is
 * still built and checked for real on GitHub when its tag is pushed.
 *
 * Options:
 *   --base REF   compare against REF instead of origin/main (its merge base)
 *   --full       every stage (the WebKit benchmark only when the diff
 *                changes it) and the whole e2e, whatever changed, and no
 *                quick re-gate
 *   --plan       print the plan only
 *   --headless   skip the stages that open windows (the GPUI e2e, its main
 *                baseline and the WebKit benchmark), for a Mac someone is
 *                using; it prints no trailer. When every stage passes on a
 *                clean commit it records the pass for the commit's tree and
 *                the GPUI binary it built (scripts/lib/ci-local-headless.mjs),
 *                and leaves a handover folder under the build root for another
 *                Mac (the record, three binaries' digests, rustc and the triple)
 *   --windowed   run only those windowed stages, on the binary --headless
 *                copied back: it builds no GPUI binary and records no main
 *                baseline (script/e2e still builds the island pages and the
 *                WebKit benchmark its bench page), and refuses a tree with no
 *                headless record, or a binary that is not that one. When both
 *                steps have passed it prints the trailer a whole run prints
 *   --from DIR   with --windowed: take the handover folder another Mac's
 *                --headless wrote (scripts/lib/ci-local-handover.mjs) instead
 *                of this checkout's own binary, only when its tree, this
 *                checkout's clean working tree, the trailer, rustc, the target
 *                triple and the three binaries' digests all match; it installs the
 *                binaries, points the app at this checkout's PDFium and island
 *                pages, keeps the record on this Mac and runs the windowed stages
 */
import { execFileSync, spawnSync } from "node:child_process";
import { existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { setTimeout as sleep } from "node:timers/promises";
import { RELEASE_PATHS, coveredJobs, docsGate, findGate, formatTrailer, macosNeeds, mainMergeRegate } from "./ci-local-select.mjs";
import { JOBS, ciTier, knownFailuresInert, selectorListsEdited } from "./ci-tier.mjs";
import { changedFiles, docLinksStage, gateStages, oncePerName, runStages } from "./gate-changed.mjs";
import { ancestorBaseline, readBaseline } from "./gpui-e2e-light.mjs";
import { CHUNKED_BUILD, INAPP_WAIT_S, mainBaselineStage } from "./ci-local-baseline-stage.mjs";

export { CHUNKED_BUILD };
import { outputPaths } from "./lib/build-root.mjs";
import { MAC_MINI_STEP, WINDOWED, coverFor, finish, modeStages, noWindowsGate, trailerFor, windowedLeft } from "./ci-local-mode.mjs";
import { noWindows } from "./lib/no-windows.mjs";
import { fileDigest, readRecord, windowedAllowed, writeRecord } from "./lib/ci-local-headless.mjs";
import { fromStages, leaveHandover, takeHandover } from "./ci-local-from.mjs";
import { isMain } from "./lib/util.mjs";
import { extraStages } from "./signoff.mjs";

const repo = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const git = (...args) => execFileSync("git", args, { cwd: repo, encoding: "utf8" }).trim();
// scripts/inapp-lock's file, which INAPP_LOCK_FILE moves for both.
const PERF_LOCK = process.env.INAPP_LOCK_FILE ?? "/tmp/lattice-inapp-test.lock";
const GPUI_BINARY = path.join(repo, "gpui", "target", "release", "lattice-gpui");
// How far back an ancestor's main baseline may be to judge the whole e2e by
// (localStages). A step that fails only on this Mac, fixed on main since, stays
// excused by it; the nightly records one a day, and a merge base further back
// records its own first.
const OLDER_BASELINE_MAX = 30;
/**
 * Runs a windowed stage under the in-app lock. Waiting for the lock to be free
 * was not enough: a hand test took it while an e2e was running and sent its
 * keys into that run's window (LATA-37 into LATA-16's, 2026-11-19).
 */
export function holdingInappLock(stage) {
  const branch = git("rev-parse", "--abbrev-ref", "HEAD");
  // The e2e stages say so, and builds run beside them; the WebKit benchmark
  // measures, so it is quiet and waits for the running builds first.
  const kind = stage.name === "webkit-bench" ? "quiet" : "e2e";
  return {
    ...stage,
    command: path.join(repo, "scripts", "inapp-lock"),
    args: ["--thread", `ci:local ${branch} ${stage.name}`, "--wait", String(INAPP_WAIT_S), "--kind", kind, "--", stage.command, ...(stage.args ?? [])],
    timeout: stage.timeout + INAPP_WAIT_S * 1000,
  };
}

const LOCAL = {
  vitest: "gate (vitest related + invariants)",
  "lint-build": "gate (lint, knip, tsc, i18n, notices, perf evidence)",
  "perf-bench": "bundle budgets, harness, WebKit benchmark; Chromium in CI only",
  rust: "rustfmt, clippy -D warnings, cargo test",
  gpui: "rustfmt, release build, unit tests, e2e against known failures and local main",
  "literature-worker": "CI only",
  "open-slide-runtime": "CI only",
  "research-env": "CI only",
  "synara-pin": "check-synara-pin",
};

/**
 * Whether the in-app lock's holder (its record, as scripts/inapp-lock writes
 * it) runs a GPUI e2e scenario: it said so (--kind e2e) and is the live
 * process that holds the file. A record with no kind at all comes from a
 * branch's scripts/inapp-lock from before --kind (lattice#1300); it counts as
 * an e2e when its command is gpui/script/e2e, so gates stop waiting behind
 * those branches' e2e runs. Such a run drives only its own windows, so a
 * build beside it costs it some speed and nothing else, and a waiting gate
 * builds meanwhile and queues for the lock only for its e2e. Any other holder
 * (a perf measurement, a hand test, the WebKit benchmark, plain lockf) keeps
 * the machine quiet, and so does a record left by a holder that was killed
 * before it could clear it, or one that cannot be read.
 */
export function holderRunsE2e(record, holders = lockHolders) {
  const e2e = record?.kind === "e2e" || (record?.kind === undefined && /^(\S*\/)?script\/e2e(\s|$)/.test(record?.command ?? ""));
  if (!e2e || !Number.isInteger(record.pid)) return false;
  try {
    process.kill(record.pid, 0);
  } catch (error) {
    if (error.code !== "EPERM") return false;
  }
  return holders().includes(record.pid);
}

function lockHolders() {
  const out = spawnSync("lsof", ["-t", PERF_LOCK], { encoding: "utf8" }).stdout ?? "";
  return out.split(/\s+/).filter(Boolean).map(Number);
}

/**
 * Whether a holder that wants a quiet machine has the lock: lockf takes it
 * for an instant only when it is free. A quiet holder that took it through
 * scripts/inapp-lock also waits for the builds already running
 * (`inapp-lock build`, buildStage) before it starts, so a build let in beside
 * an e2e never overlaps the measurement queued after it.
 */
function perfLockHeld() {
  if (process.platform !== "darwin" || !existsSync(PERF_LOCK)) return false;
  if (spawnSync("/usr/bin/lockf", ["-k", "-t", "0", PERF_LOCK, "true"], { stdio: "ignore" }).status === 0) return false;
  try {
    return !holderRunsE2e(JSON.parse(readFileSync(PERF_LOCK, "utf8")));
  } catch {
    return true;
  }
}

/** A heavy stage run as a build of scripts/inapp-lock, after no quiet holder has the lock. */
export function buildStage(stage) {
  return { ...stage, command: path.join(repo, "scripts", "inapp-lock"), args: ["build", "--", stage.command, ...(stage.args ?? [])], before: waitForPerfLock };
}

async function waitForPerfLock() {
  for (let checks = 0; perfLockHeld(); checks += 1) {
    if (checks % 4 === 0) console.log(`  waiting: a perf measurement or hand test holds ${PERF_LOCK} (${checks / 4} min so far); a GPUI e2e there would not hold this build`);
    await sleep(15_000);
  }
}

/**
 * The stages for this tier: the gate's, then signoff's, kept by the jobs they
 * stand for. The GPUI e2e is the whole scenario when `e2e` (macosNeeds in
 * scripts/ci-local-select.mjs) needs it whole; otherwise the smoke flow and
 * the modules the diff picks, judged against the known failures and the
 * baseline when this Mac already has one for the merge base.
 *
 * The whole scenario is judged against this Mac's baseline for the merge base.
 * Recording one takes a build and the whole e2e of main (about 20 minutes,
 * the in-app lock held only for the e2e's chunks), and most gates land on a merge base that has
 * none yet, so without one it is judged against the newest baseline of an
 * ancestor up to OLDER_BASELINE_MAX commits back (ancestorBaseline), and the
 * merge base's own is recorded only when steps outside that one fail
 * (mainBaselineStage's lazy form), which then judges every step only that
 * older one excused again. A Mac with no such baseline records it first.
 */
export function localStages(tier, files, mergeBase, e2eNeed = macosNeeds(tier, files, mergeBase).e2e, { recordBaseline = true } = {}) {
  const { jobs, vitestFiles } = tier;
  const stages = [docLinksStage(files)];
  if (jobs["lint-build"] || (jobs.vitest && !vitestFiles.length)) stages.push(...gateStages(files));
  else if (vitestFiles.length) {
    stages.push({ name: "vitest", why: `${vitestFiles.length} test(s) that read the changed files`, command: "pnpm", args: ["exec", "vitest", "run", ...vitestFiles], timeout: 900_000 });
  }
  if (jobs.rust && !stages.some((stage) => stage.name === "rustfmt" && !stage.skip)) {
    stages.push({ name: "rustfmt", why: "the Tauri crates", command: "cargo", args: ["fmt", "--manifest-path", "src-tauri/Cargo.toml", "--all", "--", "--check"], timeout: 120_000 });
  }
  const keep = {
    "synara-pin": jobs["synara-pin"],
    bundle: jobs["perf-bench"],
    harness: jobs["perf-bench"],
    clippy: jobs.rust,
    "cargo-test": jobs.rust,
  };
  const heavy = new Set(["clippy", "cargo-test", "gpui-patch", "gpui-build", "gpui-test", "gpui-windows"]);
  for (const stage of extraStages(files, mergeBase, { gpui: jobs.gpui, tauri: jobs.rust })) {
    if (stage.name.startsWith("gpui-") ? !jobs.gpui : !keep[stage.name]) continue;
    if (stage.name !== "gpui-e2e" || stage.skip) {
      stages.push(heavy.has(stage.name) && !stage.skip ? buildStage(stage) : stage);
      continue;
    }
    if (!e2eNeed) {
      stages.push({ name: "gpui-e2e", skip: "only comments or whitespace changed in the GPUI inputs; the build checks them" });
      continue;
    }
    const only = e2eNeed.modules.length ? e2eNeed.modules.join(",") : "smoke";
    const ancestor = e2eNeed.full && !readBaseline(mergeBase)?.exact ? ancestorBaseline(mergeBase) : null;
    const older = ancestor?.distance <= OLDER_BASELINE_MAX ? ancestor : null;
    const verdict = path.join(outputPaths(repo).tmp, "ci-local", "e2e-verdict.json");
    if (e2eNeed.full && !older) stages.push(mainBaselineStage(mergeBase, null, recordBaseline));
    const e2e = e2eNeed.full
      ? { ...stage, why: "the whole e2e scenario, failing only on steps main fails too" }
      : { ...stage, why: `the smoke flow${e2eNeed.modules.length ? ` and ${e2eNeed.modules.length} module(s) the diff picks` : ""}, failing only on steps main fails too`, args: ["--only", only] };
    e2e.env = { ...stage.env, LATTICE_E2E_VERDICT: "1" };
    // The baseline is read when the stage starts, after gpui-main wrote it.
    // The stage waits for the in-app lock itself (holdingInappLock).
    e2e.before = async () => {
      const baseline = readBaseline(mergeBase);
      if (older) {
        mkdirSync(path.dirname(verdict), { recursive: true });
        rmSync(verdict, { force: true });
        e2e.env.LATTICE_E2E_VERDICT_OUT = verdict;
      }
      if (baseline?.exact) e2e.env.LATTICE_E2E_BASELINE = baseline.file;
      else if (older) {
        // The verdict reads only the record's e2e.failing.
        e2e.env.LATTICE_E2E_BASELINE = path.join(path.dirname(verdict), `older-baseline@${older.sha}.json`);
        writeFileSync(e2e.env.LATTICE_E2E_BASELINE, `${JSON.stringify({ sha: older.sha, e2e: { failing: older.failing } })}\n`);
        console.log(`  gpui-e2e: no main baseline for ${mergeBase.slice(0, 9)} yet; judging against ${older.sha.slice(0, 9)}'s, ${older.distance} commit(s) back, and recording ${mergeBase.slice(0, 9)}'s only if a step outside it fails`);
      } else console.log("  gpui-e2e: no main baseline for the merge base; judging against the known failures alone");
    };
    stages.push(e2e);
    if (older) stages.push(mainBaselineStage(mergeBase, verdict, recordBaseline));
  }
  if (macosNeeds(tier, files, mergeBase).webkit) {
    stages.push({
      name: "webkit-bench",
      why: "the WebKit benchmark and layout checks against their ceilings, as CI's macOS shards",
      command: "sh",
      args: ["-c", "pnpm exec playwright-core install webkit >/dev/null && pnpm perf:bench --check --machine-allowance --layout --engine webkit"],
      timeout: 2_400_000,
    });
  }
  return oncePerName(stages);
}

/**
 * The docs-only pass this checkout may take: the newest gate on HEAD's
 * first-parent line when everything since it is text and its trailer covers
 * the rest of the branch, or null with the reason printed.
 */
export function docsOnlyPass(files, cwd = repo, mergeBase = null) {
  const gate = findGate({ cwd });
  if (!gate) return null;
  const check = docsGate(gate, { cwd, worktree: true });
  if (!check.ok) {
    console.log(`ci:local: no docs-only pass: ${check.reason}`);
    return null;
  }
  if (!check.files.length) return null;
  const rest = files.filter((file) => !check.files.includes(file));
  const gap = Object.values(coveredJobs(check.cover, macosNeeds(ciTier(rest, { selector: !selectorListsEdited(mergeBase, rest), inertKnown: knownFailuresInert(mergeBase, rest) }), rest, mergeBase))).find((group) => !group.covered);
  if (gap) {
    console.log(`ci:local: no docs-only pass: the gate at ${gate.slice(0, 9)} does not cover the rest of the branch (${gap.reason})`);
    return null;
  }
  return check;
}

/**
 * The docs-only profile: the headless stages the text files alone pick (the
 * related tests, the gate's checks, the GPUI build and unit tests for a GPUI
 * catalog) and the production build; never a stage that opens a window.
 */
export function docsStages(files, mergeBase) {
  const tier = ciTier(files);
  const stages = localStages(tier, files, mergeBase, { full: false, modules: [], why: {}, fullBecause: [] }).filter((stage) => !WINDOWED.has(stage.name));
  if (!stages.some((stage) => stage.name === "bundle" && !stage.skip)) stages.push({ name: "build", why: "pnpm build, the production bundle", command: "pnpm", args: ["build"], timeout: 900_000 });
  return { tier, stages };
}

/** What a change CI skips entirely still gets: the link check when Markdown changed. Returns how many stages failed. */
export async function markdownOnly(files, plan, run = runStages) {
  const stage = docLinksStage(files);
  if (stage.skip) return 0;
  if (plan) {
    console.log(`  ${stage.name.padEnd(12)} ${stage.why}`);
    return 0;
  }
  return run([stage]);
}

async function main() {
  const argv = process.argv.slice(2);
  const options = { base: "origin/main", full: false, plan: false, headless: false, windowed: false };
  for (let index = 0; index < argv.length; index += 1) {
    if (argv[index] === "--base") options.base = argv[++index];
    else if (argv[index] === "--full") options.full = true;
    else if (argv[index] === "--plan") options.plan = true;
    else if (argv[index] === "--headless") options.headless = true;
    else if (argv[index] === "--windowed") options.windowed = true;
    else if (argv[index] === "--from") options.from = path.resolve(argv[++index] ?? "");
    else throw new Error(`Unknown option ${argv[index]}`);
  }
  if (options.headless && options.windowed) throw new Error("--headless and --windowed are the two halves of one run; pass one");
  if (options.from && !options.windowed) throw new Error("--from names the folder another Mac's --headless left; it goes with --windowed");
  if (argv.includes("--from") && !argv[argv.indexOf("--from") + 1]) throw new Error("--from needs the handover folder");
  const gate = noWindowsGate(options);
  if (gate.refusal) {
    console.error(gate.refusal);
    process.exitCode = 1;
    return;
  }
  if (gate.note) console.log(gate.note);
  options.headless = gate.headless;
  const started = Date.now();
  // Every stage's scratch (scripted GPUI runs' folders, test fixtures, Node's
  // compile cache) follows the build root off this disk; the locks are in
  // /tmp itself, so they stay shared with every other run.
  const { root, tmp } = outputPaths(repo);
  if (root && !options.plan) {
    mkdirSync(tmp, { recursive: true });
    process.env.TMPDIR = tmp;
    console.log(`ci:local: build outputs under ${root} (LATTICE_BUILD_ROOT)`);
  }
  const { mergeBase, files } = changedFiles(options.base);
  const docs = options.full ? null : docsOnlyPass(files, repo, mergeBase);
  if (docs && options.windowed) {
    console.log("ci:local: --windowed has nothing to run: this is a docs-only pass, which opens no window; pnpm ci:local prints its trailer");
    process.exitCode = 1;
    return;
  }
  if (docs) {
    await docsOnlyMain({ docs, mergeBase, files, options, started });
    return;
  }
  const release = files.filter((file) => RELEASE_PATHS.test(file));
  const tier = ciTier(files, { full: options.full || release.length > 0, selector: !selectorListsEdited(mergeBase, files), inertKnown: knownFailuresInert(mergeBase, files) });
  const needs = macosNeeds(tier, files, mergeBase);
  console.log(`ci:local: ${files.length} changed file(s) against ${options.base} (${mergeBase.slice(0, 9)})`);
  if (release.length) console.log(`ci:local: release paths changed (${release.slice(0, 3).join(", ")}): the full gate runs, and only its full trailer lets GitHub skip the macOS jobs`);
  for (const job of JOBS) {
    const runs = tier.jobs[job];
    console.log(`  ${job.padEnd(19)} ${runs ? "CI runs" : "CI skips"}${runs ? `; here: ${LOCAL[job]}` : ""}${runs && tier.why[job].length ? `  (${tier.why[job].slice(0, 3).join(", ")})` : ""}`);
  }
  if (!JOBS.some((job) => tier.jobs[job])) {
    console.log("ci:local: nothing CI checks changed; CI skips every job");
    if (await markdownOnly(files, options.plan)) process.exitCode = 1;
    return;
  }
  if (needs.e2e?.full) console.log(`  gpui e2e: the whole scenario (${needs.e2e.fullBecause.slice(0, 3).join(", ")})`);
  else if (needs.e2e) console.log(`  gpui e2e: the smoke flow${needs.e2e.modules.length ? ` and ${needs.e2e.modules.join(", ")}` : " alone"} (scripts/ci-local-select.mjs)`);

  // A passing gate followed only by clean merges of main that touch none of
  // the branch's files is re-certified by the headless build and unit
  // tests: what the windowed stages checked is the branch's own code, which
  // the merge did not change, and main's side was checked on main.
  let regate = null;
  if (!tier.full && !git("status", "--porcelain")) {
    const check = mainMergeRegate({ base: options.base, cwd: repo });
    const covered = check.ok && coveredJobs(check.cover, needs);
    if (check.ok && Object.values(covered).every((group) => group.covered)) regate = check;
    else if (check.ok) console.log(`ci:local: no quick re-gate: the gate at ${check.gate.slice(0, 9)} does not cover this diff (${Object.values(covered).find((group) => !group.covered).reason})`);
    else if (check.reason !== "HEAD is not a merge") console.log(`ci:local: no quick re-gate: ${check.reason}`);
  }
  if (regate) console.log(`ci:local: quick re-gate: HEAD is the gate at ${regate.gate.slice(0, 9)} plus a clean merge of main (${regate.mainCommit.slice(0, 9)}) that touches none of the branch's ${regate.branchFiles.length} file(s); the build and unit tests re-certify it, without the windowed stages`);

  // A worktree that moved to a newer main keeps the packages it installed
  // before, and tsc and vitest then fail on modules main added since. CI
  // installs from the lockfile first; so does this, which is quick when
  // nothing changed.
  const install = { name: "install", why: "pnpm install --frozen-lockfile, as CI's setup does", command: "pnpm", args: ["install", "--frozen-lockfile", "--prefer-offline"], timeout: 600_000 };
  const mode = options.windowed ? "windowed" : options.headless ? "headless" : "whole";
  const startTree = { clean: !git("status", "--porcelain"), tree: git("rev-parse", "HEAD^{tree}").slice(0, 12) };
  const cover = coverFor(tier, needs, regate);
  const all = [install, ...localStages(tier, files, mergeBase, needs.e2e, { recordBaseline: mode !== "windowed" })].filter((stage) => !regate || !WINDOWED.has(stage.name));
  const left = windowedLeft(all);
  const trailerNow = trailerFor(startTree.tree, cover);
  let taken = {};
  if (mode === "windowed" && options.from) {
    taken = await takeHandover({ repo, binary: GPUI_BINARY, dir: options.from, start: startTree, trailer: trailerNow, all, left, plan: options.plan });
    if (taken.refusal) {
      console.log(`ci:local: --windowed --from refused: ${taken.refusal}`);
      process.exitCode = 1;
      return;
    }
  }
  if (mode === "windowed") {
    const refusal = await windowedRefusal({ start: startTree, trailer: trailerNow, all, left, planned: taken.accepted });
    if (refusal) {
      console.log(`ci:local: --windowed ${left ? "refused" : "has nothing to run"}: ${refusal}`);
      process.exitCode = 1;
      if (!options.plan) return;
    }
  }
  const stages = modeStages(all, mode, holdingInappLock);
  if (mode === "windowed" && options.from) stages.unshift(...fromStages(repo, all));
  if (options.plan) {
    for (const stage of stages) console.log(`  ${stage.name.padEnd(12)} ${stage.skip ? `skip (${stage.skip})` : stage.why}`);
    return;
  }
  const failed = await runStages(stages);
  const minutes = ((Date.now() - started) / 60_000).toFixed(1);
  if (failed) {
    console.log(`ci:local: ${failed} stage(s) failed in ${minutes} min`);
    process.exitCode = 1;
    return;
  }
  console.log(`ci:local: every stage passed in ${minutes} min`);
  if (!tier.jobs.rust && !tier.jobs.gpui && !needs.webkit) {
    console.log("ci:local: no macOS job to cover; push without a CI-local trailer");
    return;
  }
  const end = { clean: !git("status", "--porcelain"), tree: git("rev-parse", "HEAD^{tree}").slice(0, 12) };
  const outcome = finish({ mode, left, start: startTree, end });
  if (outcome === "moved") {
    console.log("ci:local: the commit's tree or the working tree changed while the stages ran, so nothing names what they checked; commit first and run again");
    process.exitCode = 1;
    return;
  }
  if (outcome === "commit") {
    console.log(mode === "headless" && left ? `ci:local: --headless skipped the stages that open windows and recorded nothing: commit the change first, since the record names the commit's tree${noWindows() ? `; ${MAC_MINI_STEP}` : ""}` : "ci:local: commit the change and run this again for the CI-local trailer; it names the commit's tree");
    return;
  }
  const trailer = trailerFor(end.tree, cover);
  if (outcome === "record") {
    const head = git("rev-parse", "HEAD");
    const file = writeRecord({ tree: end.tree, head, trailer, binary: await fileDigest(GPUI_BINARY), recordedAt: new Date().toISOString() });
    const folder = await leaveHandover({ repo, tree: end.tree, head, trailer, stages, binaryDir: path.dirname(GPUI_BINARY) });
    console.log(`ci:local: --headless passed for tree ${end.tree} and recorded it (${file}); handover folder for another Mac: ${folder}`);
    console.log(`ci:local: ${noWindows() ? MAC_MINI_STEP : "run pnpm ci:local --windowed on this commit, in this checkout, for the windowed stages and the CI-local trailer"}; on the Mac mini, at this commit: pnpm ci:local --windowed --from <that folder, copied there>`);
    return;
  }
  const head = git("rev-parse", "HEAD").slice(0, 9);
  console.log(
    regate
      ? `ci:local: local macOS gate re-certified at ${head} by the quick pass after a main merge (gate ${regate.gate.slice(0, 9)}). Add the trailer before pushing:`
      : `ci:local: local macOS gate passed at ${head}; the trailer records the stages that ran, and CI skips the macOS jobs they cover. Add it before pushing:`,
  );
  console.log(`  git commit --amend --no-edit --trailer "${trailer}"`);
}

/** Why the windowed step may not run on this tree, or null (scripts/lib/ci-local-headless.mjs). */
export async function windowedRefusal({ start, trailer, all, left, planned }) {
  if (!left) return "no stage that opens a window is left for this change, so pnpm ci:local --headless already prints the trailer";
  const blocked = all.find((stage) => stage.blocked);
  if (blocked) return blocked.blocked;
  if (!start.clean) return "the working tree has uncommitted changes; the headless record names a commit's tree";
  // A handover accepted under --plan installs nothing, so there is no local record yet; the acceptance was the check.
  if (planned) return null;
  const e2e = all.some((stage) => stage.name === "gpui-e2e" && !stage.skip);
  const check = windowedAllowed({ record: readRecord(start.tree), tree: start.tree, trailer, binary: await fileDigest(GPUI_BINARY), needsBinary: e2e });
  return check.ok ? null : check.reason;
}

async function docsOnlyMain({ docs, mergeBase, files, options, started }) {
  console.log(`ci:local: ${files.length} changed file(s) against ${options.base} (${mergeBase.slice(0, 9)})`);
  console.log(`ci:local: docs-only pass: the ${docs.files.length} file(s) since the gate at ${docs.gate.slice(0, 9)} (${docs.cover.line.trim()}) are all text (${docs.files.slice(0, 3).join(", ")}); the build and the tests that read them run, no e2e and no WebKit benchmark`);
  const install = { name: "install", why: "pnpm install --frozen-lockfile, as CI's setup does", command: "pnpm", args: ["install", "--frozen-lockfile", "--prefer-offline"], timeout: 600_000 };
  const stages = [install, ...docsStages(docs.files, mergeBase).stages];
  if (options.plan) {
    for (const stage of stages) console.log(`  ${stage.name.padEnd(12)} ${stage.skip ? `skip (${stage.skip})` : stage.why}`);
    return;
  }
  const failed = await runStages(stages);
  const minutes = ((Date.now() - started) / 60_000).toFixed(1);
  if (failed) {
    console.log(`ci:local: ${failed} stage(s) failed in ${minutes} min`);
    process.exitCode = 1;
    return;
  }
  console.log(`ci:local: every stage passed in ${minutes} min`);
  if (git("status", "--porcelain")) {
    console.log("ci:local: commit the change and run this again for the CI-local trailer; it names the commit's tree");
    return;
  }
  const tree = git("rev-parse", "HEAD^{tree}").slice(0, 12);
  console.log(`ci:local: docs-only pass at ${git("rev-parse", "HEAD").slice(0, 9)} on the gate at ${docs.gate.slice(0, 9)}; CI skips the macOS jobs that gate covers. Add the trailer before pushing:`);
  console.log(`  git commit --amend --no-edit --trailer "${formatTrailer(tree, { docs: true, from: docs.gate.slice(0, 12) })}"`);
}

if (isMain(import.meta.url)) {
  await main().catch((error) => {
    console.error(`ci:local: ${error.message}`);
    process.exit(1);
  });
}
