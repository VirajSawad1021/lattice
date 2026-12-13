# A/B benchmark: Lattice v0.16.19 against the native Mac build

`scripts/ab-bench.mjs` compares two builds of the app from the outside, the way a person uses them.
A is the classic v0.16.19 release, published on November 17.
B is the native Mac build, from a local bundle or a published `Lattice-native_*` release.
It reads no counters from inside either app, so the same script works on both.

Use it for numbers that cross two releases.

## What it measures

| Metric | How |
| --- | --- |
| Start into the project: first window, and the project open | A 60 fps screen recording of one launch into the fixture project. The time from the launch to the first frame that differs from the screen just before it (the first window), and to the screen it then keeps (the project open, with `main.tex` built and shown). |
| Open Markdown as source | The same recording, from Return in Quick Open (`⌘P`) on `large.md` to the screen settling. |
| Switch Markdown to Visual | The same recording, from Return on the command palette's (`⌘K`) Preview Markdown with `large.md` open. |
| Open a large PDF | The same recording, from Return in Quick Open on `big.pdf`. |
| Compile to PDF | Open `main.tex` with Quick Open, then type a space and press `⌘S` in one script (both apps autosave after 1.2 s, so a later `⌘S` would race a second build), and time to the last write of `main.pdf` (no change for 2 s). |
| Memory, working and idle | Resident memory of the processes the app started (WebContent, the Node sidecar, texlab, latexmk), after the last step and again after the 60 s idle window. A process snapshot taken just before launch excludes everything already running. Counted are the processes that run from the app bundle, the WebKit services launchd runs for the app (read from `launchctl print pid/<app pid>`, which needs no root) and their descendants, so other apps' web views, other tasks' TeX runs and macOS agents in the same account are not. Each sample stores the names and sizes it summed, and leaves `vmmap -summary` and `footprint` of each counted process at the working sample (`memory-<process>-<pid>.txt` beside the step screenshots, or under `regions/` in light mode), which say where a process's memory sits: its binary's pages, malloc, the GPU's buffers, mapped files. |
| Footprint, working | The `footprint` of those same processes at the working sample, added up: what Activity Monitor's Memory column shows. Resident memory also counts the binary's clean pages and pages a process freed that macOS has not taken back yet, so it keeps a process's high-water mark (the native app's parse of `large.md` as source stays in it after the switch to Visual); the footprint does not. A sample with a process `footprint` could not read has no footprint. |
| Idle CPU | CPU time of those processes over 60 s of doing nothing, with the recorder already stopped. |
| Installed size, DMG, update archive | `sizes`: the release assets (or a local folder of `gpui-bundle` output), unpacked. Installed size is on disk, in MiB; the other two are decimal MB. |

Frame times are absolute capture times from ffmpeg's `showinfo` log, taken with `-copyts` from the wall clock, so they share a clock with each step's trigger.
The recording itself is raw grey frames, because Matroska and MP4 cannot hold timestamps that large.
`run` fails when the first frame is not near the wall clock or when the recorder exits early; its ffmpeg log sits beside the recording.
Each step's events are read only inside that step's window.
Millisecond precision is bounded by the frame interval: 16.7 ms at 60 fps, and about 20 ms on the GitHub-hosted runner, whose virtual display delivers about 50 frames a second.
Settled is the step's end state: the first frame from which the screen looks the same as it does when the step's window ends (fewer than 0.2% of pixels differ, less than a caret or a clock digit).
It is not the first pause, because on the runner Return closes the palette, the screen holds still for a second, and only then does the Visual view or the PDF appear.
A reading is left empty when the end state held for less than 0.5 s before the window ended, so a screen still moving at the end never reads as settled; capture may send no frame while the screen is still, so the hold runs to the window's end while the recorder runs.
A reading is also left empty when the screenshot taken as the window ends shows another screen than the recording's last frame: 2% of the compared pixels or more, the first change's threshold, where the same screen captured both ways differs by 1% or less.
In three runs, the recordings of four, two and five native-app sessions in sixteen showed a placeholder page from 0.25 s to the end of `big.pdf`'s window, while each screenshot showed the page, 17% to 18% apart.
Those runs had no screen redraw ([The screen redraw](#the-screen-redraw)), and none of the 32 native sessions of the first run with it ended that way.
Such a reading carries `endScreenDiffers: true` in `results.json`.
The table then counts the reading against the kept sessions (`n=6 of 8`): its median leaves out the sessions without one, and those whose result came later than the window are the slowest.
"First change" means the screen changed, not that the editor is ready, so the settled time is the better stand-in for "ready".
Readings compare only the screen between the menu bar and the Dock: launching an app adds its icon to the Dock and shifts the others, which is not the app's window.

Each session first deletes the app's state under both `app.leo1oel.researchwriter` (the shared bundle identifier) and `app.leo1oel.lattice` (where the native app keeps its settings, runtime copy and caches), and fails if any of it is still there.

## Light mode: run it in your own account

`run --light` needs no second account, no screen recording, no keystrokes and no sudo, so the crew can start it itself.
It measures:

- launch to the first window, timed from the window list, which needs no permission (a window of at least 300 by 200 points, owned by the app's process, on screen);
- working memory with the fixture project open, idle memory 60 s later and the idle CPU over those 60 s.
  Each release opens the project through its own launch binding, which needs no grant: the classic app reads `LATTICE_PROJECT`, the native app takes the project as its first argument (`open -a` reaches neither).
  So the launch row times a launch into the project, and the session stops unless the app's own state or log names the project afterwards.
  `large.md` and `big.pdf` stay with the full mode.

It does not measure cold start to settled, project open, Markdown, the large PDF or compile.
Those need the screen and keystrokes, so they come from the full mode, which runs on a GitHub-hosted runner (below).
There is no `purge`, so the launch time is a warm-cache launch, and the table says so. Each measured launch follows one unmeasured launch and stop of the same app, so the time does not depend on which app ran before it.

Each session deletes the app's state in the account (see below), so use an account whose Lattice data can be lost.
Both apps are launched directly with `HTTPS_PROXY` pointing at a port that refuses connections (and `NO_PROXY` for loopback, which the Node sidecar uses), so the updater cannot reach its feed and v0.16.19 does not update itself into the native app.
The run records each app's version and build at the start and stops if either changes.
A run that finishes with each app on its starting version shows only that no update was installed.
Both apps start from `/` with only what launchd gives an app (`HOME`, `USER`, a minimal `PATH`) plus the proxy, so the driver's own environment and secrets never reach them.
Both releases run signed in to whatever the account holds.
The classic app's sidecar starts the account's agent command-line tools with their sign-ins at launch, and macOS may show Keychain access prompts during an unattended run, so use an account whose owner agrees.
The classic app's memory rows include its Node agent sidecar (about 530 MiB in the first numbers) and any such tools it starts, so its memory depends on which agent tools the account has installed; the native app starts its sidecar only when the agent is used.
v0.16.19 and v0.20.13 have no switch that turns the providers off (the native app gets one in a later release), so the benchmark switches none off in either app.

The machine must be otherwise idle.
Other builds and test suites load the CPU and disk, and each sample stores `loadAverageAtStart` so a loaded session is visible.
Hold other heavy work on that computer for the run's length (about 30 minutes per run), and take the in-app lock from the crew's account for it: `scripts/inapp-lock --thread ab-bench hold 3600`, released afterwards with `scripts/inapp-lock --thread ab-bench release`.

```bash
node scripts/ab-bench.mjs fixture --dir ~/ab-fixture
node scripts/ab-bench.mjs run --light --a-app "<Lattice A.app>" --b-app "<Lattice B.app>" \
  --fixture ~/ab-fixture --out /Volumes/LatticeBuild/ab-bench/run1
node scripts/ab-bench.mjs run --light ... --out /Volumes/LatticeBuild/ab-bench/run2
node scripts/ab-bench.mjs compare run1/results.json run2/results.json
node scripts/ab-bench.mjs table run1/results.json sizes.json
```

Unpack the two releases first (`sizes` downloads and unpacks them) and clear quarantine: `xattr -dr com.apple.quarantine <app>`.
The window helper is compiled with `swiftc` into a temporary folder.
The run holds the display awake with `caffeinate` and stops the run, after stopping the app, when no window appears within 20 s, when the project did not open, or when a process of the app is still running 30 s after it was stopped.

## Full mode: on a GitHub-hosted macOS runner

The full mode records the screen and types into the apps, so it runs only on a GitHub-hosted macOS runner, where nothing has to ask a person, and `run` refuses to start anywhere else.
The runner image grants `bash` and `osascript` Screen Recording, Accessibility and Automation of System Events.
Its passwordless `sudo` lets `purge` empty the disk cache before each session, so every launch is a cold start.
Each job is a fresh virtual machine, so no one's data is at stake.

`.github/workflows/ab-bench.yml` runs it by hand (`workflow_dispatch`), on two machines at once.
Each machine:

1. installs ffmpeg, TexLab and a small TeX Live, and links TeX Live's `bin` folder to `/Library/TeX/texbin`, where both apps look for MacTeX (they start with launchd's `PATH`, and an app that finds no TeX covers its window with an install prompt);
2. builds the fixture;
3. downloads and unpacks both releases with `sizes`, or takes B from the `lattice-gpui-macos-aarch64-main` artifact of a `gpui-package.yml` or `release.yml` run (`b_run`), which is how a build that is not released yet gets measured;
4. runs `run` with one warm-up round and 8 kept rounds;
5. uploads `results.json`, `sizes.json`, a screenshot of every step and the recorder's logs as `ab-bench-machine-1` or `ab-bench-machine-2`.

A last job writes both machines' tables to the run's summary and runs `compare` on their results.
Medians more than 10% apart between the two machines leave a warning on the run, because hosted machines of one label differ in speed (see below); a run that cannot be compared, such as one where only one machine gave some reading, fails.
A run takes about 80 minutes: each machine measures for 75 to 80, then a last job compares them in under a minute.
GitHub's macOS arm64 runners are sometimes short: a machine that no runner takes within about 15 minutes ends cancelled, with the annotation "The job was not acquired by Runner of type hosted even after multiple attempts".
`gh run rerun <run ID> --failed` runs that machine again, and the compare job after it.

```bash
gh workflow run ab-bench.yml -f warmup_only=true             # one session of each app, with a screenshot of every step
gh workflow run ab-bench.yml                                 # v0.16.19 against the newest release
gh workflow run ab-bench.yml -f b=v0.20.14                   # against a given release
gh workflow run ab-bench.yml -f b_run=<run ID>               # against the native app a gpui-package (flavor main) run built
```

Start with `warmup_only` after changing the steps: it stops with the names of any step that measured nothing, and its screenshots show what each step did.

### The machine

The runner is a virtual Mac: 3 Apple M1 cores, 7 GiB of memory, virtual graphics and a 1024 × 768 screen (the macos-15 image, as of December 2026).
Its times are slower and noisier than a person's Mac would give.
Both apps run on the same machine one at a time and take turns going first, so the comparison between them is fair, but the absolute numbers are the runner's.
They are not even the same from one hosted machine to the next, though each reports the same model, chip, cores and memory: in one run, one machine took 43% to 73% of the other's time on each timed step.
That machine ran a newer image (macOS 15.8.3), but in a later run the machine on that image was the slower one, and in another both machines ran the same image while one took 47% to 74% of the other's time, so the image does not say which machine is faster.
So quote a time with its machine line, and compare the two apps within one machine's table rather than across machines.
Every result records its machine under `machine` in `results.json` (model, chip, cores, memory, whether it is virtual, and the runner image), and `table` prints it above the numbers, so whoever quotes them can say they come from a 3-core M1 virtual runner.

### The screen redraw

On the runner's virtual Mac, a frame the native app draws on its own, with no key pressed, can stay off the screen until something else on the screen changes.
That is how the app shows a Markdown file's lines once they are wrapped, a PDF page once it is rendered, and the project once it is open.
Before the redraw, those readings split into two groups: under a second (about 5 s for the project open) in some sessions, and 4 s to 21 s in others.
In the last two runs before it, 35 of 94 such readings were slow, and 7 of those 35 settled within 0.3 s after the menu-bar clock turned to a new minute, where chance would put fewer than one.
The other slow ones settled when other changes showed on the screen at the same times into both apps' sessions.
Frames the native app drew right after a key press reached the screen at once, and so did the classic app's.

The native app paces those frames with a display link that it runs only while macOS reports its window as visible.
A diagnostic run with the native app launched with `GPUI_LAB_IGNORE_OCCLUSION`, which paces frames from a `CVDisplayLink` whatever macOS reports (the e2e scenario sets it for the same display), had no slow reading in 32 sessions, but its idle CPU rose from 0.1–0.2% to 1.1–1.2% of a core.
So on the runner the link stops, or macOS reports the window as covered, while nothing on the screen changes; the runs do not say which.
A Mac with a physical display refreshes it whether or not anything on it changes, so this delay belongs to the runner's display; a Mac with no display attached, reached only through Screen Sharing, has not been measured.

So the full mode keeps the screen changing while it records: `scripts/ab-bench/redraw.mjs` puts a 2-point square above the menu bar at the screen's top-left corner, outside the rows the readings compare, and changes its grey every frame.
It starts with the recorder and stops before the idle window, so idle CPU is still measured on a still screen.
It never becomes the active app, so the keys the steps press still reach the app measured.
In the first run with it, against the same native build as the last run before it, no native reading was slow in 32 sessions: `large.md` as source settled in 549–1187 ms, `big.pdf` in 423–731 ms and the project open in 4.4–7.3 s.
`results.json` records `"screenRedraw": true`, `table` notes a full run without it, and `compare` exits 2 for two runs of which only one had it.
`--no-redraw` measures without it, as the runs before it did.

### The steps

Each session starts the app into a fresh copy of the fixture project and then acts the way a person would, with keys both releases bind: `⌘P` for Quick Open, `⌘K` for the command palette, `⌘G` for Go to line and `⌘S` to save and build.

| Step | What happens | Timed from |
| --- | --- | --- |
| `launch` | The app starts into the project through its own launch binding: `LATTICE_PROJECT` for the classic app, the first argument for the native app. Both open `main.tex` and build it. | The launch. The first change is the first window; settled is the project open. |
| `compile` | Quick Open `main.tex`, Go to line 1, then a space and `⌘S` in one script. | `⌘S`, to the last write of `main.pdf`. |
| `markdownSource` | Quick Open `notes.md`, the palette's Edit Markdown, then Quick Open `large.md`. | Return on `large.md`. |
| `markdownVisual` | The palette's Preview Markdown, which shows `large.md` in the visual view. | Return on the command. |
| `bigPdf` | Quick Open `main.tex`, then Quick Open `big.pdf`. | Return on `big.pdf`. |

The launch step waits 40 s: kept launches settled within 16 s on the runner, but the classic app's first launch on a fresh runner was still loading its PDF at 20 s, and the warm-up round stops the run when a step has no reading.

Both apps open a Markdown file in Split (the source beside its preview) until a view is chosen, and every Markdown file shares that choice.
So Edit is chosen on the tutorial's small `notes.md` first, and `large.md` then opens as source alone.
The native app first shows `large.md` with its lines unwrapped and without highlighting, then wraps and highlights them, and settled is that wrapped screen.
With the screen redraw, the wrapped screen came within 1.2 s of Return in every session; without it, it could wait 15 s for another change on the screen, so the step waits 30 s.
For the Visual step the native app then builds its visual editor's page: while Markdown files open in Split or Preview it keeps one built ahead, and choosing Edit lets it go ([Markdown](../gpui/docs/markdown.md)).
The classic app's visual editor runs in the web view it already has.
So on the runner the native Visual reading is 1.8 to 2.1 times the classic one, with or without the screen redraw.
In a diagnostic scenario that chose Preview on `notes.md` and then opened `large.md`, so the native app had a page built ahead, Visual settled in 2.9 s against the classic app's 2.6 s (medians of 8 sessions on one machine).
Compile comes right after the launch: in the classic app, once a Markdown preview has been in front, neither Quick Open nor Go to line puts the keyboard back in `main.tex`'s text, while right after the launch Go to line does.
The native app's `⌘G` does nothing until Quick Open has put the keyboard in an editor, so the step does both.
The PDF comes last because the native app's `⌘P` does nothing while a PDF is in front.
It opens from `main.tex`: opened over `large.md`'s Visual view, `big.pdf` showed no page in the native app within 15 s on the runner, in two runs out of two.
From `main.tex` the native app first shows an empty tab.
With the screen redraw, the page came within 0.8 s in every session.
Without it, in four runs of sixteen sessions, the page came within 1 s in 43 sessions of 64, after 12 s to 25 s in nine, and not within 15 s in one, when the step waited 15 s; the other eleven are the placeholder sessions above.
So the step waits 30 s.
Settled reads whatever the screen ends on, so a step whose result has not arrived when its window ends reads the screen before it; the saved frames show which happened.
Each action is one `osascript` that brings the app to the front through System Events and presses its keys.
A keyed step is timed from the wall clock read just before its last key, so `osascript`'s own start (0.7 s on the runner) is not counted.
Each step leaves a screenshot under `shots/` in the results, and a step with preparation leaves one after each preparing action (`compile-prep1.jpg` and on, the last just before its trigger), so a reading can be checked against what was on screen and a step that went wrong shows where.
A visual step also leaves the recorded frame just before its trigger and the frames its two readings were taken at (`launch-start.png`, `launch-first.png` and `launch-settled.png`, 320 × 200 grey, as the recorder keeps them), so each number can be checked against the frames it compares.
A reading left empty leaves the recording's last frame in the window instead of the settled one (`bigPdf-end.png`), to set beside the screenshot taken as the window ended (`bigPdf.jpg`).

The apps start as in light mode: from `/`, with only what launchd gives an app plus a proxy that refuses connections, so neither updater reaches its feed, and the run stops if either app's version or build changes.
Each session deletes the app's state first, as in light mode.
The run fails a session when an action fails, and stops after the warm-up round, with both apps' screenshots, when a step measured nothing.

The run does one warm-up round and then 8 kept rounds (an even number of at least 7, so each app goes first equally often), and prints the median and the range.
The results record both apps' version and build, and are saved after every session, so a failed run keeps what it measured (`"complete": false`).
Add `--keep-raw` to keep the raw frame files.
`compare` and `table` refuse or flag a results file that is not `"complete": true`.
`compare` exits 3 when two medians differ by more than 10% (idle CPU also passes when the medians differ by at most two ticks of `ps`'s 10 ms CPU time over the 60 s window, 0.033 percentage points, twice the clock's resolution of one tick).
It exits 2 when the two runs cannot be compared: one is not complete, only one kept the screen redrawing, a metric was measured in only one of them, or nothing was measured in both.
In all five full runs of December 2026, medians differed between the runner's two machines: from five to thirteen of the eighteen.
The native app's Markdown source differed in every run without the screen redraw, because its wrapped screen waited for another change on the screen for a time that varied from session to session.
In the diagnostic run whose two machines ran at the same speed, where nothing waited, it agreed (764 and 786 ms).
In the two runs where one machine was much faster, every timed reading and the native app's idle CPU differed, while memory and the classic app's idle CPU still agreed.
Memory agreed in every run.
So the workflow's warning names the readings that did not repeat between the two machines, and the machine lines above the two tables say whether the machines differed; it does not mean the run broke.

## Scenario file

`run --scenario FILE` replaces the default steps with a JSON array shaped like `DEFAULT_STEPS` in `scripts/ab-bench/full.mjs`.
Each step has an `id`, a `kind`, a `trigger` and `waitSeconds`, the window in which its reading is taken.
A `visual` step is read from the recording; a `file` step is timed to the last write of its `watch` file, with no change for `quietSeconds`.
`prepare` is an optional list of `{ "trigger": ..., "waitSeconds": ... }` actions that run before the step, untimed, each followed by its wait.
An action is one of:

- `{ "launch": true }`: the app starts into the project through its launch binding (the first step needs it);
- `{ "keys": [...] }`: chords such as `cmd-p` or `cmd-shift-p`, the keys `return`, `tab`, `space`, `delete` and `escape`, `"type:TEXT"` to type text, and `"pause"` to wait 0.8 s for what the previous key opened;
- a command, as an array, with `{app}`, `{project}` and `{fixture}` filled in;
- `{ "A": action, "B": action }`: a different action in each app, where `null` skips the step in that app.

The table reads the default steps' ids, so a scenario with other ids adds its readings to `results.json` only.

## Where the native app's working memory goes

On the hosted runner, the native app's working-memory reading for v0.20.15 was 560 MiB: 384 MiB in `lattice-gpui`, 88 MiB in texlab, 78 MiB in WebKit's page process and 13 MiB in its network process.
Their footprints added up to 222 MB, because resident memory also counts the binary's clean pages (about 100 MiB of `lattice-gpui`) and pages it freed that macOS had not taken back (about 170 MiB).
Those freed pages are what opening `large.md` as source left: tree-sitter's trees for 2 MB of Markdown, which the switch to Visual frees.
The block tree took about 55 MB and the inline trees, one per paragraph, about 65 MB more.

The `memory-session` scenario reads the footprint and the resident size at each step of a session on a Mac, without the runner: the project open, `large.md` as source, then in Visual, then `big.pdf`, then 20 s idle.
Run it as `lattice-gpui <copy of the fixture> --scenario memory-session --out result.json` with `GPUI_LAB_IGNORE_OCCLUSION=1 GPUI_LAB_ASSUME_KEY=1`, a scratch `HOME` and TeX on the `PATH`, holding `scripts/inapp-lock`.
On a Mac mini with macOS 27, `lattice-gpui` ended that session at 311 MB of footprint (412 MiB resident) while every paragraph went to the inline grammar, and at 238 MB (333 MiB) once only the paragraphs that hold inline markup did.

## Sizes

Measured on 2026-12-09 with `node scripts/ab-bench.mjs sizes --a v0.16.19 --b v0.20.13`, from the published release assets.

| | v0.16.19 | v0.20.13 native |
| --- | --- | --- |
| Installed size (MiB on disk) | 343 | 510 |
| DMG (MB) | 114.1 | 200.2 |
| Update archive (MB) | 116.3 | 176.9 |

The light-mode numbers (launch to first window, memory, idle CPU) are added when two runs agree within 10%.
The screen-based metrics come from the full mode on a GitHub-hosted runner and are not in this table yet.
A build that is not released is measured with `--b-local DIR`, `DIR` being `gpui-bundle` output with its `Lattice-native_*` files.

## Bundle size trials

The native binary is most of what grew since v0.16.19, so the release profile in `gpui/Cargo.toml` was tried at several settings on one code state (the release at commit `7162d99c` plus a profile line).
Each build's `lattice-gpui` replaced the one in the published v0.20.13 app, which was then repackaged the way `scripts/gpui-bundle.mjs` packs it, so the other resources are v0.20.13's and nothing was notarised.

| Release profile | Main binary | Installed (MiB) | DMG (MB) | Update archive (MB) |
| --- | --- | --- | --- | --- |
| Default, no LTO | 221.3 MB | 511.8 | 202.3 | 177.8 |
| Thin LTO | 223.9 MB | 514.4 | 203.4 | 178.8 |
| `opt-level = "s"` | 204.6 MB | 495.9 | 189.9 | 166.1 |
| `opt-level = "s"`, `codegen-units = 1` (not taken) | 183.3 MB | | 184.1 | |
| `opt-level = "z"` | 169.1 MB | 462.1 | 184.3 | 162.0 |
| `s`, `codegen-units = 1`, fat LTO | 142.4 MB | | 174.4 | |

Fat LTO built in 20 min and its last rustc step reached a 27.3 GiB footprint on a 24 GiB Mac, so the 16 GB Macs and the hosted runners may not link it at all.
`codegen-units = 1` alone built in 8.5 min.

Speed was checked with the app's `perf` scenario on the Mac mini (open `long.tex`, 200 wheel events, 82 keys, 10 s idle), run as `lattice-gpui <project> --scenario perf --out result.json` on a project from `scripts/gen-perf-fixture.mjs`.
Rounds were interleaved between builds; medians of 5 rounds (3 to 7 for the earlier ones):

| Median | Default | `s` | `s` + cu1 | `s` + cu1 + fat LTO | `z` |
| --- | --- | --- | --- | --- | --- |
| Key to painted frame, p50 (ms) | 6.6 | 5.8 | 6.4 | 8.0 | 8.6 |
| Key to painted frame, mean (ms) | 6.8 | 6.4 | 7.3 | 10.6 | 9.2 |
| CPU while typing (% of one core) | 11.8 | 10.8 | 11.5 | 15.5 | 15.1 |
| Scroll (fps) | 59.5 | 59.5 | 59.1 | 59.6 | 59.5 |
| Open `long.tex` to second frame (ms) | 80.7 | 67.3 | 65.6 | 74.6 | 82.8 |

Scrolling, opening and idle CPU did not differ.
`z` types about 2 ms slower at the median, and fat LTO's typing figures were worse though inside the spread of the default build's own rounds (5.0 to 12.0 ms against 4.6 to 13.9 ms).
Fat LTO is out mainly because its last rustc step needed 27 GiB; the profile is `s` at the default 16 codegen units (see below).

The Typst helper is not in the app bundle (it is downloaded on first use), but the same profile builds it, and it recompiles the live preview on every keystroke.
`node scripts/typst-helper-bench.mjs <helper> [<helper> ...]` times a one-character recompile of a 120-page document: the helper built at `s` took a median 38 ms (range 26 to 74) against 29 ms (22 to 64) at the default level, over 40 interleaved compiles.
The Typst compiler and PDF-export crates only the helper builds (22 packages, listed in `[profile.release.package.*]` in `gpui/Cargo.toml`) therefore stay at the default level, and the app's size does not change.
The crates the helper shares with the app, such as text shaping, hashing and compression, stay at `s`.
Built from this profile with one codegen unit the helper took a median 21 ms (range 20 to 52), the same as a helper with every package at the default level (21 ms, 20 to 38), against 25 ms (24 to 56) for one with no overrides at all, over 40 interleaved compiles.
The helper built from the kept profile (16 codegen units) took a median 25 ms (range 23 to 44) against 24 ms (22 to 57) for one built with the whole workspace at the default level, and 29 ms (26 to 72) for one with no overrides, over 40 interleaved compiles.

### Codegen units: not taken

One codegen unit saves another 21 MB of binary (183 MB against 205 MB) but makes every rebuild of `lattice-gpui` slower.
Timed with the gate's own `gpui-build` and `gpui-test --no-run` commands under 4 jobs on a MacBook, 16 units against 1 (seconds):

| Step | 16 units | 1 unit |
| --- | --- | --- |
| Clean build | 593.6 | 663.6 |
| Rebuild after a one-line change, build | 91.3 | 249.9 |
| Rebuild after a one-line change, test | 94.8 | 260.3 |

A gate run builds and then tests, so one unit costs about 5.4 minutes more per run.
Shipping the one-unit build only from the packaging workflow was offered; the decision was to keep 16 units everywhere, so the shipped binary is the one the gate and the e2e test.
The `s` and `s` + one-unit columns of the `perf` table above show the speed of each; the one-unit build was the smaller.

## Levers not taken

- `panic = "abort"`: the crash handler and the editor hosts catch panics (`crash.rs`, `text_selection.rs`, `editor_host.rs`, `editor_seam.rs`).
- Dropping wasmtime and cranelift: tree-sitter's `wasm` feature pulls them in through Zed's `language` crate at the pinned commit.
- Dropping Zed's `remote`, `rpc`, `dap`, `context_server` and `prettier`: each is a dependency of Zed's `project` or `editor` crates, which the editor needs. Removing any of them means forking those crates.
- The PDF.js worker (1.2 MB) is what renders PDFs in the Agent's figure tools, so it stays.
- KaTeX's `woff` and `ttf` faces (0.85 MB) are dropped from the islands build; WKWebView reads the `woff2` ones.
