# Agent validation

How a coding agent proves a change, recovers from a red check, resumes an
interrupted session, reads evidence, and reviews. Reached from `CLAUDE.md`.

## Prove the change

An ordinary fix ships as a pull request. Nothing runs locally before its
merge, and no build, benchmark or e2e runs on the pull request. GitHub runs
only the fast jobs of `ci.yml` on it: lint, typecheck, knip, the Vitest unit
tests, and the Rust format check, clippy and compile on macOS, Linux and
Windows. Everything runs once on main before a release (see below), and the
pre-release run on the Mac mini is the last windowed check.

The local commands below belong to that pre-release run, or to a run the captain
asks for by name. `pnpm gate:changed` is the quick local gate (2–5 min;
the App suites run for any change reachable from `App.tsx`): lint, knip,
typecheck, the i18n catalogs, and, when their inputs changed, `perf:evidence`,
`notices:check`, the GPUI host error catalog
(`scripts/gpui-host-errors.mjs --check`), the GPUI animated icons
(`scripts/gpui-animated-icons.mjs --check`), the GPUI symbol palette glyphs
(`scripts/gpui-symbol-glyphs.mjs --check`), `cargo fmt --check` for the Tauri crates (a `.rs` file under `src-tauri/`)
and `gpui/script/fmt --check` for the GPUI workspace and its e2e modules (a `.rs` file under `gpui/`); then the tests within two imports
of your changed sources (their own tests and their importers' tests,
`scripts/lib/import-graph.mjs`; every test counts as importing the vitest
setup file; a test three or more imports away, such as a suite that mounts the
whole app, runs in the nightly and release CI), the tests `vitest related` finds
from any other changed file (a stylesheet, a JSON file), and `pnpm test:invariants`, the tests that read
stylesheets and fixtures, or run scripts, no import leads to. The scripts
tests within two imports run once more in a one-commit copy of the working
tree with no remote and no global git config (`scripts/shallow-tests.mjs`, a
few seconds), as CI's test job checks out a tag: a test that reads `HEAD~1` or `origin/main` passes on every
Mac and fails there. Do not assemble
your own list of test files. The no-mistakes pipeline's test step runs this
same gate (`.no-mistakes.yaml`).

`pnpm signoff` (or `mise run signoff`) is optional and slower; nothing
requires or waits for it before merge. Reach for it when a change goes past
what the gate covers. It runs the same stages
plus, each only when your branch changed its inputs: the production bundle's
WebKit check and startup budgets (the eager-JS budget among them), the bench
harness, the Synara pin check, clippy and `cargo test` for the changed Tauri
crates, and for `gpui/` (or `lattice-core`, the design-system exports it
reads, and the `src/` modules its webview islands are built from, listed in
`GPUI_INPUTS` in `scripts/signoff.mjs`) rustfmt, the release build, the unit tests and the `e2e` scenario on a
scratch fixture with a scratch `HOME` (`gpui/script/e2e`). Expect about 5–10
minutes without GPUI; a GPUI release build adds its own, and only one runs on
the machine at a time. When every stage passes and the tree is clean, it
records a green `signoff` commit status on that exact commit (informational)
through
[gh-signoff](https://github.com/basecamp/gh-signoff)
(`gh extension install basecamp/gh-signoff`; without it, the same status
through `gh api`). `--no-status` runs the
checks without recording anything, and `--gpui` forces the GPUI stages.

The no-launch rule is about the installed or release Lattice app and the
Tauri host: never run those. The locally built GPUI binary
(`gpui/target/release/lattice-gpui`) and its offscreen `e2e` scenario may run,
on a scratch copy of `gpui/fixtures/e2e` with a scratch `HOME`, which is what
`pnpm signoff` does.

Build that binary with `node scripts/gpui-build.mjs` from the repository root,
not with `cargo build` in your worktree.
It mirrors your checkout, uncommitted edits included, into one build tree the
machine shares, builds the release binary with `offscreen-shots` there under the
machine-wide GPUI lock, and copies it back to `gpui/target/release/lattice-gpui`
for `gpui/script/e2e`.
Every checkout builds from the same paths there, so Cargo rebuilds only what
changed since the last build, whichever worktree ran it: about 10 s for a change
to `lattice-gpui` from a brand-new worktree, and about 2 minutes for one to the
vendored `gpui` crate everything builds on.
In a new worktree, a plain `cargo build` starts cold (about 5.5 minutes on an
idle machine, much longer while other builds run), because sccache keys Rust
compiles on the checkout's absolute paths.
Run it in the foreground and wait for it; if a command timeout stops it, run it
again, since the shared tree keeps what was already built.
A worktree that builds GPUI only this way needs nothing else in its own
`gpui/target`: a target left by an earlier plain `cargo build` (10–17 GB) can go
with `rm -rf gpui/target`, and the next `node scripts/gpui-build.mjs` puts the
binary back.
Arguments after `--` run another cargo command there instead, for example
`node scripts/gpui-build.mjs -- test --release --locked --workspace --features lattice-gpui/offscreen-shots`.
A `--manifest-path` runs it on the Tauri crates in the same shared tree, for example
`node scripts/gpui-build.mjs -- clippy --manifest-path src-tauri/Cargo.toml --all-targets --all-features -- -D warnings`.
In a no-mistakes run worktree, send every cargo command that compiles (check, clippy, test, build) through it: a plain one there leaves a cold 8–10 GB `gpui/target` or 2–3 GB `src-tauri/target` in every run.
The run worktree enforces this: the pipeline's prepare command (`node scripts/run-worktree-cargo-guard.mjs install`) writes a git-ignored `.cargo/config.toml` whose rustc wrapper makes a compiling cargo command fail within a second, before `target/` grows, and print the same command through `scripts/gpui-build.mjs` to run instead.
no-mistakes runs the prepare command only when the test step starts, after the review step's agent has already compiled to check its fixes, so the same command also writes a `.cargo/config.toml` and wrapper one directory up, in `<no-mistakes home>/worktrees/<repo>/`.
That directory outlives each run and Cargo reads the config of every directory above the one it runs in, so every later run worktree is guarded from its first cargo command.
`cargo fmt` and `cargo metadata` still run, `LATTICE_ALLOW_LOCAL_CARGO=1` lifts the guard for one command, and deleting both files lifts it for good.
A machine can guard every new Lattice worktree without the pipeline, with a switch like the no-windows one, which a crewmate turns on once per computer (the Mac mini, the MacBook):

```bash
pnpm dev:cargo-guard on      # off, status; a file in ~/.config/lattice-dev, shared by every worktree
```

`on` writes a `.cargo/config.toml` and rustc wrapper into the folder that holds this machine's task worktrees (the folder above this checkout; `--dir DIR` names another, `--all` also guards worktrees already in use).
Cargo applies that file to every checkout under the folder from its first command, so a new worktree needs nothing installed in it (a git hook would not do: the repository's `core.hooksPath` is the worktree's own `.husky/_`, which exists only after `pnpm install`).
The wrapper guards only a Lattice checkout (one with `scripts/run-worktree-cargo-guard.mjs`) whose `.git` file is newer than the switch, so a worktree a task is already building in keeps working, and it runs every other project's checkout through whatever wrapper your own `~/.cargo/config.toml` names (sccache), unchanged.
A plain compiling cargo command in a guarded worktree is refused with the same command through `scripts/gpui-build.mjs`; `LATTICE_ALLOW_LOCAL_CARGO=1` lifts it for one command, and `off` removes the files at once.
Lane worktrees, the primary checkout, the shared build tree and CI never run that prepare command, so plain cargo there is unchanged, apart from what the machine's switch above guards.
The pipeline's test and lint commands start with `node scripts/run-worktree-cargo-guard.mjs check`, which fails when the run worktree's `gpui/target` or `src-tauri/target` holds more than 500 MB besides the `lattice-gpui` binaries `scripts/gpui-build.mjs` copies back, and prints the `rm -rf` that frees it.
One `CARGO_TARGET_DIR` shared by every checkout is not the fix: Cargo judges freshness by mtime and names path crates relative to the workspace root, so a worktree checked out before another's build silently reuses that build's artifacts and tests the other worktree's code.

`LATTICE_BUILD_ROOT` moves a checkout's own build outputs off its disk (`scripts/lib/build-root.mjs`); unset, every path stays where it was.
Set it to an absolute path of this checkout's own, for example `LATTICE_BUILD_ROOT=/Volumes/LatticeBuild/targets/<thread code>` on the crew's Mac mini, and `pnpm ci:local`, `pnpm gate:changed`, and `scripts/gpui-e2e-light.mjs` write under it:

| Under the root | Without it | What |
| --- | --- | --- |
| `tmp/` | `.tmp/` | The gate's stage logs (`gate-changed/`), the e2e verdicts, and the `TMPDIR` `pnpm ci:local` gives every stage: each scripted GPUI run's `lattice-scenario-<pid>` folder (its Typst support, about 63 MB, removed when the run quits, or by the next scripted run once a run that never quit is gone), the e2e scratch, test fixtures and Node's compile cache. Not cargo's: `scripts/gpui-build.mjs` and `scripts/windows-clippy.mjs` run it with the system's per-user temp folder (`scripts/lib/cargo-env.mjs`), since a compile that starts the machine-wide sccache server hands it its `TMPDIR` until the server idles out, and every Rust compile on the Mac fails once that folder is deleted. |

The machine-wide shared build tree and the main baseline stay at `LATTICE_GPUI_BUILD_DIR` (on the Mac mini, `~/Library/Caches/lattice-gpui-build` already links to the external disk), and the locks stay in `/tmp`.
The copied-back `gpui/target/<profile>/lattice-gpui` (about 250 MB) stays in the checkout: the app finds the checkout's island pages, PDFium and runtimes from its binary's real path, so a binary linked in from elsewhere runs without them (the Agent, Visual and Markdown islands fail to load).
Use one root per checkout, so gates don't write over each other's logs and verdicts; `ci:local` clears the variable for the main-baseline worktree it records in. Delete the root when the checkout is done.

A `cargo test` through `scripts/gpui-build.mjs` fails as soon as one test runs past a per-test limit (300 s, or `LATTICE_GPUI_TEST_TIMEOUT_SECONDS`), naming the test, instead of holding the build lock while it loops; the limit counts from libtest's "has been running for over 60 seconds" line, so it is never under a minute.
The build lock (`scripts/lib/gpui-lock.mjs`) prints a timestamped line on acquire and release, and a waiter prints its waiting line every minute with the holder and how long it has held.
A waiter takes it over from a holder that died, or that has held it past 30 minutes (`LATTICE_GPUI_BUILD_LOCK_MAX_MINUTES`); a holder that was taken over leaves its successor's lock alone when it exits.

### What the validation commands cost

Declare a run's processors and memory from these measurements, not a guess of 10–12 GB.
They are the peak of the command's whole process tree on the Mac mini (12 cores, 16 GB), sampled every one or two seconds by `node scripts/peak-usage.mjs [--interval S] [--out FILE] -- <command>`, which you can wrap around any command to measure another.
Memory is the sum of resident sizes, which counts shared pages once per process, so it reads a little high.
Cores are the sum of `ps` CPU shares over 100, so a peak of 11.8 means about 12 cores busy at once for a moment, though `CARGO_BUILD_JOBS` is 4: rustc's own threads and the linker add to it.

| Command (warm shared tree) | Peak memory | Peak cores | Mean cores | Time |
| --- | --- | --- | --- | --- |
| `node scripts/gpui-build.mjs` after a one-line change in `lattice-gpui` | 5.8 GB | 11.8 | 4.2 | 87 s |
| `node scripts/gpui-build.mjs -- test --release --locked --workspace …` after the same change (test compile and run) | 5.3 GB | 11.7 | 3.7 | 110 s |
| `node scripts/windows-clippy.mjs`, cold shared tree | 4.0 GB | 2.8 | 0.5 | 136 s |
| `node scripts/windows-clippy.mjs`, warm | under 1 GB (it only mirrors and checks) | 1 | 1 | 3 s |
| `pnpm ci:local --headless --full`, with a one-line GPUI rebuild | 5.8 GB | 11.2 | 2.2 | 448 s |
| `pnpm ci:local --headless --full`, everything warm | 3.8 GB | 3.1 | 0.7 | 289 s |

So declare about 6 GB and 12 processors for a GPUI build, a test compile or a whole `--headless` gate, and about 4 GB and 3 processors for the Windows check alone.
The GPUI build lock keeps two GPUI builds from running at once, but the Windows check has a lock of its own and runs beside one, so a run that does both adds the two (about 10 GB).
A cold GPUI build in a new tree takes about 10 minutes and more memory than the warm rebuilds above; these figures are for a branch that rebuilds in the shared tree.
The `--full` gate's bench harness stage (`pnpm test:e2e-harness`) times out on the Mac mini at the base commit as well, with or without this change.

### CI tiers, and `pnpm ci:local`

GitHub runs `ci.yml` and `gpui.yml` for every push to main, for a release tag
and by hand. `ci.yml` also runs for a pull request that is ready for review (a
draft runs nothing), but only its fast jobs: lint, typecheck, knip, the Vitest
shards, and the Rust format check, clippy and compile on macOS, Linux and
Windows. The benchmarks, the research environment, `cargo test` and the
whole of `gpui.yml` (every e2e run) do not run for a pull request. The nightly e2e
(`nightly-e2e.yml`, on the Mac mini) still runs the whole GPUI scenario on
main every night, and a push to main only builds and runs the unit tests, to
save the compile caches. A tag runs every job. A dispatch
(`gh workflow run ci.yml --ref <ref>`) runs only the jobs its change needs
against its merge base with `origin/main`; `scripts/ci-tier.mjs` decides,
`pnpm ci:local` picks its stages from the same tier, and the header lists each
job group's inputs:

| The branch changes | A dispatch runs |
| --- | --- |
| documentation only (`docs/`, top-level Markdown, `gpui/docs/`) | nothing past the `changes` job |
| a document a test reads (a spec, `docs/performance*`) | those tests, or the perf-evidence check |
| `src-tauri/` only | Rust on macOS, Linux and Windows, plus the few tests that read Rust sources |
| `gpui/` only | `gpui.yml` only |
| `src/` and other frontend code | the Vitest shards, lint-and-build, and the benchmarks when the bundle's inputs changed |
| `ci.yml`, `gpui.yml`, `.github/actions/` or `scripts/ci-tier.mjs` | that workflow's every job |

GPUI's Windows job always runs the release build and every unit test, but
the whole e2e scenario (25–40 minutes there) only for a change that can
behave differently on Windows: the platform-neutral crates, `cfg(windows)`
code, Windows packaging, the scenario's harness and fixtures, the workflows,
lattice-core and the design-system tokens. A change whose every GPUI input is
macOS-only (the `gpui_macos` and `gpui_apple` patches, files named for
macOS, a source under `#![cfg(target_os = "macos")]`, the parity report) or
a file no scenario step reads runs the smoke flow alone there. Island web code
(`src/`, `gpui/islands/`) takes the whole scenario: it renders in WebView2 on
Windows. Every tag and full run takes the whole
scenario. `scripts/windows-e2e-tier.mjs` decides, and the `changes` job's
summary says which and why; `node scripts/ci-tier.mjs` prints it for your
branch as `windowsE2e`.

Everything runs for a release tag, a dispatch on main, `gh workflow run ci.yml --ref <branch> -f
full=true`, or a dispatch whose head commit has a `CI: full` trailer. A dispatch's `-f base=<ref>` compares with another ref, such as the
branch below yours in a stack. `-f platform=windows` (or `linux`, `macos`)
runs that platform's job alone, in full: the Rust job for `ci.yml`, the GPUI
job for `gpui.yml`, nothing else, for a port's pull request that needs a real
Windows or Linux run. Every merge into main saves the compile caches the next
pull request reads (below).

The e2e scenario runs on a release tag, which runs the whole scenario on each
platform, and on a dispatch of `gpui.yml`, which runs the whole scenario unless
its `only` input names modules. `-f platform=` runs one platform alone. The
pre-release e2e on main runs on the Mac mini, and the nightly run covers main
every night.

The macOS and Windows GPUI jobs compile through sccache on GitHub's Actions
cache, keyed by content. Only a run on main writes it; pull requests and tags
read it, and a branch dispatch saves nothing. The repository's Actions cache
is limited to 10 GB, shared with the Tauri release, Vitest and MiKTeX caches:
read `gh api repos/{owner}/{repo}/actions/cache/usage` after a change to a
cache's key. When it no longer fits, say so; the choice of paying for GitHub
Team's larger cache is the maintainer's.

None of these checks is required for a merge: a red one shows on the pull
request and does not stop it, and the pre-release run on main catches what
slips through. A job skipped by the tier shows as skipped.

The GPUI e2e jobs fail only on a step that passes on main. The steps main
fails on the hosted runners are in `scripts/gpui-e2e-known-failures.json`, each
with its platforms and the failure seen on main. Its owner is one of two:
`"pre-release"`, the one batch owner, for a step that fails for a test or
environment reason (a timing wait, a clipboard read, a module that stops
behind an earlier step, a flake) rather than a product bug; or the task that
owns the fix, one per product bug and cause, never a per-platform umbrella
issue. The nightly issue lists any known failure with no owner (neither a
task nor the batch) and every new failure as owner-less. The job lists them
apart (`scripts/gpui-e2e-verdict.mjs`) and notes a listed step that passed.
Add a step there only with the main run that shows it failing, and take it
off once it passes on main.

A new e2e module or step covers behavior only the running app shows: no light/dark duplicates of a step, no pixel-only checks (sizes, offsets, colors that a unit or snapshot test sees), and no timing checks (hover delays, animation lengths, "within N seconds"; the perf bench owns those). A step without a pause that a condition could replace waits on the condition. A step that fails on main gets an owner in the known-failures file the same day: the pre-release batch when its failure is a test or environment one, or a task of its own when it is a product bug. Features that share one preparation (one panel, one dialog family, one kind of drop) are one module: add a new check to the module that owns that surface, with a new file inside its folder, not a new top-level module.

Any other step that fails has its module run once more on a fresh fixture,
and a step that passes there is a flaky warning. A module that stopped part
way records `the <module> module runs to its end`, failed, and never that step
passed; it is a flaky warning when the rerun runs the module to its end, and
the rerun alone judges the steps the stop kept from running. A listed stop
counts as a known failure that passed, to take off the list, when a run that
finished recorded the module's steps and no stop for it. Entries with
`"tier": "flaky"` in the same file are steps that pass on main more often than
not and fail the hosted runners now and then for reasons outside the change
(a clipboard read, the question dialog over Settings, Replace in project on
Windows). They are rerun the same way; one that fails both times is a
warning on a branch, listed in the job's summary, and fails the job on main
and tags (`--strict-flaky`), so a real regression still turns main red with the commit
that caused it. Add a flaky-tier entry only with runs that show the step both
failing and passing on the same code.

A pull request merges with no local check: only the fast GitHub jobs above run on it, and nothing runs locally.
Before each release, everything runs once on main: lint, typecheck, the unit tests, the full release build and the whole e2e, which runs on the Mac mini.
A failure is fixed on main then.
Before that release run, one task takes the pre-release batch: every
known-failures entry whose owner is `"pre-release"`. It fixes each cause it
can, and a step it cannot fix stays listed until the whole e2e on main passes
it. A batch entry that passes on main comes off the list.
A task that fixes an e2e scenario still runs the scenarios it fixes, on the Mac mini.

To run the pre-release gate on a Mac, in a checkout of main:

```bash
pnpm ci:local          # every stage, windowed e2e included: --plan, --base REF, --full
pnpm ci:local --headless   # everything but the windowed stages: no stage opens a window
pnpm ci:local --windowed   # after --headless passed, same Mac and checkout: only the stages that open windows
```

A Mac someone sits at (the captain's MacBook) carries a no-windows switch, set once per machine:

```bash
pnpm dev:no-windows on      # off, status; a file in ~/.config/lattice-dev, shared by every worktree
```

While it is on, `pnpm ci:local` runs as `--headless` and says why, and `gpui/script/e2e`, `gpui-main-baseline`, `gpui-e2e-light`, `gpui-nightly`, `perf-bench`, `shoot` and `present-bar-e2e` exit at once with a pointer to the Mac mini.
Windowed work goes there; builds, unit tests and lint still run on the MacBook.

Before it launches the app, `gpui/script/e2e` also checks which process holds the Mac's front (`lsappinfo front`). A system dialog there (SecurityAgent's keychain prompt, `scripts/lib/front-dialog.mjs`) stops it at once, naming the process, its pid and when it started, since every windowed step would fail on the dialog: dismiss it, and launch browsers with `--use-mock-keychain --password-store=basic` so none raises one. `LATTICE_E2E_FRONT_CHECK=0` skips the check.

It prints which CI jobs your change needs and runs only the local stages
that stand for them, chosen from the diff against the merge base
(`scripts/ci-local-select.mjs` holds the rules, shared with CI):

| The branch changes | `ci:local` runs |
| --- | --- |
| documentation only | nothing, except the documentation link check (`scripts/check-doc-links.mjs`) whenever a Markdown file changed |
| `src-tauri/` or web code only | the gate (lint, knip, tsc, i18n, notices, the related Vitest tests); rustfmt, clippy `-D warnings` and `cargo test` for the Tauri crates; the bundle budgets when the bundle's inputs changed, and the WebKit benchmark only when the benchmark itself changed (`touchesWebkitBench`: `scripts/perf-bench/`, `scripts/perf-bench.mjs`, `tools/perf-bench/`, `tools/mock-backend/` and the files the bench imports, not a dependency bump). No GPUI stage. |
| `gpui/` only | GPUI fmt, release build and unit tests, clippy for the Windows target, and the e2e below. No WebKit benchmark. |
| a release path (`RELEASE_PATHS`: release workflows, `src-tauri/tauri*.conf.json`, `Info.plist`, `Entitlements.plist`, the icons, either app's updater, `fetch-pdfium`, the bundle, packaging, signing and release scripts) | everything but the WebKit benchmark, as `--full` does, and a trailer that records it (`rust gpui e2e=full`) |
| only text since a gated commit (below) | the docs-only profile: the build and the tests that read those files, no e2e and no WebKit benchmark, and a `docs from=<gate>` trailer |

The Windows lint is `cargo xwin clippy --target x86_64-pc-windows-msvc
--workspace --all-targets --locked -- -D warnings` through
`scripts/windows-clippy.mjs`, in the dev profile here where gpui.yml's Windows
job adds `--release` to share its build's artifacts, so a
`cfg(not(target_os = "macos"))` finding — an unused import, dead code, an item
after a test module — fails here in minutes instead of on an hour-long
dispatch (lattice#1445, #1447). It needs `cargo-xwin` (`cargo install
cargo-xwin`, whose MSVC CRT lands in `~/Library/Caches/cargo-xwin` on a Mac on
first use) and
skips with that reason when the command is absent. The Mac has neither
`llvm-rc` nor `llvm-ar`, so the stage writes two stand-ins onto `PATH` for the
run: `llvm-rc` writes an empty `.res` for embed-resource's invocation, which a
check never links, and `llvm-ar` archives with `libtool -static` for the `crs
OUT OBJS…` cc-rs calls. Warm it takes about 2.5 minutes for the whole
workspace.
The build tree is shared by every checkout on the machine, like the GPUI build's: `scripts/windows-clippy.mjs` mirrors the checkout into `windows/lattice` under the shared build root (`LATTICE_GPUI_BUILD_DIR`, on the Mac mini the external disk) and runs cargo-xwin there, so a branch switch or another task's run only recompiles what changed and no checkout grows a `windows-target` of its own (16 task roots on the Mac mini held 1.4–5.1 GB each).
It has a lock of its own (`/tmp/lattice-windows-clippy.lock`), apart from the GPUI build lock, so a Windows check runs beside a GPUI release build; both together need the memory of both (below).
`LATTICE_WINDOWS_TARGET_DIR` and a `windows-target` under `LATTICE_BUILD_ROOT` are gone; delete the old ones.

The GPUI e2e is the smoke flow (open, build, SyncTeX both ways, edits and ⌘S,
autosave, a second window, the quit that saves) plus the modules the diff
picks, through the one table from crates and paths to modules, `E2E_TABLE`
in `scripts/ci-local-select.mjs`. A module's own scenario file picks that
module. `scripts/ci-local.mjs` itself takes the smoke flow alone on macOS
(`MACOS_SMOKE`); the selector, `scripts/ci-local-select.mjs`, still takes the
whole e2e, so a narrowed table never judges its own edit. What every window is built from runs the whole scenario even where a
module's `covers` names it: the scenario harness, `gpui/patches/`, the
manifests, each crate's `main.rs`/`lib.rs` and the app's `app.rs`,
the vendored crates under `gpui/compat/` (gpui-fast, which draws every
window, gpui-pre and libsqlite3-sys), lattice-ui, lattice-i18n's code,
lattice-core (but not its unit tests), and lattice-gpui's root view and native input (`shell.rs` and
every file under `shell/` that no module's `covers` names, `native.rs` and
`native/`, the private pasteboard among them). The exception is
`shell/actions.rs`, the command bindings, which `ci:local` reads hunk by
hunk (`scripts/gpui-actions-e2e.mjs`): a changed binding runs the modules that
name its action, press its key or cover the method it calls, a change to
`command_context` runs `palette`, `shell_lifecycle` and the modules that read
it or cover a shell file building commands from it, a handler in the file runs
what its bindings pick and the modules that call it, an import or a binding
added whole that no step reaches runs the smoke flow, and anything else in the
file runs the whole scenario. Any other file picks the modules whose `covers` name it, else
the table's row for it, else the modules that exercise its directory
(`dirModules`: those covering something under `x/` for `x.rs`, else under
the nearest directory above it, short of the crate's `src/`, else the module
named for the file or a directory of it), and only a file none of that
reaches (a top-level file of lattice-gpui's `src/`, the terminal) runs the
whole scenario. A module covering a sibling file is weak evidence for a hub
file, so hubs get a FULL row or an explicit one (project find and replace
run `documents` and `find_in_file`). The string catalogs (lattice-i18n's
`locales/`, `src/locales/`) run the smoke flow: their build and unit tests
check them, and the strings as shown are left to the nightly full gate,
except that lattice-i18n's also run `settings` and `find_in_file`, which
read zh-CN strings. Only the whole scenario records this Mac's main baseline for the
merge base, in a scratch worktree, when the machine has none (one more build
and e2e, about 20 minutes, per merge base; it builds main outside the in-app
lock and takes the lock only for each of the e2e's six chunks, as the nightly
does), and only when it needs it: the
e2e runs first, judged against the newest baseline this Mac has for an
ancestor of the merge base at most 30 commits back (less the steps the known
list dropped since), and `gpui-main` records the merge base's own only when
a step outside that one fails, then judges those failures and every step only
the older one excused again against it (`gpui-e2e-verdict.mjs --rejudge`); a
pass there clears the e2e's failure. A Mac with no such baseline records it
first. A module run uses
the baseline when it is already there and otherwise judges against the known
failures alone. Either way a step that fails is rerun once with its module on
a fresh fixture. Add a row to the table when a crate or path has a clear
owner in the scenario.

A change to what picks the jobs (`CI_CONTROL` in `scripts/ci-tier.mjs`: `ci-tier.mjs`, `ci-local.mjs`, `ci-local-select.mjs`, `gpui-e2e-modules.mjs`, `windows-e2e-tier.mjs`, `linux-gpui-e2e-tier.mjs`) runs those scripts' unit tests and the lint and build job when nothing but them, their tests and documentation changed: a wrong pick is what can go wrong there, and those tests check it, while the apps' jobs would only run main's code again. With any other file in the diff, a GPUI input among them, it runs every job, so a selector change is never judged by its own picks.

An edit to `scripts/gpui-e2e-known-failures.json` that only removes entries or only changes other platforms' entries, so macOS excuses the same steps in the same tiers or fewer (`knownFailuresInert` in `scripts/ci-tier.mjs`), runs `scripts/gpui-e2e-verdict.test.mjs` (and any test that names the file) alone: no GPUI build and no e2e, on macOS or, in a dispatch for every platform, on Windows and Linux; a dispatch with `platform` set runs that platform's job as usual. Removing an entry only makes the verdict stricter, and main's nightly runs it. Any edit that excuses a new step on macOS, or moves one to another tier, runs the GPUI job as before.

A file whose change is only comments and the spacing between tokens (`commentOnlyEdit` in `scripts/ci-local-select.mjs`) picks no e2e module and no WebKit benchmark; the build, lint and its near Vitest tests still check it, since some tests read sources as text (`?raw`, `?inline`). It compares the file's code stream before and after (`scripts/lib/token-stream.mjs`): the TypeScript parser's tokens for JavaScript and TypeScript, with the line breaks automatic semicolons read, and a small lexer for Rust and CSS. Text inside strings, templates, raw strings and JSX is kept as written, so a comment-looking line or a run of spaces there is code. A change to a directive comment (`@ts-expect-error`, `eslint-…`, `@vitest-environment`, `SAFETY:` and the like), a new file, any other language and any diff of more than 200 files count as code too. When every GPUI file of a diff changed only that way, the GPUI job runs its build and unit tests without an e2e; the nightly runs the whole scenario.

Rust and GPUI build and unit-test stages wait while a perf measurement or a
hand test holds `/tmp/lattice-inapp-test.lock` (`$INAPP_LOCK_FILE` when set),
but not while another run's GPUI e2e holds it (a live holder whose record
says `--kind e2e`): a waiting gate builds meanwhile and queues for the lock
only for its own windowed stages (the e2e, its main baseline and the WebKit
benchmark). Those builds run as `scripts/inapp-lock build`, and a quiet
holder (anything not `--kind e2e`) that takes the lock after that e2e waits
for them to end before its command starts, so a measurement never runs
beside a build. Up to two GPUI e2e hold the lock at once; a quiet holder waits for both. Run `gpui/script/e2e`, `node scripts/gpui-e2e-light.mjs` and `pnpm signoff` only under `scripts/inapp-lock --kind e2e -- ...`, never bare. Two e2e at once must come from two checkouts, since each rebuilds its checkout's `gpui/islands/dist` first. The main baseline builds main while it holds the lock, so a
gate's build beside it can stretch its hold. The literature
Worker, the Open Slide runtime, the research environment, the Chromium
benchmark, Linux and Windows run in CI only.

When it passes on a clean tree and the change needed a macOS job, it prints
"local macOS gate passed at <sha>" and a trailer naming the commit's tree and
the stages that ran, such as `CI-local: macos 1a2b3c4d5e6f gpui e2e=smoke+pdf+pdf_notes`
or `CI-local: macos 1a2b3c4d5e6f rust gpui e2e=full`. The trailer is the
record that the gate passed on that tree. On a dispatched head
commit whose tree it names, CI skips each macOS job (Rust, GPUI, the WebKit
benchmark) whose needs those stages cover for the diff; a job they do not
cover, such as GPUI after a change that needs a module the trailer's e2e did
not run, still runs on GitHub, and its `changes` summary says why. A trailer
with only a tree, from before the stages were recorded, still stands for every
macOS job.

The WebKit benchmark measures the classic app in WKWebView, and classic
macOS is frozen (no Mac user runs it since 0.20.0), so neither `ci:local`
nor a branch's CI runs it unless the change touches its tooling; it then
appears in the trailer as `webkit`. A tag and a full dispatch still run it
on GitHub.

For a release path only the full gate's trailer
(`rust gpui e2e=full`, which `ci:local` prints for such a diff) stands
for the macOS jobs; a tree-only or partial trailer does not, and those jobs run
on GitHub. A release is still built and checked for real on GitHub when its
tag is pushed: a tag runs every job and ignores any trailer, and
`release.yml` and `gpui-package.yml` take no trailer at all.
`pnpm ci:local --full` runs every stage and the whole e2e, except the WebKit benchmark unless the diff changes it.

**Docs-only commits on a gated branch.** When everything since the newest
commit on HEAD's first-parent line whose trailer names its own tree and
records its stages (the gate) is text, `ci:local` runs the docs-only
profile instead of the stages the diff picks. Text is `TEXT_ONLY` in
`scripts/ci-local-select.mjs` and nothing else: `docs/` (the user guide is
`docs/guide/`), `gpui/docs/`, top-level Markdown but
`THIRD_PARTY_NOTICES.md`, the release notes (`.github/release-notes/*.md`,
`src/release-notes/*.json`) and the i18n catalogs (`src/locales/<lang>/*.json` and `*.po`,
`gpui/crates/lattice-i18n/locales/<lang>/*.po`). The profile runs the
headless stages those files alone pick (the tests that read them and the
gate's checks; the GPUI build and unit tests for a GPUI catalog) and
`pnpm build`, never the e2e or the WebKit benchmark, and prints
`CI-local: macos <tree> docs from=<gate sha>`, under `--headless` too since
nothing in it opens a window. A catalog is compiled into both apps, so its
build and unit tests run but its e2e does not: a catalog entry that breaks
only at run time shows up in the nightly full gate below. On that trailer CI takes the
gate's own trailer for the rest of the branch, so a release-path branch
keeps its skip only when the gate recorded the full gate, provided the gate
is an ancestor of HEAD and every file since it is text
(`resolveCover`). It fails closed: one file since the gate that is not text,
a gate that is not an ancestor, a gate whose trailer is not for its own
tree, or a gate that was itself a docs-only pass, and `ci:local` runs the
stages the diff picks while CI ignores the trailer and runs the macOS jobs.
Say in the PR body which tree the full gate passed on.

After merging main into a gated branch, `ci:local` re-certifies the merge
with a quick pass when HEAD is the gated commit plus clean merges of main and
nothing else, and main changed none of the files the branch changes
(`mainMergeRegate`: the merge's tree must be exactly what `git merge-tree`
makes of the gate and main, so a hand edit in the merge disqualifies it). It
runs the headless stages only (the gate, the Rust and GPUI builds and unit
tests; about 10 minutes) and prints the gate's stages again with
`regate=<gate sha>`. Otherwise it says why not and runs the stages the diff
picks. `--full` never takes the quick pass.

The GPUI e2e, its main baseline and the WebKit benchmark open windows. The
whole `pnpm ci:local` runs them after the build and the unit tests, holding its
reservation in the machine's queue for the entire time, including the wait for the
in-app lock. As an agent, run it as two commands instead:

```bash
pnpm ci:local --headless   # the gate, builds and unit tests; no window; no trailer
pnpm ci:local --windowed   # only the stages that open windows; prints the trailer
```

When every `--headless` stage passes on a commit whose working tree was clean
before and after the stages, it records that tree
(`scripts/lib/ci-local-headless.mjs`: one file per tree in the machine's GPUI
build directory, with the digest of the `gpui/target/release/lattice-gpui` it
copied back). `--windowed` builds no GPUI binary and records no main baseline: it
runs the e2e on that binary (`script/e2e` still builds the island pages with
vite, and the WebKit benchmark its bench page). It refuses, with the reason, when
the tree has no headless record, the working tree has uncommitted changes, the
binary is missing or another build replaced it, the record was made for a
different trailer (a different `--full` or `--base` that picks other stages), or
it needs a main baseline this Mac lacks (the whole-scenario e2e with no ancestor
baseline within 30 commits, or an e2e that fails beyond an older baseline while
the merge base's own is missing); the whole `pnpm ci:local` records one.
It also stops with "nothing to run" when no stage that opens a
window is left for the change; `--headless` then prints the trailer itself.
Record and binary live where they were made, so run both steps in the same
checkout on the same commit, or hand the pass to another Mac as below. After both pass, `--windowed` prints the same
`CI-local:` trailer a single `pnpm ci:local` prints. Any edit makes a new tree,
so run `--headless` again.

Queue the two commands separately with whatever scheduler hands out processors
and memory on your machine. `--headless` is the heavy one: the build and the unit
tests, as before. `--windowed` is light: one measured run peaked at about 3 cores and
1,300 MiB (1,243 MiB), and it
takes the in-app lock and opens windows, so run it on a Mac where that is
allowed: with the no-windows switch on, `--windowed` refuses before any stage and a
whole `pnpm ci:local` runs as `--headless`. On such a Mac its messages send you to the Mac mini for the windowed stages and the trailer: run `pnpm ci:local` there, or `--headless` and then `--windowed` in one checkout on that Mac, or hand the `--headless` pass over as below. `pnpm ci:local` with neither option still runs every stage in one
command, unchanged.

#### Two computers: the background step on the MacBook, the windowed step on the Mac mini

A Mac with the no-windows switch on (the MacBook) can still build and test; only the Mac mini opens windows. A passing `--headless` there leaves a handover folder under the build root, `<LATTICE_BUILD_ROOT>/handover/<tree>` (`.tmp/handover/<tree>` in the checkout when no root is set), beside the record it keeps for itself (only the newest tree's folder is kept):

| File | Holds |
| --- | --- |
| `record.json` | the commit's full tree and head, the `CI-local:` trailer, each stage and whether it passed or was skipped, the SHA-256 of the three binaries, `rustc -V` and the target triple |
| `bin/lattice-gpui`, `bin/lattice-typst`, `bin/lattice-mcp-bridge` | the release binaries built with `offscreen-shots`, the three the e2e runs from beside the app (the bridge in its `mcp_projects` module) |

The two-computer flow:

```bash
# MacBook, in the branch's checkout, commit made, working tree clean
pnpm ci:local --headless
# prints "handover folder for another Mac: <folder>"; copy it to the Mac mini
# (rsync, scp or a shared volume), at any path

# Mac mini, in a checkout of the same commit (git fetch, git checkout <sha>)
pnpm ci:local --windowed --from <folder>
```

`--from` accepts the folder only when all of these hold, and refuses with the failing one named, before it installs or opens anything: the folder's tree is `HEAD`'s tree; the working tree is clean; its trailer is the one this run would print (the same `--full` and `--base`); `rustc -V` and the target triple match this Mac's; and the digests of the three binaries match the record. It then copies the three binaries into this checkout's `gpui/target/release/`, checking each copy's digest again, writes the record into this Mac's own `ci-local-headless` folder, runs `pnpm install --frozen-lockfile` and `gpui/script/fetch-pdfium` (a no-op when PDFium is already there), points `PDFIUM_LIBRARY_PATH` at this checkout's `gpui/vendor/pdfium/<platform>/lib` and `LATTICE_GPUI_ISLANDS_DIR` at its `gpui/islands/dist`, and runs only the windowed stages. A binary built on the other Mac records the build tree's path for PDFium, which does not exist here, and so the variables are needed. The main baseline is this Mac's own: `--windowed` records none, so a whole-scenario e2e needs one this Mac already has. The trailer it prints is the one a whole `pnpm ci:local` on the Mac mini prints. `pnpm ci:local --windowed --from <folder> --plan` runs only the acceptance check.

To run GPUI's e2e modules on a GitHub runner, dispatch the macOS job alone:

```bash
gh workflow run gpui.yml --ref <branch> -f platform=macos -f only=<modules, comma-separated>
```

`only` runs the smoke flow and those modules (as `script/e2e --only` takes them) and skips the unit tests and the parity report.
A dispatch does not replace the last windowed check, which is the pre-release run on main on the Mac mini.

### The nightly full gate on main

Branch gates run the smoke flow and the modules their diff picks, and only
the tests within two imports of their change, so the whole scenario and the
whole Vitest suite (last, headless, outside the lock; a failed test file is a
failure of the night) run on main once a night instead:
`.github/workflows/nightly-e2e.yml`, at 18:37 UTC (02:37 in Taipei), on the
Mac mini through runner-up's `lattice-mac` pool
([`release-process.md`](release-process.md)). It runs the e2e as six chunks
of modules (`gpui-main-baseline.mjs --chunks`; the first with the smoke flow, the rest with `--smoke open`, which only opens and builds the project), each
under the in-app lock and letting it go in between, so a queued gate or lab
run waits for one chunk (a few minutes), not the whole scenario. The chunks
share 220 minutes, lock waits included (the step's 590 less the gate, the
build, the rerun's 30-minute lock wait and run, the idle guard's lock wait
and runs, about an hour, the typing guard's lock wait and run, 35 minutes,
and the whole Vitest suite's 90 minutes), and each waits for the lock only as
long as that leaves 25 minutes for its run; a chunk that gave up on the lock,
ran out of that time or wrote no result fails the night (a chunk's files from
an earlier run of the same commit are removed first). `scripts/gpui-nightly.mjs
run` records main with `scripts/gpui-main-baseline.mjs` (the gate, the
release build and the whole e2e, which also leaves the Mac's main baseline
for that commit), judges the e2e as gpui.yml judges main (the known failures
apart, the flaky tier counted, one rerun of a new failure's module, and
the save on quit checked whatever the steps did) and
writes `nightly@<sha>.json` beside the baseline. `report` keeps one issue
labelled `nightly-e2e` in step: opened on the first failure, rewritten every
night they persist with a comment for each new one, closed on the first
green night. A run that wrote no record of its own (the lock never came
free, the disk was under its floor, a crash) counts as a failure. A nightly failure is fixed the next day; a
step that fails there and is pre-existing joins
`scripts/gpui-e2e-known-failures.json` as below. `gh workflow run
nightly-e2e.yml` runs it by hand. GitHub delays scheduled runs and sometimes
drops them, so backup crons fire at 19:47 and 21:17 UTC. A night that ends
green ran its whole scenario once: the `due` job (`scripts/nightly-due.mjs`)
lets a run go only when no run of the workflow since 18:00 UTC that night ran
its e2e job to success, and once one has, no later run of the night starts a
second full e2e. A run that skipped its e2e, was cancelled or failed proves
nothing about the night, so the night's later runs retry it, one full
scenario per cron. A skipped run says so in its own summary and in a warning
annotation on it (a job's name cannot carry a `needs` expression), so a green
tick never stands for a scenario that did not run. A run by hand takes the
same gate, so a second one the same night skips; `-f force=true` runs it
anyway.

The gate reads the night's jobs, not its runs, because a run can be green
with its e2e job never executed: the gate said no, the run was cancelled, or
a step before the scenario died. Such a run used to end the night, and then
the backups skipped too, so the night was green and nothing had been proven
— on 2026-11-30 four of the workflow's fifteen runs were green with
`e2e=skipped`, and not one of those fifteen ever had an e2e that ran to
success. A cancelled or skipped e2e now leaves the night open for the next
cron, which is what makes the gate's proof stand for the scenario itself.

### A review round's GPUI e2e, and the main baseline

A review round does not run the whole GPUI `e2e` scenario.
`node scripts/gpui-e2e-light.mjs` builds the binary, then runs `gpui/script/e2e --only <modules>`: the scenario's 27-step core smoke flow (open, build, SyncTeX both ways, edits and ⌘S, autosave and outside edits, a second window, the quit that saves), plus only the modules the branch's paths touch (`scripts/gpui-e2e-modules.mjs` reads them, and the source each covers, from the scenario's files; each module registers itself, with what it needs, in its own file, see `gpui/crates/lattice-gpui/src/scenario/e2e/registry.rs`).
When only quarantined steps fail (`scripts/gpui-e2e-quarantine.json`, the few that caused most red runs), it runs once more and keeps only the steps that failed both times.
It then sorts what still fails against the main baseline and exits 1 only for failures that are the branch's own.

The full scenario and the gate run once per merge to main instead:

```bash
node scripts/gpui-main-baseline.mjs --sha origin/main   # in a clean checkout set aside for it
```

It checks the commit out, runs `pnpm gate:changed --base <sha>`, the release build through `scripts/gpui-build.mjs` and the full `e2e` scenario, and writes `known-failures@<sha>.json` (failing gate stages and e2e steps, quarantined ones listed again), `e2e@<sha>.json`, `logs@<sha>/` and `latest.json` into `~/Library/Caches/lattice-gpui-build/main-baseline/` (under `$LATTICE_GPUI_BUILD_DIR` when that is set).
`latest.json` moves only to a commit that descends from the one it names.

Nothing in the app runs it; a machine that hosts lanes keeps it current with an opt-in launchd agent:

```bash
node scripts/gpui-main-baseline-agent.mjs install   # once origin/main has the script; `uninstall` and `status` too
```

It clones a checkout of its own beside the baseline directory (`main-checkout`) and runs a `tick` every 15 minutes.
A tick records `origin/main` only when it has moved past `latest.json` and was not tried already, the last run started two hours ago or more (`--min-hours`), so a burst of merges is one run, and nothing holds the machine-wide build lock.
Its output goes to `agent.log` and its state to `agent-state.json`, both in the baseline directory.
A failure listed there for your merge base with `origin/main` is pre-existing on main: say so, naming the file, rather than re-running main to prove it.

The full local gate, `pnpm check` (stages and CI parity in
[`architecture.md` §6](architecture.md#6-the-gate)), belongs to an official
release; see [`release-process.md`](release-process.md). When you do run it and
it is green locally but red in CI, suspect its freshness cache first:
`mise run --force check` re-runs every stage.

## A failed check

A red CI check that your change cannot reach is probably a known flake: search
the pinned [Known flakes](https://github.com/lattice-writer/lattice/issues/342) issue
for the test's name before you investigate it. When CI fails on `main`,
`flake-rerun.yml` re-runs the failed jobs once; on any branch, a re-run that
passes records what failed the attempt before. `synara-pin` is never recorded:
it checks the published Synara fork, so it rightly passes on a re-run once the
fork branch is pushed. `flake-hunt.yml` records what
fails in its stress passes, which run by hand now. The issue also holds the quarantine policy.
To see how flaky a test is, run its file many times under load with
`node scripts/burn-in.mjs --runs 20 --burn 4 <file> -- -t "<test name>"`. Otherwise:

1. Read the failing CI job's log, or your local log file, from the **first**
   fatal error; a tail-only summary hides it. Keep long output in a file under
   `.tmp/<task>/` and print bounded excerpts (`grep -n -m 20`, `sed -n`).
2. Name the hypothesis that error supports and the evidence that would
   disconfirm it.
3. Re-run only the failing test or command until it passes, then push.

A local `pnpm perf:bench --check` red is not yet a finding: the ceilings were
set on CI runners, and a laptop running other lanes' builds can measure a count
above one on main itself. Run
`pnpm perf:bench --against origin/main --only <scenario>` for an A/B of the
same scenarios on both builds. A gated count that moves by a commit or two, or
not at all, is noise; one your change multiplies is yours. A CI layout or
scenario failure's screenshot is an artifact on the run's page.

A nightly step that fails on the runner but passes when you run the same
modules here is usually a race, not a code difference: the runner shares this
Mac with every other crew gate, so the machine is busy while your interactive
run is not. Reproduce it before changing anything — take the in-app lock and
run the failing module set with the machine loaded (`for i in $(seq 1 6); do
nice -n 20 yes > /dev/null & done`, and kill exactly those PIDs afterwards;
never a pattern kill on a shared machine). If it fails there, the ordering is
real, and the state the e2e records at that step says which clause went. If it
still passes, suspect the assertion before the product: check whether it
asserts an internal identity — which a later, unrelated build may legitimately
change — where the promise was about what the writer sees (lattice#1434).

## Checkpoint / resume

A session can end mid-task (a usage limit, a killed shell). Git history and the
supervisor's inbox survive; your last experiment and next command do not unless
you write them down.

Keep a checkpoint at `.tmp/<task>/resume.md` in your worktree (`.tmp/` is
gitignored). Refresh it at every phase boundary and after every expensive
result, not only when a limit looms. Record:

- task and branch;
- local HEAD and pushed HEAD, with the time you observed them; the PR URL and its
  CI run status;
- changed and untracked files;
- the latest gate or instruction you are working under, and who gave it;
- background jobs you own (pueue IDs, PIDs, served URLs) and whether each is
  still alive;
- exact commands you ran for proof, and their results;
- evidence paths (reports, screenshots, logs);
- the last hypothesis and the evidence that would disconfirm it;
- the next command and the condition that completes it.

Store summaries and paths. Credentials, full transcripts and image payloads stay
out of it.

On resume: re-read the checkpoint, then revalidate it before acting.
`git status` and `git log` against the recorded HEADs; check each recorded job
(`pueue status`, `ps -p <pid>`) and treat a dead server's URL as gone; check the
PR's current CI state on the forge. Then run the next command. A checkpoint is
evidence of where you were, not authority: a stopped server stays stopped unless
your task authorizes restarting it, and a gate it names still applies.

## Read evidence

Reports in this project often embed screenshots as `data:image/...;base64,...`
URIs, and a plain `grep` returns the image bytes with the prose.

1. Make a text copy that swaps image data for a marker while keeping line
   numbers, so citations still match the original:
   `perl -pe 's{data:image/[\w.+-]+;base64,[A-Za-z0-9+/=]+}{[image data]}g' report.md > .tmp/<task>/report.txt`.
   Keep the original report and its image assets.
2. Search the text copy for exact section names and file names.
3. Open the relevant original image with an image-aware tool. For a visual
   matrix, start from a contact sheet; open full-size cells when a finding or an
   unreadable detail calls for it. Reuse an image you already inspected only
   while its content hash is unchanged (`shasum -a 256`).

## Review

Reviewing a change: read [`../CODING_STANDARDS.md`](../CODING_STANDARDS.md) for
transition ownership and performance-evidence judgement.
