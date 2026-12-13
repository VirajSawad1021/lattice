// Full mode of scripts/ab-bench.mjs: one session of one app, screen-recorded,
// driven step by step the way a person would, with memory and idle CPU after.
// It types into whatever window is in front, so it runs only on a GitHub-hosted
// runner (the ab-bench workflow), whose image grants the screen and keystrokes.
import { execFileSync, spawnSync } from "node:child_process";
import { cpSync, mkdirSync, rmSync, statSync, writeFileSync } from "node:fs";
import os from "node:os";
import path from "node:path";
import { cleanState, launchInto, openedTrace, ownedBy, saveRegions, stopApp, totalFootprintMiB, userRows } from "./apps.mjs";
import { readRecording, saveFrame, screenInput, startRecorder, stillFrame, WINDOW_AREA } from "./recording.mjs";
import { startRedraw } from "./redraw.mjs";
import { cpuPercent, pidSet, totalRssMb, visualEvents, visualFrames } from "./stats.mjs";

const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
const sh = (cmd, args, options = {}) => execFileSync(cmd, args, { encoding: "utf8", ...options });

const quickOpen = (name) => ({ keys: ["cmd-p", "pause", `type:${name}`] });
const palette = (command) => ({ keys: ["cmd-k", "pause", `type:${command}`] });
const RETURN = { keys: ["return"] };
// Long enough for the typed name or command to filter the list before Return starts the step.
const TYPED = 1.5;

/**
 * What a person does, one step at a time. Each step's `trigger` is one action,
 * timed from the moment it acts; `prepare` actions run before it, untimed, each
 * followed by its wait. An action is one of:
 * - `{ launch: true }`: the app starts into the project through its own launch binding (launchInto);
 * - `{ keys: [...] }`: keystrokes into the app's window, through System Events (keyScript);
 * - an array: a command, with `{app}`, `{project}` and `{fixture}` filled in;
 * - `{ A: action, B: action }`: a different action for each app (null skips the step for that app).
 * Both releases share the keys used here: ⌘P is Quick Open, ⌘K the command palette, ⌘G Go to line and ⌘S saves and builds.
 */
export const DEFAULT_STEPS = [
  // One launch into the project, read twice: the first change is the cold start's first window, settled is the project open.
  // Kept launches settled within 16 s on the runner, but the classic app's first launch on a fresh runner showed its window
  // after 9.7 s and was still loading the PDF at 20 s, and the warm-up round stops the run when a step has no reading.
  { id: "launch", kind: "visual", trigger: { launch: true }, waitSeconds: 40 },
  {
    // Compile comes right after the launch, with main.tex in front. In the classic app, once a Markdown preview has
    // been in front, neither Quick Open nor Go to line puts the keyboard back in main.tex's text; right after the
    // launch, Go to line does. The native app's ⌘G does nothing until Quick Open has put the keyboard in an editor.
    id: "compile",
    kind: "file",
    watch: "main.pdf",
    prepare: [
      { trigger: quickOpen("main.tex"), waitSeconds: TYPED }, { trigger: RETURN, waitSeconds: 4 },
      { trigger: { keys: ["cmd-g", "pause", "type:1"] }, waitSeconds: 1 }, { trigger: RETURN, waitSeconds: 2 },
    ],
    // One script, so ⌘S lands right after the edit: both apps autosave 1.2 s after a change and build, and a
    // separate later ⌘S would race that second build. The time runs from ⌘S to the last write of main.pdf.
    trigger: { keys: ["type: ", "cmd-s"] },
    waitSeconds: 90,
    quietSeconds: 2,
  },
  {
    // Both apps open a Markdown file in Split (the source beside Visual) until a view is chosen, and every Markdown
    // file shares that choice. Edit is chosen on the tutorial's small notes.md first, so large.md opens as source alone.
    // The native app first shows large.md unwrapped and unhighlighted, then wrapped, and the window must hold that end
    // state for settled to read it: within 1.2 s of Return on the runner with the screen redraw (redraw.mjs), and up to
    // 15 s later without it.
    id: "markdownSource",
    kind: "visual",
    prepare: [
      { trigger: quickOpen("notes.md"), waitSeconds: TYPED }, { trigger: RETURN, waitSeconds: 5 },
      { trigger: palette("Edit Markdown"), waitSeconds: TYPED }, { trigger: RETURN, waitSeconds: 3 },
      { trigger: quickOpen("large.md"), waitSeconds: TYPED },
    ],
    trigger: RETURN,
    waitSeconds: 30,
  },
  // Visual is Preview in both apps' palettes: large.md, open as source, switches to the visual editor. The native app
  // builds the visual editor's page then, because choosing Edit let go of the page it keeps built ahead.
  { id: "markdownVisual", kind: "visual", prepare: [{ trigger: palette("Preview Markdown"), waitSeconds: TYPED }], trigger: RETURN, waitSeconds: 30 },
  {
    // Last, because the native app's ⌘P does nothing while a PDF is in front. It opens from main.tex: opened over large.md's
    // Visual view, big.pdf showed no page in the native app within 15 s on the runner, in two runs out of two, before the
    // screen redraw (redraw.mjs). From main.tex the native app shows an empty tab first, and the window must hold the page
    // for settled to read it: within 0.8 s on the runner with the redraw, and up to 21 s later without it.
    id: "bigPdf", kind: "visual",
    prepare: [{ trigger: quickOpen("main.tex"), waitSeconds: TYPED }, { trigger: RETURN, waitSeconds: 3 }, { trigger: quickOpen("big.pdf"), waitSeconds: TYPED }],
    trigger: RETURN, waitSeconds: 30,
  },
];

const KEY_CODES = { return: 36, tab: 48, space: 49, delete: 51, escape: 53 };
const MODIFIERS = { cmd: "command down", shift: "shift down", alt: "option down", ctrl: "control down" };
const appleText = (text) => `"${text.replace(/\\/g, "\\\\").replace(/"/g, '\\"')}"`;

/** One key as AppleScript: "type:TEXT" types the text, "pause" waits for what the key before opened, else a chord such as cmd-p, cmd-shift-p or return. */
function keyLine(key) {
  // A palette's field takes typing only once it has focus, which in the classic app is a React render after the key.
  if (key === "pause") return "delay 0.8";
  if (key.startsWith("type:")) return `keystroke ${appleText(key.slice(5))}`;
  const parts = key.split("-");
  const name = parts.pop();
  const using = parts.map((modifier) => {
    if (!MODIFIERS[modifier]) throw new Error(`unknown modifier "${modifier}" in key "${key}"`);
    return MODIFIERS[modifier];
  });
  let press;
  if (name in KEY_CODES) press = `key code ${KEY_CODES[name]}`;
  else if (name.length === 1) press = `keystroke ${appleText(name)}`;
  else throw new Error(`unknown key "${name}" in "${key}"`);
  return using.length ? `${press} using {${using.join(", ")}}` : press;
}

/**
 * The lines of one osascript that brings the process `pid` to the front and presses `keys` in turn. It returns the
 * wall-clock time, in epoch seconds, just before its last key: the step starts there, so osascript's own start
 * (a tenth of a second or more) never counts as the app's time.
 */
export function keyScript(pid, keys) {
  if (!Number.isInteger(pid) || keys.length === 0) throw new Error(`keyScript needs a pid and at least one key, got ${pid} and ${JSON.stringify(keys)}`);
  const lines = [
    'use framework "Foundation"',
    "use scripting additions",
    "on wallClock()",
    "return current application's NSDate's |date|()'s timeIntervalSince1970()",
    "end wallClock",
    'tell application "System Events"',
    `set target to first process whose unix id is ${pid}`,
    // Activation is asynchronous: a key pressed at once could still reach the app that was in front.
    "if frontmost of target is false then",
    "set frontmost of target to true",
    "delay 0.5",
    "end if",
  ];
  keys.forEach((key, i) => {
    if (i === keys.length - 1) lines.push("set pressedAt to my wallClock()");
    lines.push(keyLine(key));
  });
  lines.push("end tell", "return pressedAt");
  return lines;
}

/** `action` for app `which`: the action itself, or its `A` or `B` half. */
export function forApp(action, which) {
  if (action && !Array.isArray(action) && ("A" in action || "B" in action)) return action[which] ?? null;
  return action ?? null;
}

const fill = (words, vars) => words.map((word) => word.replace(/\{(\w+)\}/g, (_, key) => vars[key]));

/** Does `action` and returns the epoch seconds at which it acted. A failed action stops the session rather than reading as "not measured". */
function act(action, ctx) {
  if (action.launch) {
    const at = Date.now() / 1000;
    ctx.pid = launchInto(ctx.which, ctx.app, ctx.project).pid;
    return at;
  }
  if (action.keys) {
    if (!ctx.pid) throw new Error("a keys action needs the app launched first, by a { launch: true } step");
    const result = spawnSync("osascript", keyScript(ctx.pid, action.keys).flatMap((line) => ["-e", line]), { encoding: "utf8" });
    if (result.status !== 0) throw new Error(`osascript exited ${result.status ?? result.signal} pressing ${action.keys.join(" ")}: ${(result.stderr ?? "").trim()}`);
    const at = Number(result.stdout.trim());
    if (!Number.isFinite(at)) throw new Error(`osascript returned "${result.stdout.trim()}", not the time of its last key`);
    return at;
  }
  if (Array.isArray(action)) {
    const [program, ...programArgs] = fill(action, { app: ctx.app, project: ctx.project, fixture: ctx.fixture });
    const at = Date.now() / 1000;
    const result = spawnSync(program, programArgs, { encoding: "utf8" });
    if (result.status !== 0) throw new Error(`${program} exited ${result.status ?? result.signal}: ${(result.stderr ?? "").trim()}`);
    return at;
  }
  throw new Error(`unknown action ${JSON.stringify(action)}`);
}

/** From the keystroke to the last write of the file: the build's first write is only the start of TeX's output. */
async function lastWrite(file, before, step) {
  const deadline = Date.now() + step.waitSeconds * 1000;
  while (Date.now() < deadline && statSync(file).mtimeMs === before) await sleep(20);
  if (statSync(file).mtimeMs === before) return null;
  let last = statSync(file).mtimeMs;
  let quietSince = Date.now();
  while (Date.now() < deadline && Date.now() - quietSince < step.quietSeconds * 1000) {
    await sleep(50);
    const now = statSync(file).mtimeMs;
    if (now !== last) { last = now; quietSince = Date.now(); }
  }
  return last;
}

/** A small JPEG of the whole screen, so a person can see what each reading was of and what a prepared step was about to do. */
function shoot(dir, name) {
  const file = path.join(dir, `${name}.jpg`);
  spawnSync("screencapture", ["-x", "-t", "jpg", file]);
  spawnSync("sips", ["-Z", "1280", file], { stdio: "ignore" });
}

/** The end of a visual step's window: shoot's JPEG for a person, and the screen as a frame the size of the recording's, read from a lossless capture so it compares with the recording's last frame. */
function endScreen(dir, name) {
  const png = path.join(dir, `${name}.png`);
  const capture = spawnSync("screencapture", ["-x", "-t", "png", png], { encoding: "utf8" });
  if (capture.status !== 0) throw new Error(`screencapture exited ${capture.status ?? capture.signal}: ${capture.stderr}`);
  const frame = stillFrame(png);
  spawnSync("sips", ["-s", "format", "jpeg", "-Z", "1280", png, "--out", path.join(dir, `${name}.jpg`)], { stdio: "ignore" });
  rmSync(png);
  return frame;
}

/**
 * The steps whose trigger ran for `which` but that measured nothing the table reads: a visual step needs its settled
 * time too, unless the screenshot at its window's end showed a screen the recording did not end on. That step ran;
 * only this session's reading of it is unknown, and the table counts it as missing.
 */
export function unmeasuredSteps(steps, measured, which) {
  return steps.filter((step) => forApp(step.trigger, which)).filter((step) => {
    const value = measured[step.id];
    if (step.kind === "file") return typeof value?.ms !== "number";
    return typeof value?.firstChangeMs !== "number" || (typeof value?.settledMs !== "number" && value?.endScreenDiffers !== true);
  }).map((step) => step.id);
}

export async function session(which, app, opts, steps, tag) {
  const user = os.userInfo().username;
  // One-minute load average before the session's own work: a session that ran beside another build shows here.
  const loadAverageAtStart = Number(os.loadavg()[0].toFixed(2));
  cleanState(opts.bundleId);
  const project = path.join(opts.work, `project-${which}`);
  rmSync(project, { recursive: true, force: true });
  cpSync(opts.fixture, project, { recursive: true });
  if (!opts.noPurge) sh("sudo", ["-n", "purge"]);
  await sleep(3000);
  const stem = path.join(opts.out, "video", `${tag}-${which}`);
  const shots = path.join(opts.out, "shots", `${tag}-${which}`);
  mkdirSync(path.dirname(stem), { recursive: true });
  mkdirSync(shots, { recursive: true });
  const [rawFile, logFile] = [`${stem}.gray`, `${stem}.log`];
  const recorder = startRecorder(screenInput(opts.screenDevice), rawFile, logFile, { writeLog: (buffer) => writeFileSync(logFile, buffer) });
  let redraw = null;
  try {
    if (opts.redrawHelper) redraw = await startRedraw(opts.redrawHelper);
  } catch (error) {
    await recorder.stop().catch(() => {});
    throw error;
  }
  await sleep(1500);
  if (recorder.exitedEarly()) {
    await redraw?.stop().catch(() => {});
    throw new Error(`the screen recorder exited at start; see ${logFile}`);
  }
  // Taken after the recorder starts and before the app launches: what the app runs afterwards is new.
  const before = pidSet(userRows("pid=", user));
  const ctx = { which, app, project, fixture: opts.fixture, pid: null };
  try {
    return await steer({ which, app, opts, steps, user, before, ctx, recorder, redraw, rawFile, logFile, shots, project, loadAverageAtStart });
  } catch (error) {
    // The session's own error is the one to report; a recorder or a process that outlives this stop is not worth hiding it.
    await redraw?.stop().catch(() => {});
    await recorder.stop().catch(() => {});
    await stopApp(app, before, user).catch(() => {});
    throw error;
  }
}

async function steer({ which, app, opts, steps, user, before, ctx, recorder, redraw, rawFile, logFile, shots, project, loadAverageAtStart }) {
  const marks = [];
  const measured = {};
  for (const step of steps) {
    const trigger = forApp(step.trigger, which);
    if (!trigger) { measured[step.id] = null; continue; }
    for (const [i, prep] of (step.prepare ?? []).entries()) {
      const action = forApp(prep.trigger, which);
      if (action) act(action, ctx);
      await sleep(prep.waitSeconds * 1000);
      // Preparation is untimed, so a shot after each action costs no reading; the last is the screen right before the trigger.
      shoot(shots, `${step.id}-prep${i + 1}`);
    }
    const file = step.watch ? path.join(project, step.watch) : null;
    const mtime = file ? statSync(file).mtimeMs : 0;
    const at = act(trigger, ctx);
    if (file) {
      const last = await lastWrite(file, mtime, step);
      measured[step.id] = last === null ? null : { ms: last - at * 1000 };
      shoot(shots, step.id);
    } else {
      await sleep(Math.max(0, (at + step.waitSeconds) * 1000 - Date.now()));
      marks.push({ id: step.id, at, until: at + step.waitSeconds, endFrame: endScreen(shots, step.id) });
    }
  }
  const projectOpenedBy = openedTrace(opts.bundleId, project);
  if (!projectOpenedBy) throw new Error(`${which}: the app left no trace of opening ${project}; the run stops`);
  const owned = (value) => ownedBy(app, before, user, value);
  const working = owned("rss");
  const workingMemoryMiB = totalRssMb(working.text);
  const workingFootprintMiB = totalFootprintMiB(saveRegions(shots, working.processes));
  // Both stopped before the idle window: the recorder's encoding would count as the app's CPU, and the idle reading
  // stays one of a still screen, as in the runs before the redraw.
  await redraw?.stop();
  await recorder.stop();
  const stoppedAt = Date.now() / 1000;
  const cpuBefore = owned("time").text;
  await sleep(60_000);
  const cpuAfter = owned("time").text;
  const idle = owned("rss");
  const idleMemoryMiB = totalRssMb(idle.text);
  await stopApp(app, before, user);
  const { frames, times } = readRecording(rawFile, logFile, { wallClockNow: marks[0]?.at });
  for (const mark of marks) {
    const options = { until: mark.until, recordedUntil: stoppedAt, area: WINDOW_AREA, endFrame: mark.endFrame };
    measured[mark.id] = visualEvents(frames, times, mark.at, options);
    // By index, not by time: the capture sometimes delivers two frames under a millisecond apart. Without a settled
    // reading, the window's last frame (end) is the screen the recording ended on, beside the step's end screenshot.
    const at = visualFrames(frames, times, mark.at, options);
    const end = at.settled === null ? at.last : null;
    for (const [name, index] of Object.entries({ start: at.reference, first: at.first, settled: at.settled, end })) {
      if (index !== null) saveFrame(frames[index], path.join(shots, `${mark.id}-${name}.png`));
    }
  }
  if (!opts.keepRaw) rmSync(rawFile, { force: true });
  const names = (list) => list.processes.map((p) => ({ name: p.command, rssKB: Number(p.value) }));
  return { which, loadAverageAtStart, projectOpenedBy, measured, workingMemoryMiB, workingFootprintMiB, idleMemoryMiB, idleCpuPercent: cpuPercent(cpuBefore, cpuAfter, 60), counted: { working: names(working), idle: names(idle) } };
}
