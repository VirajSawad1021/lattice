#!/usr/bin/env node
/**
 * Black-box A/B benchmark: Lattice A (the classic v0.16.19 build) against
 * Lattice B (the native Mac build), both driven from outside the way a person
 * would drive them. docs/ab-benchmark.md is the playbook; this header is the
 * command list.
 *
 *   node scripts/ab-bench.mjs sizes   [--a v0.16.19] [--b latest] [--a-prefix Lattice] [--b-prefix Lattice-native]
 *                                     [--a-local DIR] [--b-local DIR] [--dir DIR] [--out FILE]
 *   node scripts/ab-bench.mjs fixture --dir EMPTY_DIR
 *   node scripts/ab-bench.mjs run     --a-app PATH --b-app PATH --fixture DIR --out DIR
 *                                     [--runs 8] [--scenario FILE] [--screen-device N] [--no-purge]
 *                                     [--keep-raw] [--warmup-only] [--light] [--no-redraw]
 *   node scripts/ab-bench.mjs schedule [--runs 8]
 *   node scripts/ab-bench.mjs compare RESULT_1.json RESULT_2.json   (the 10% repeat check: exits 3 when
 *                                     medians differ, 2 when the runs cannot be compared)
 *   node scripts/ab-bench.mjs table   RESULT.json [SIZES.json]      (Markdown table)
 *
 * `sizes` needs the network and `gh`, or a local folder of gpui-bundle output
 * (the same Lattice-native_* file names) for an unreleased build.
 * `run` launches the two apps and deletes the account's Lattice data. Without --light
 * (the full mode) it records the screen and types into the apps, so it refuses to start
 * anywhere but a GitHub-hosted runner: .github/workflows/ab-bench.yml runs it there.
 * --light runs in the current account with no grants (launch to first window from the
 * window list, memory, idle CPU). Both apps carry one bundle identifier, so only one
 * runs at a time.
 */
import { execFileSync, spawn, spawnSync } from "node:child_process";
import { cpSync, existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { outputPaths } from "./lib/build-root.mjs";
import { appInfo, plistValue } from "./ab-bench/apps.mjs";
import { DEFAULT_STEPS, session, unmeasuredSteps } from "./ab-bench/full.mjs";
import { buildWindowHelper, lightSession } from "./ab-bench/light.mjs";
import { listScreenDevice } from "./ab-bench/recording.mjs";
import { buildRedrawHelper } from "./ab-bench/redraw.mjs";
import { compareCommand, tableOf, summaryOf } from "./ab-bench/report.mjs";
import { resolveTag, sizesFor } from "./ab-bench/sizes.mjs";
import { schedule } from "./ab-bench/stats.mjs";

const REPO_ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");

const sh = (cmd, args, options = {}) => execFileSync(cmd, args, { encoding: "utf8", ...options });

function parseArgs(argv) {
  const positional = [];
  const flags = {};
  for (let i = 0; i < argv.length; i += 1) {
    if (!argv[i].startsWith("--")) positional.push(argv[i]);
    else if (argv[i + 1] === undefined || argv[i + 1].startsWith("--")) flags[argv[i].slice(2)] = true;
    else flags[argv[i].slice(2)] = argv[(i += 1)];
  }
  return { positional, flags };
}

/* -------------------------------------------------------------- preflight */

function preflight(opts) {
  const problems = [];
  if (!opts.light && !(process.env.GITHUB_ACTIONS === "true" && process.env.RUNNER_ENVIRONMENT === "github-hosted")) {
    problems.push("the full mode runs only on a GitHub-hosted macOS runner (.github/workflows/ab-bench.yml): it types into whatever window is in front, purges the disk cache and kills any TeX or WebKit process the account owns; use --light on a Mac someone uses");
  }
  for (const [name, app] of [["A", opts.aApp], ["B", opts.bApp]]) {
    if (!app || !existsSync(path.join(app, "Contents/Info.plist"))) problems.push(`app ${name} is not an .app bundle: ${app}`);
  }
  if (problems.length === 0) {
    const [idA, idB] = [plistValue(opts.aApp, "CFBundleIdentifier"), plistValue(opts.bApp, "CFBundleIdentifier")];
    if (idA !== idB) problems.push(`bundle identifiers differ (${idA} vs ${idB}); the A/B contract is one identifier`);
    opts.bundleId = idA;
  }
  if (!/AC Power/.test(sh("pmset", ["-g", "batt"]))) problems.push("not on AC power");
  if (!opts.light && !opts.noPurge && spawnSync("sudo", ["-n", "purge"]).status !== 0) problems.push("sudo -n purge fails; cold starts need it (or pass --no-purge and say so in the results)");
  if (!opts.light && spawnSync("ffmpeg", ["-version"]).status !== 0) problems.push("ffmpeg not found");
  // An app that finds no TeX covers its window with an install prompt on launch, which then takes every key the steps press.
  if (!opts.light && !existsSync("/Library/TeX/texbin/latexmk")) problems.push("no latexmk in /Library/TeX/texbin, one of the folders both apps search for TeX; link TeX Live's bin folder there");
  // The runner image grants osascript Automation of System Events; a refusal here means the image changed.
  if (!opts.light && spawnSync("osascript", ["-e", 'tell application "System Events" to get name of first process'], { timeout: 30_000 }).status !== 0) {
    problems.push("System Events refused or did not answer: the runner image no longer grants osascript Automation and Accessibility");
  }
  // Creating the folder and writing a probe now raises any volume-access prompt before the run starts.
  try {
    mkdirSync(opts.out, { recursive: true });
    writeFileSync(path.join(opts.out, ".probe"), "ok");
  } catch (error) {
    problems.push(`cannot write --out ${opts.out}: ${error.message}`);
  }
  for (const file of opts.light ? ["main.tex", "large.md", "big.pdf"] : ["main.pdf", "main.tex", "notes.md", "large.md", "big.pdf"]) {
    if (!existsSync(path.join(opts.fixture, file))) problems.push(`fixture lacks ${file} (make it with: node scripts/ab-bench.mjs fixture --dir DIR)`);
  }
  const running = sh("ps", ["-axo", "comm="]);
  for (const app of [opts.aApp, opts.bApp]) if (app && running.includes(`${app}/Contents/MacOS`)) problems.push(`${app} is already running`);
  if (problems.length) {
    console.error(`refusing to run:\n- ${problems.join("\n- ")}`);
    process.exit(2);
  }
}

function fixtureCommand(flags) {
  const dir = flags.dir;
  if (!dir) throw new Error("usage: ab-bench.mjs fixture --dir EMPTY_DIR");
  if (existsSync(dir) && readdirSync(dir).length) throw new Error(`${dir} is not empty`);
  const generated = path.join(outputPaths(REPO_ROOT).tmp, "ab-bench-generated");
  rmSync(generated, { recursive: true, force: true });
  sh("node", [path.join(REPO_ROOT, "scripts/gen-perf-fixture.mjs"), generated], { stdio: "inherit" });
  mkdirSync(dir, { recursive: true });
  cpSync(path.join(REPO_ROOT, "src-tauri/templates/tutorial"), dir, { recursive: true });
  // The app writes the tutorial's neurips.sty from the NeurIPS 2026 template under this name (create_tutorial).
  const style = readFileSync(path.join(REPO_ROOT, "src-tauri/templates/neurips-2026/neurips_2026.sty"), "utf8");
  writeFileSync(path.join(dir, "neurips.sty"), style.replace("\\ProvidesPackage{neurips_2026}", "\\ProvidesPackage{neurips}"));
  cpSync(path.join(generated, "large.md"), path.join(dir, "large.md"));
  cpSync(path.join(generated, "reference.pdf"), path.join(dir, "big.pdf"));
  rmSync(generated, { recursive: true, force: true });
  sh("latexmk", ["-pdf", "-interaction=nonstopmode", "-halt-on-error", "main.tex"], { cwd: dir, stdio: "inherit" });
  console.log(`fixture ready at ${dir}`);
}

/** What the numbers were measured on: the full mode's run on a GitHub-hosted runner is a small virtual Mac, slower and noisier than a person's. */
function machineInfo() {
  const sysctl = (name) => spawnSync("sysctl", ["-n", name], { encoding: "utf8" }).stdout.trim();
  const hosted = process.env.RUNNER_ENVIRONMENT === "github-hosted";
  return {
    model: sysctl("hw.model"), chip: sysctl("machdep.cpu.brand_string"), cores: Number(sysctl("hw.ncpu")),
    memoryGiB: Number((Number(sysctl("hw.memsize")) / 2 ** 30).toFixed(1)), virtual: sysctl("kern.hv_vmm_present") === "1",
    runner: hosted ? { image: process.env.ImageOS ?? null, imageVersion: process.env.ImageVersion ?? null } : null,
  };
}

function writeResults(opts, samples, warmups, complete) {
  const result = {
    generatedBy: "scripts/ab-bench.mjs", when: new Date().toISOString(), complete, macos: sh("sw_vers", ["-productVersion"]).trim(), machine: opts.machine,
    runs: opts.runs, mode: opts.light ? "light" : "full", noPurge: opts.noPurge || opts.light, screenRedraw: Boolean(opts.redrawHelper),
    apps: opts.appInfo, summary: summaryOf(samples), samples, warmup: warmups,
  };
  writeFileSync(path.join(opts.out, "results.json"), JSON.stringify(result, null, 2));
  return result;
}

async function runCommand(flags) {
  const opts = {
    aApp: flags["a-app"], bApp: flags["b-app"], fixture: flags.fixture, out: flags.out, runs: Number(flags.runs ?? 8),
    screenDevice: flags["screen-device"] ?? null, noPurge: Boolean(flags["no-purge"]), keepRaw: Boolean(flags["keep-raw"]),
    light: Boolean(flags.light), warmupOnly: Boolean(flags["warmup-only"]), noRedraw: Boolean(flags["no-redraw"]),
  };
  if (!opts.out || !opts.fixture || !opts.aApp || !opts.bApp) {
    console.error("run needs --a-app, --b-app, --fixture and --out");
    process.exit(2);
  }
  const rounds = schedule(opts.runs);
  preflight(opts);
  opts.appInfo = { A: appInfo(opts.aApp), B: appInfo(opts.bApp) };
  opts.machine = machineInfo();
  if (!opts.light) opts.screenDevice ??= listScreenDevice();
  // The project copy stays on the internal disk, so open and compile times are not read off an external drive.
  opts.work = mkdtempSync(path.join(os.tmpdir(), "ab-bench-"));
  process.on("exit", () => rmSync(opts.work, { recursive: true, force: true }));
  // Keeps the display awake through the run; it ends with this process.
  spawn("caffeinate", ["-d", "-i", "-w", String(process.pid)], { stdio: "ignore", detached: true }).unref();
  if (opts.light) opts.windowHelper = buildWindowHelper(opts.work);
  // --no-redraw measures as the runs before the redraw did, to see what it changes (docs/ab-benchmark.md).
  else if (!opts.noRedraw) opts.redrawHelper = buildRedrawHelper(opts.work);
  const steps = opts.light ? [{ id: "launch", light: true }] : flags.scenario ? JSON.parse(readFileSync(flags.scenario, "utf8")) : DEFAULT_STEPS;
  const samples = [];
  const warmups = [];
  for (const { round, warmup, order } of rounds) {
    if (opts.warmupOnly && !warmup) break;
    const unmeasured = [];
    for (const which of order) {
      const app = which === "A" ? opts.aApp : opts.bApp;
      const sample = opts.light ? await lightSession(which, app, opts, `r${round}`) : await session(which, app, opts, steps, `r${round}`);
      console.error(`round ${round}${warmup ? " (warm-up, dropped)" : ""} ${which}: ${JSON.stringify(sample.measured)}`);
      if (warmup) {
        warmups.push({ round, ...sample });
        writeResults(opts, samples, warmups, false);
        // The light session stops by itself when it finds no window or no trace of the project.
        const dead = opts.light ? [] : unmeasuredSteps(steps, sample.measured, which);
        if (dead.length) unmeasured.push(`${which}: ${dead.join(", ")}`);
      } else samples.push({ round, ...sample });
      // An app that updated itself mid-run (the feed is cut by a proxy, not by being offline) would leave its later sessions in the wrong median.
      for (const [name, info] of Object.entries(opts.appInfo)) {
        const now = appInfo(info.path);
        if (now.version !== info.version || now.build !== info.build) throw new Error(`app ${name} changed from ${info.version} (${info.build}) to ${now.version} (${now.build}) during the run`);
      }
      // Saved after every session, so a failure later keeps what was measured.
      writeResults(opts, samples, warmups, false);
    }
    // After both apps' warm-up, so one failed run shows what each app's steps did.
    if (unmeasured.length) throw new Error(`the warm-up round did not measure ${unmeasured.join("; ")} (a visual step needs a first change, and a settled screen inside its window unless its end screenshot showed a screen the recording missed): see the screenshots under ${path.join(opts.out, "shots")}`);
  }
  rmSync(opts.work, { recursive: true, force: true });
  if (opts.warmupOnly) {
    console.log(`warm-up only: both apps measured every step once; see ${path.join(opts.out, "results.json")} and the screenshots beside it`);
    return;
  }
  console.log(tableOf(writeResults(opts, samples, warmups, true)));
}

async function main() {
  const { positional, flags } = parseArgs(process.argv.slice(2));
  const [command, ...rest] = positional;
  if (command === "sizes") {
    const dir = flags.dir ?? path.join(outputPaths(REPO_ROOT).tmp, "ab-bench-downloads");
    const sizes = [
      [flags.a ?? "v0.16.19", flags["a-prefix"] ?? "Lattice", flags["a-local"]],
      [flags.b ?? "latest", flags["b-prefix"] ?? "Lattice-native", flags["b-local"]],
    ].map(([tag, prefix, local]) => sizesFor(local ? "local" : resolveTag(tag), dir, prefix, local));
    const out = flags.out ?? path.join(dir, "sizes.json");
    writeFileSync(out, JSON.stringify(sizes, null, 2));
    console.log(JSON.stringify(sizes, null, 2));
  } else if (command === "run") await runCommand(flags);
  else if (command === "fixture") fixtureCommand(flags);
  else if (command === "schedule") console.log(schedule(Number(flags.runs ?? 8)).map((r) => `${r.round}${r.warmup ? " warm-up" : ""}: ${r.order.join(" then ")}`).join("\n"));
  else if (command === "compare") compareCommand(rest[0], rest[1]);
  else if (command === "table") console.log(tableOf(JSON.parse(readFileSync(rest[0], "utf8")), rest[1] && JSON.parse(readFileSync(rest[1], "utf8"))));
  else {
    console.error("usage: ab-bench.mjs sizes|run|schedule|compare|table (see the file header)");
    process.exit(1);
  }
}

if (import.meta.url === pathToFileURL(process.argv[1]).href) await main();
