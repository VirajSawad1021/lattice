#!/usr/bin/env node
/**
 * Which CI jobs a change needs, decided once for ci.yml, gpui.yml and the
 * local `pnpm ci:local` (scripts/ci-local.mjs), so a branch runs the same
 * tier on a runner and on a Mac.
 *
 * Each changed path turns on the jobs that read it:
 *
 *   vitest              the Vitest shards: anything not named below, and a
 *                       file under docs/, src-tauri/ or gpui/ that a test
 *                       names (a test reading a spec or a manifest)
 *   lint-build          lint, knip, perf evidence, `pnpm build`, notices and
 *                       i18n: what vitest takes, plus the notice inputs
 *                       (manifests, lockfiles, Cargo files) and
 *                       docs/performance*
 *   perf-bench          the bench page and both engines' benchmarks: what the
 *                       production bundle reads, and the bench harness
 *   rust                the Tauri crates on macOS, Linux and Windows:
 *                       src-tauri/, rust-toolchain.toml, and a file elsewhere
 *                       a Tauri .rs `include_str!`s
 *   gpui                gpui.yml's jobs (build, unit tests and the e2e
 *                       scenario on macOS and Windows): gpui/, lattice-core,
 *                       the design-system exports and the src/ modules its
 *                       islands are built from, and a file a GPUI .rs
 *                       `include_str!`s
 *   literature-worker, open-slide-runtime, research-env, synara-pin
 *                       their own directories (and, for synara-pin, the pin)
 *
 * Documentation alone (docs/, top-level and .github/ Markdown, gpui/docs/,
 * LICENSE) turns on nothing. A change to ci.yml turns on all of ci.yml's
 * jobs, one to gpui.yml all of gpui.yml's, and one to .github/actions/
 * everything. A change to what picks the jobs, the local stages and the
 * trailer's cover (CI_CONTROL: this file, ci-local.mjs, ci-local-select.mjs,
 * gpui-e2e-modules.mjs and the Windows and Linux e2e tiers) runs their unit
 * tests and the lint and build job when nothing else but their tests and
 * documentation changed (selectorOnly): what can go wrong there is a wrong
 * pick, which those tests check, while the apps' own jobs would only run
 * main's code again. With any other file it runs everything, so a selector
 * change is never judged by its own picks.
 *
 * `--github` is the workflows' `changes` step. ci.yml and gpui.yml run for
 * a pull request (opened, synchronized, reopened or marked ready), for a
 * push to main, for a release tag and by dispatch; a draft pull request runs
 * nothing. A pull request is compared with its merge base with origin/main,
 * its head commit's CI-local trailer is read as below, and GPUI's Linux job
 * (`gpui-linux`) runs only for a tag or a dispatch, never for a pull request
 * or a push to main. A push to main is compared with the commit
 * before it, but always builds and unit-tests Rust on every platform and
 * GPUI on macOS and Windows, ignores any trailer, and runs no e2e (`e2e` false): its runs
 * exist to save the compile caches, and the Mac mini's nightly run
 * (nightly-e2e.yml) runs the whole scenario on main. It runs every job
 * (full) for a tag, a dispatch on main or with `full`, a dispatch whose
 * branch changes nothing against its base (a baseline of main), a head
 * commit with a `CI: full` trailer, or a pull request labelled `ci:full`.
 * A dispatch with `platform` (macos, linux or windows) runs
 * every job of that platform alone: the Rust and GPUI jobs there, nothing
 * else. Any other dispatch is compared with its merge base with origin/main,
 * or with its `base`. A head commit whose `CI-local: macos <tree> …` trailer
 * names its own tree (printed by `pnpm ci:local` after a green local pass)
 * skips each macOS job (Rust, GPUI, the WebKit benchmark) whose stages the
 * trailer records and whose needs they cover (scripts/ci-local-select.mjs):
 * a GPUI change that needs the whole e2e is covered only by `e2e=full`, one
 * that needs some modules by an e2e that ran them, and a release path only
 * by the full gate (`rust gpui e2e=full`). A docs-only trailer
 * (`docs from=<gate>`) stands for its gate's trailer when the gate is an
 * ancestor and everything since it is text (resolveCover): the gate's cover
 * must then cover the rest of the branch, release paths included, and the
 * text files are the docs-only pass's own. Linux and Windows always
 * run, and a tag or full run ignores the trailer. GPUI's macOS e2e runs the
 * smoke flow plus the modules the diff picks (`macos-e2e-only`, from
 * macosNeeds), or the whole scenario for a full run. GPUI's Windows job runs the whole e2e
 * scenario only for a change that can behave differently on Windows, and
 * for every full run; otherwise the smoke flow
 * (scripts/windows-e2e-tier.mjs, the `windows-e2e` output). Its Linux job
 * runs the whole scenario only for a change to what can behave differently
 * on Linux (the vendored GPUI crates, Linux-only code, the scenario's
 * harness), and for every full run; otherwise the smoke
 * flow (scripts/linux-gpui-e2e-tier.mjs, the `linux-e2e` output).
 *
 * Usage:
 *   node scripts/ci-tier.mjs [--base REF] [--full]   print the tier as JSON
 *   node scripts/ci-tier.mjs --github                 write $GITHUB_OUTPUT
 */
import { execFileSync } from "node:child_process";
import { appendFileSync, existsSync, readFileSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { coveredJobs, macosNeeds, parseTrailer, resolveCover } from "./ci-local-select.mjs";
import { changedFiles, rustIncludes } from "./gate-changed.mjs";
import { isMain } from "./lib/util.mjs";
import { harnessInputs } from "./perf-bench/harness-inputs.mjs";
import { linuxE2e } from "./linux-gpui-e2e-tier.mjs";
import { windowsE2e } from "./windows-e2e-tier.mjs";

const repo = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const git = (...args) => execFileSync("git", args, { cwd: repo, encoding: "utf8", maxBuffer: 64 * 1024 * 1024 }).trim();

export const JOBS = ["vitest", "lint-build", "perf-bench", "rust", "gpui", "literature-worker", "open-slide-runtime", "research-env", "synara-pin"];
const CI_JOBS = JOBS.filter((job) => job !== "gpui");
// What decides which jobs run and which a CI-local trailer may skip. A
// change to them alone runs CI_CONTROL_TESTS, every test that imports one of
// them (ci-tier.test.mjs checks the list); beside any other file, everything
// (selectorOnly). A diff that edits these lists themselves runs everything
// (github), so a change never widens the rule that judges it.
export const CI_CONTROL_TESTS = ["scripts/ci-local-mode.test.mjs", "scripts/ci-local-select.test.mjs", "scripts/ci-local.test.mjs", "scripts/ci-tier.test.mjs", "scripts/gpui-actions-e2e.test.mjs", "scripts/gpui-e2e-light.test.mjs", "scripts/gpui-e2e-modules.test.mjs", "scripts/gpui-e2e-verdict.test.mjs", "scripts/gpui-main-baseline-agent.test.mjs", "scripts/gpui-main-baseline.test.mjs", "scripts/gpui-nightly.test.mjs", "scripts/linux-gpui-e2e-tier.test.mjs", "scripts/windows-e2e-tier.test.mjs"];
export const CI_CONTROL = new Set(["scripts/ci-tier.mjs", "scripts/ci-local-select.mjs", "scripts/gpui-e2e-modules.mjs", "scripts/gpui-actions-e2e.mjs", "scripts/ci-local.mjs", "scripts/windows-e2e-tier.mjs", "scripts/linux-gpui-e2e-tier.mjs"]);

// What `pnpm build` reads besides the sources tsc already checked: a change
// to any of them can move the bundle the budgets measure.
export const BUNDLE_INPUTS = /^(src\/|public\/(?!pdfjs\/)|index\.html$|vite\.config\.ts$|package\.json$|pnpm-lock\.yaml$|tsconfig(\.node)?\.json$|scripts\/(app-size-report|app-size-report-selftest|check-webkit-compat|private-fonts|react-compiler-suppressions)\.)/;

// What gpui.yml's path filter used to list: the GPUI workspace, the crates
// it shares with the Tauri app (lattice-core and the lattice-theme it pulls
// in; ci-tier.test.mjs checks every path dependency is here), and the
// design-system exports it
// generates tokens and editor themes from, and the release notes
// lattice-gpui's build.rs compiles in. Then the Tauri app's modules its
// webview islands are built from (gpui/islands/vite.config.ts).
export const GPUI_INPUTS = /^(gpui\/|scripts\/(gpui-e2e-verdict\.mjs|gpui-e2e-known-failures\.json|gpui-main-baseline\.mjs|typst-helper-fake-release\.mjs)$|src\/release-notes\/|src-tauri\/lattice-(core|theme|mcp)\/|design-system\/(tokens\.json|code-themes\.(json|mjs)|screens\/)|src\/settings\/(code-themes|theme-customization)\.ts$|src\/editor\/(spreadsheet|board|presentation|markdown)\/|src\/canvas\/markdown-preview-sync\.ts$|src\/editor\/latex\/latex-text\.ts$|src\/(index|App)\.css$|src\/app-utils\.ts$|src\/i18n\/|src\/agent\/|src\/app\/use-synara-host\.ts$|src\/settings\/synara-settings-pane\.tsx$|src\/trellis\/(trellis-agent-surface\.tsx|trellis\.css)$|src\/app\/(git-workspace-frames\.tsx|git-repository-url\.ts|use-app-commands\.ts|key-combos\.ts|app-synara-embed\.ts|annotation-rounds\.ts|use-agent-spreadsheet-resolver\.ts|use-editor-comments\.ts|notify\.ts)$|src\/hooks\/use-latest-ref\.ts$|src\/app-types\.ts$|src\/components\/icon-tip\.tsx$|src\/components\/ui\/(motion|scroll-area)\.(tsx|css)$)/;
export const CODE_THEME_INPUTS = /^(design-system\/code-themes\.(json|mjs)|src\/settings\/(code-themes|theme-customization)\.ts)$/;

// Read by nothing that builds or tests. THIRD_PARTY_NOTICES.md is not here:
// `pnpm notices:check` verifies it and the GPUI app compiles it in. Nested
// Markdown elsewhere (the skills under src-tauri/, public/licenses/) ships.
const DOCS = /^(docs\/|gpui\/docs\/|\.github\/ISSUE_TEMPLATE\/|\.github\/[^/]+\.md$|(?!THIRD_PARTY_NOTICES\.md$)[^/]+\.md$|LICENSE$|NOTICE$)/;
const NOTICE_INPUTS = /^(package\.json|pnpm-lock\.yaml|src-tauri\/(lattice-core\/)?Cargo\.(toml|lock)|scripts\/generate-notices\.mjs|scripts\/lib\/.*\.mjs|(public\/licenses|third_party\/upstream-licenses)\/.*|THIRD_PARTY_NOTICES\.md)$/;
const PERF_EVIDENCE_INPUTS = /^(docs\/performance(\.md|-history\.md|-data\/.*)|scripts\/check-perf-evidence\.mjs)$/;
const PERF_BENCH_INPUTS = /^(scripts\/perf-bench(\.mjs|\/)|tools\/(mock-backend|perf-bench)\/|\.github\/actions\/bench-page\/)/;
const RESEARCH_ENV_INPUTS = /^(research-env\/|src-tauri\/templates\/)/;

/**
 * The paths under docs/, src-tauri/ and gpui/ that a Vitest test names in a
 * string, each with the test: a test that reads a spec, a manifest or the
 * Rust sources (the host error catalog scans src-tauri/src) sees that file
 * change. A name is read as a prefix, so a directory covers its files.
 * This file's own test names paths only as examples, so it is left out.
 */
function testReadPaths() {
  let out = "";
  try {
    out = git("grep", "-oE", "(docs|src-tauri|gpui)/[A-Za-z0-9_./-]+", "--", "*.test.ts", "*.test.tsx", "*.test.mjs", ":!gpui/", ":!scripts/ci-tier.test.mjs");
  } catch {
    // git grep exits 1 when nothing matches.
  }
  return out
    .split("\n")
    .filter(Boolean)
    .map((line) => {
      const at = line.indexOf(":");
      return { test: line.slice(0, at), read: line.slice(at + 1).replace(/[./]+$/, "") };
    });
}

/** Files outside gpui/ that a GPUI .rs compiles in (THIRD_PARTY_NOTICES.md among them). */
function gpuiIncludes() {
  const includes = [];
  for (const source of git("ls-files", "-z", "gpui/crates/*.rs").split("\0").filter(Boolean)) {
    const text = readFileSync(path.join(repo, source), "utf8");
    if (!text.includes("include_")) continue;
    for (const match of text.matchAll(/\binclude_(?:str|bytes)!\(\s*"([^"]+)"/g)) {
      const target = path.posix.normalize(path.posix.join(path.posix.dirname(source), match[1]));
      if (!target.startsWith("gpui/") && !target.startsWith("..")) includes.push(target);
    }
  }
  return includes;
}

/**
 * Whether the diff from `base` edits a line (not a comment) naming one of
 * the lists that decide what counts as the selector's change alone. Such a
 * diff takes every job (ciTier's `selector: false`), so a change never
 * widens the rule that judges it; the lists stay one-line literals for this
 * (ci-tier.test.mjs).
 */
export function selectorListsEdited(base, files) {
  if (!base || !files.includes("scripts/ci-tier.mjs")) return false;
  // Against the working tree, which is HEAD in CI and holds a local run's
  // uncommitted edits too.
  return git("diff", "-U0", base, "--", "scripts/ci-tier.mjs")
    .split("\n")
    .filter((line) => /^[-+](?![-+])/.test(line) && !/^[-+]\s*(\/\/|\*|\/\*)/.test(line))
    .some((line) => /\b(CI_CONTROL|CI_CONTROL_TESTS|DOCS)\b/.test(line));
}

const KNOWN_FAILURES = "scripts/gpui-e2e-known-failures.json";

/**
 * Whether the diff from `base` to the working tree changes the known GPUI e2e
 * failures only in ways no macOS run can show: it removes entries, or edits
 * entries for other platforms, so the steps macOS excuses (each with its
 * tier) are the same or fewer. Removing one makes the verdict stricter, which
 * main's nightly checks; another platform's entries matter only to that
 * platform's hosted job. Such an edit takes the verdict's tests and no GPUI
 * build or e2e (ciTier's `inertKnown`). A file that cannot be read on either
 * side is not inert.
 */
export function knownFailuresInert(base, files) {
  if (!base || !files.includes(KNOWN_FAILURES)) return false;
  try {
    return macosExcusesKept(git("show", `${base}:${KNOWN_FAILURES}`), readFileSync(path.join(repo, KNOWN_FAILURES), "utf8"));
  } catch {
    return false;
  }
}

/** Whether `after` (the known-failures file's text) excuses on macOS only steps `before` excused there, each in the same tier. */
export function macosExcusesKept(before, after) {
  const macos = (text) => new Map(JSON.parse(text).steps.filter((entry) => entry.platforms.includes("macos")).map((entry) => [entry.step, entry.tier ?? "failing"]));
  const kept = macos(before);
  return [...macos(after)].every(([step, tier]) => kept.get(step) === tier);
}

/**
 * The tier for these changed files: each job's flag, and the first files
 * that turned each on. When the only Vitest inputs that changed are files
 * tests name (a Rust source, a spec), `vitestFiles` lists just those tests
 * and the shards run them alone. `scan` carries what the git scans find;
 * tests pass their own.
 */
export function ciTier(files, { full = false, scan = null, selector = true, inertKnown = false } = {}) {
  const jobs = Object.fromEntries(JOBS.map((job) => [job, full]));
  const why = Object.fromEntries(JOBS.map((job) => [job, full ? ["full run"] : []]));
  if (full) return { full, jobs, why, vitestFiles: [], gpuiFiles: [], macosInert: [], docsOnly: false };
  const { testReads, rustTargets, gpuiTargets, harness } = scan ?? {
    testReads: testReadPaths(),
    rustTargets: rustIncludes().map(({ target, prefix }) => ({ target, prefix })),
    gpuiTargets: gpuiIncludes(),
    harness: harnessInputs(),
  };
  const harnessSet = new Set(harness);
  const vitestFiles = new Set();
  let vitestAll = false;
  const gpuiFiles = [];
  // GPUI inputs whose change no macOS run can show (an inert known-failures
  // edit): the Windows and Linux tiers still read them from gpuiFiles, and
  // macosNeeds picks no e2e for them.
  const macosInert = [];
  const on = (job, file) => {
    jobs[job] = true;
    if (job === "gpui" && !gpuiFiles.includes(file)) gpuiFiles.push(file);
    if (why[job].length < 5 && !why[job].includes(file)) why[job].push(file);
  };
  // Only the selector, its tests and documentation: their tests and the
  // lint, not the apps' jobs on code main already ran.
  // A deleted test of the list would match nothing and pass, so it runs
  // everything.
  const selectorOnly =
    selector &&
    files.some((file) => CI_CONTROL.has(file)) &&
    files.every((file) => CI_CONTROL.has(file) || CI_CONTROL_TESTS.includes(file) || DOCS.test(file)) &&
    CI_CONTROL_TESTS.every((test) => existsSync(path.join(repo, test)));
  if (selectorOnly) {
    for (const file of files.filter((file) => !DOCS.test(file))) {
      on("vitest", file);
      on("lint-build", file);
    }
    // A test that reads a changed doc runs, as it would without the selector.
    for (const { read, test } of testReads) {
      if (files.some((file) => DOCS.test(file) && (file === read || file.startsWith(`${read}/`)))) vitestFiles.add(test);
    }
    return { full, jobs, why, vitestFiles: [...new Set([...CI_CONTROL_TESTS, ...vitestFiles])].sort(), gpuiFiles, macosInert: [], docsOnly: false };
  }
  for (const file of files) {
    if (CI_CONTROL.has(file) || file.startsWith(".github/actions/")) {
      vitestAll = true;
      for (const job of JOBS) on(job, file);
      continue;
    }
    if (file === ".github/workflows/ci.yml") {
      vitestAll = true;
      for (const job of CI_JOBS) on(job, file);
      continue;
    }
    if (file === ".github/workflows/gpui.yml") {
      on("gpui", file);
      continue;
    }
    // No GPUI job (knownFailuresInert); a dispatch for one platform still
    // forces it on, and then the Windows and Linux e2e tiers read the file
    // from gpuiFiles.
    if (file === KNOWN_FAILURES && inertKnown) {
      gpuiFiles.push(file);
      macosInert.push(file);
      vitestFiles.add("scripts/gpui-e2e-verdict.test.mjs");
      for (const { read, test } of testReads) if (read === file) vitestFiles.add(test);
      on("vitest", file);
      continue;
    }
    for (const { read, test } of testReads) {
      if (file !== read && !file.startsWith(`${read}/`)) continue;
      vitestFiles.add(test);
      on("vitest", file);
    }
    if (PERF_EVIDENCE_INPUTS.test(file) || NOTICE_INPUTS.test(file)) on("lint-build", file);
    if (DOCS.test(file)) continue;
    if (BUNDLE_INPUTS.test(file) || harnessSet.has(file) || PERF_BENCH_INPUTS.test(file)) on("perf-bench", file);
    if (GPUI_INPUTS.test(file) || gpuiTargets.includes(file)) on("gpui", file);
    if (file === "scripts/synara-runtime.json") on("synara-pin", file);
    if (RESEARCH_ENV_INPUTS.test(file)) on("research-env", file);
    if (file === "rust-toolchain.toml" || file.startsWith("src-tauri/") || rustTargets.some(({ target, prefix }) => (prefix ? file.startsWith(target) : file === target))) on("rust", file);
    if (file.startsWith("tools/open-slide-runtime/") || file === "scripts/prepare-presentation-runtime.mjs") on("open-slide-runtime", file);
    if (file.startsWith("literature-worker/")) {
      on("literature-worker", file);
      continue;
    }
    // Read by their own jobs above and by nothing the Vitest shards or the
    // lint-and-build job run, unless a test names the file.
    if (file.startsWith("gpui/") || file.startsWith("src-tauri/") || file.startsWith("research-env/") || file === "rust-toolchain.toml") continue;
    vitestAll = true;
    on("vitest", file);
    on("lint-build", file);
  }
  return { full, jobs, why, vitestFiles: vitestAll ? [] : [...vitestFiles].sort(), gpuiFiles, macosInert, docsOnly: files.length > 0 && JOBS.every((job) => !jobs[job]) };
}

/** Whether a `CI-local: macos <tree> …` trailer in the commit message names `tree` (scripts/ci-local-select.mjs reads what it covers). */
export function localMacosPass(message, tree) {
  const cover = parseTrailer(message);
  return Boolean(cover && tree.startsWith(cover.tree));
}

/**
 * Whether a CI-local trailer may stand for macOS jobs in this run. Never on a
 * tag, which checks the release for real, nor in a full run, nor on a push to
 * main, which builds to save the compile cache: those run the hosted macOS
 * jobs whatever the message carries.
 */
export function trailerHonoured({ full, ref, mainPush = false }) {
  return !full && !mainPush && !ref.startsWith("refs/tags/");
}

/**
 * Whether the macOS WebKit benchmark is skipped. A tag and a full run always
 * run it; anything else skips it unless the change touches its tooling (or the
 * trailer does not cover it). A push to main is not special here: it builds to
 * save caches and has no business measuring the frozen classic app.
 */
export function webkitSkip({ full, ref, cover, covered, needsWebkit }) {
  return trailerHonoured({ full, ref }) && (cover ? covered : !needsWebkit);
}

export const PLATFORMS = ["macos", "linux", "windows"];

/** Whether the head commit or the branch's open pull request asks for every job. */
export function wantsFull(message, labels = []) {
  return /^CI:\s*full\s*$/im.test(message) || labels.includes("ci:full");
}

function pullRequestLabels(branch) {
  const repository = process.env.GITHUB_REPOSITORY;
  if (!repository || !branch || !process.env.GH_TOKEN) return [];
  try {
    const owner = repository.split("/")[0];
    const out = execFileSync("gh", ["api", `repos/${repository}/pulls?state=open&head=${owner}:${branch}`, "--jq", "[.[].labels[].name]"], { encoding: "utf8" });
    return JSON.parse(out || "[]");
  } catch (error) {
    console.log(`ci-tier: could not read the branch's pull request labels (${error.message.split("\n")[0]}); going on without them`);
    return [];
  }
}

/**
 * What a workflow event asks of the tier, from the event name, the ref and the
 * pull request's draft flag: `draft` runs nothing, `main` is a push to main
 * (every build and unit test, no e2e), `pull` is a ready pull request;
 * GPUI's Linux job stays off both, and anything else is a tag or a dispatch.
 */
export function eventKind({ event, ref, draft = false }) {
  if (event === "pull_request") return draft ? "draft" : "pull";
  if (event === "push" && ref === "refs/heads/main") return "main";
  return "other";
}

/** The pull request's event payload (labels and draft flag), `{}` anywhere else. */
function eventPayload() {
  try {
    return JSON.parse(readFileSync(process.env.GITHUB_EVENT_PATH, "utf8"));
  } catch {
    return {};
  }
}

/**
 * The module list `script/e2e --only` takes for the GPUI macOS job, from what
 * macosNeeds says the diff needs: "" for the whole scenario, `smoke` for the
 * smoke flow alone, else the picked modules (the smoke flow runs with them).
 */
export function macosE2eOnly(e2e) {
  if (e2e?.full) return "";
  return e2e?.modules?.length ? e2e.modules.join(",") : "smoke";
}

function writeOutputs(outputs) {
  if (process.env.GITHUB_OUTPUT) appendFileSync(process.env.GITHUB_OUTPUT, Object.entries(outputs).map(([key, value]) => `${key}=${value}\n`).join(""));
}

function github() {
  const event = process.env.GITHUB_EVENT_NAME;
  const ref = process.env.GITHUB_REF ?? "";
  const branch = ref.startsWith("refs/heads/") ? ref.slice("refs/heads/".length) : "";
  const message = git("log", "-1", "--format=%B", "HEAD");
  const payload = eventPayload();
  const kind = eventKind({ event, ref, draft: payload.pull_request?.draft === true });
  const mainPush = kind === "main";
  if (kind === "draft") return idle();
  let reason = null;
  const platform = process.env.INPUT_PLATFORM || "all";
  if (platform !== "all" && !PLATFORMS.includes(platform)) throw new Error(`ci-tier: unknown platform ${platform}`);
  if (ref.startsWith("refs/tags/")) reason = "a tag";
  else if (platform !== "all") reason = `a dispatch for ${platform} alone`;
  else if (event === "workflow_dispatch" && process.env.INPUT_FULL === "true") reason = "a dispatch with full";
  else if (event === "workflow_dispatch" && branch === "main") reason = "a dispatch on main";
  else if (wantsFull(message, event === "pull_request" ? (payload.pull_request?.labels ?? []).map((label) => label.name) : pullRequestLabels(branch))) reason = "a `CI: full` trailer or the `ci:full` label";

  let base = null;
  if (!reason && process.env.INPUT_BASE) base = git("rev-parse", "--verify", `${process.env.INPUT_BASE}^{commit}`);
  else if (!reason && mainPush) {
    const before = payload.before ?? "";
    try {
      if (!before || /^0+$/.test(before)) throw new Error("no previous commit");
      git("merge-base", "--is-ancestor", before, "HEAD");
      base = before;
    } catch {
      reason = "a push to main whose previous commit is unknown";
    }
  } else if (!reason) base = git("merge-base", "origin/main", "HEAD");

  const files = base ? git("-c", "core.quotePath=false", "diff", "--no-renames", "--name-only", base, "HEAD").split("\n").filter(Boolean) : [];
  if (!reason && event === "workflow_dispatch" && files.length === 0) reason = "a dispatch of a branch that changes nothing (a baseline)";
  const tier = ciTier(files, { full: Boolean(reason), selector: !selectorListsEdited(base, files), inertKnown: knownFailuresInert(base, files) });
  if (platform !== "all") for (const job of JOBS) tier.jobs[job] = job === "rust" || job === "gpui";
  // Main's runs save the compile caches, so they build and unit-test the
  // Rust and GPUI jobs whatever the merge touched.
  if (mainPush) tier.jobs.rust = tier.jobs.gpui = true;
  const named = trailerHonoured({ full: tier.full, ref, mainPush }) && localMacosPass(message, git("rev-parse", "HEAD^{tree}")) ? parseTrailer(message) : null;
  // A docs-only pass checked the text files since its gate; the gate's own
  // cover has to cover everything else the branch changes.
  const { cover, docsFiles, reason: docsRefused } = resolveCover(named, { cwd: repo });
  const gated = files.filter((file) => !docsFiles.includes(file));
  const needs = macosNeeds(docsFiles.length ? ciTier(gated, { selector: !selectorListsEdited(base, gated), inertKnown: knownFailuresInert(base, gated) }) : tier, gated, base);
  const local = coveredJobs(cover, needs);
  const windows = windowsE2e(tier.gpuiFiles, { full: tier.full });
  const linux = linuxE2e(tier.gpuiFiles, { full: tier.full });
  const macosOnly = macosE2eOnly(tier.full ? { full: true } : needs.e2e);
  const groups = { rust: "Rust", gpui: "GPUI", webkit: "WebKit benchmark" };
  const needed = Object.keys(groups).filter((group) => (group === "webkit" ? tier.jobs["perf-bench"] : tier.jobs[group]));
  // The WebKit benchmark measures the classic app, frozen on macOS: a branch
  // that does not touch its tooling skips it, trailer or not (macosNeeds).
  // Tags and full runs, which honour no trailer, still run it.
  const webkitSkipped = webkitSkip({ full: tier.full, ref, cover, covered: local.webkit.covered, needsWebkit: macosNeeds(tier, gated).webkit });
  const lines = [
    reason ? `Every job: ${reason}.` : `Compared with ${base.slice(0, 9)}: ${files.length} changed file(s).`,
    ...(docsRefused ? [`The head commit's docs-only trailer is not taken: ${docsRefused}.`] : []),
    ...(tier.jobs["perf-bench"] && !cover && webkitSkipped ? ["macOS WebKit benchmark: skipped, the branch does not touch its tooling (touchesWebkitBench)."] : []),
    ...(cover
      ? [
          `The head commit's CI-local trailer names this tree (${cover.line.trim()}).`,
          ...(named.docs ? [`It is a docs-only pass on the gate at ${cover.from.slice(0, 9)}, which records ${parseTrailer(git("log", "-1", "--format=%B", cover.from)).line.trim()}; ${docsFiles.length} text file(s) since then.`] : []),
          ...needed.map((group) => (local[group].covered ? `- macOS ${groups[group]}: skipped, the trailer covers it.` : `- macOS ${groups[group]}: runs, ${local[group].reason}.`)),
        ]
      : []),
    "",
    "| jobs | run | first inputs |",
    "| --- | --- | --- |",
    ...(tier.vitestFiles.length ? [`Vitest runs only these tests (those that name a changed file, or the CI-selection scripts' own): ${tier.vitestFiles.join(", ")}.`, ""] : []),
    ...JOBS.map((job) => `| ${job} | ${tier.jobs[job] ? "yes" : "no"} | ${tier.why[job].map((file) => `\`${file}\``).join(", ")} |`),
    ...(tier.jobs.gpui
      ? [
          "",
          `GPUI Windows e2e: ${windows.e2e === "full" ? "the whole scenario" : "the smoke flow"} (${windows.why.join("; ")}).`,
          ...(kind === "other" ? [`GPUI Linux e2e: ${linux.e2e === "full" ? "the whole scenario" : "the smoke flow"} (${linux.why.join("; ")}).`] : ["GPUI Linux job: not run on a pull request or a push to main."]),
          `GPUI macOS e2e: ${mainPush ? "none, a push to main builds and unit-tests only" : macosOnly === "" ? "the whole scenario" : `the smoke flow${macosOnly === "smoke" ? " alone" : ` and ${macosOnly}`}`}.`,
        ]
      : []),
  ];
  console.log(lines.join("\n"));
  if (process.env.GITHUB_STEP_SUMMARY) appendFileSync(process.env.GITHUB_STEP_SUMMARY, `## CI tier\n\n${lines.join("\n")}\n`);
  const outputs = {
    ...tier.jobs,
    "vitest-files": tier.vitestFiles.join(" "),
    "macos-local-rust": Boolean(cover) && local.rust.covered,
    "macos-local-gpui": Boolean(cover) && local.gpui.covered,
    "macos-local-webkit": webkitSkipped,
    "windows-e2e": windows.e2e,
    "linux-e2e": linux.e2e,
    "macos-e2e-only": macosOnly,
    // A push to main only builds and unit-tests: the Mac mini's nightly run
    // has the whole scenario.
    e2e: !mainPush,
    "gpui-linux": kind === "other",
    full: tier.full,
    ...Object.fromEntries(PLATFORMS.map((name) => [name, platform === "all" || platform === name])),
    "all-platforms": platform === "all",
  };
  writeOutputs(outputs);
}

/** A draft pull request: every job off, so each check reports skipped until it is marked ready. */
function idle() {
  const line = "A draft pull request runs nothing; marking it ready for review runs the jobs its change needs.";
  console.log(line);
  if (process.env.GITHUB_STEP_SUMMARY) appendFileSync(process.env.GITHUB_STEP_SUMMARY, `## CI tier\n\n${line}\n`);
  writeOutputs({
    ...Object.fromEntries(JOBS.map((job) => [job, false])),
    "vitest-files": "",
    "macos-local-rust": false,
    "macos-local-gpui": false,
    "macos-local-webkit": false,
    "windows-e2e": "smoke",
    "linux-e2e": "smoke",
    "macos-e2e-only": "smoke",
    e2e: false,
    "gpui-linux": false,
    full: false,
    ...Object.fromEntries(PLATFORMS.map((name) => [name, true])),
    "all-platforms": true,
  });
}

function main() {
  const argv = process.argv.slice(2);
  if (argv.includes("--github")) return github();
  const base = argv.includes("--base") ? argv[argv.indexOf("--base") + 1] : "origin/main";
  const { mergeBase, files } = changedFiles(base);
  const tier = ciTier(files, { full: argv.includes("--full") });
  console.log(JSON.stringify({ base, mergeBase, files: files.length, ...tier, windowsE2e: tier.jobs.gpui ? windowsE2e(tier.gpuiFiles, { full: tier.full }) : null, linuxE2e: tier.jobs.gpui ? linuxE2e(tier.gpuiFiles, { full: tier.full }) : null }, null, 2));
}

if (isMain(import.meta.url)) main();
