// Light mode of scripts/ab-bench.mjs: one launch into the fixture project in
// the current account, with no screen, keystroke or sudo grant. The first
// window is read from the window list; memory and idle CPU by process.
import { execFileSync, spawnSync } from "node:child_process";
import { cpSync, rmSync, writeFileSync } from "node:fs";
import os from "node:os";
import path from "node:path";
import { cleanState, launchInto, openedTrace, ownedBy, saveRegions, stopApp, totalFootprintMiB, userRows } from "./apps.mjs";
import { cpuPercent, pidSet, totalRssMb } from "./stats.mjs";

const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

/**
 * Window-list helper: prints the epoch seconds at which the process first has an on-screen window of
 * normal size, or "none" at the deadline. Reading the window list needs no Screen Recording grant.
 */
const WINDOW_HELPER = `
import CoreGraphics
import Foundation
let pid = Int32(CommandLine.arguments[1])!
let deadline = Date().timeIntervalSince1970 + Double(CommandLine.arguments[2])!
while Date().timeIntervalSince1970 < deadline {
  let list = CGWindowListCopyWindowInfo([.optionOnScreenOnly], kCGNullWindowID) as? [[String: Any]] ?? []
  for w in list where (w["kCGWindowOwnerPID"] as? Int32) == pid && (w["kCGWindowLayer"] as? Int) == 0 {
    let b = w["kCGWindowBounds"] as? [String: Double] ?? [:]
    if (b["Width"] ?? 0) >= 300 && (b["Height"] ?? 0) >= 200 {
      print(Date().timeIntervalSince1970); exit(0)
    }
  }
  usleep(5000)
}
print("none")
`;

/** Compiles the window helper into `dir` and returns its path. */
export function buildWindowHelper(dir) {
  const helper = path.join(dir, "window-helper");
  const source = path.join(dir, "window-helper.swift");
  writeFileSync(source, WINDOW_HELPER);
  execFileSync("swiftc", ["-O", source, "-o", helper], { encoding: "utf8" });
  return helper;
}

/** Without a screen grant or a second account: the time to the first window from the window list, and memory and CPU by process. */
export async function lightSession(which, app, opts, tag) {
  const user = os.userInfo().username;
  const project = path.join(opts.work, `project-${which}`);
  // The native app's first window came 570-700 ms after a classic session but 300-500 ms after its own, so the pages
  // and libraries the app last touched decide the time. One unmeasured launch and stop of the same app right before
  // the measured one makes every measured launch follow the same app, whatever the schedule put before it.
  cleanState(opts.bundleId);
  rmSync(project, { recursive: true, force: true });
  cpSync(opts.fixture, project, { recursive: true });
  const primeBefore = pidSet(userRows("pid=", user));
  const prime = launchInto(which, app, project);
  spawnSync(opts.windowHelper, [String(prime.pid), "20"], { encoding: "utf8" });
  await sleep(3000);
  await stopApp(app, primeBefore, user);
  const loadAverageAtStart = Number(os.loadavg()[0].toFixed(2));
  cleanState(opts.bundleId);
  rmSync(project, { recursive: true, force: true });
  cpSync(opts.fixture, project, { recursive: true });
  await sleep(3000);
  const before = pidSet(userRows("pid=", user));
  const at = Date.now() / 1000;
  const child = launchInto(which, app, project);
  let sample;
  try {
    sample = await measureLight(which, app, opts, { child, at, before, user, project, loadAverageAtStart, tag });
  } catch (error) {
    // The measurement's own error is the one to report; a process that outlives this stop is not worth hiding it.
    await stopApp(app, before, user).catch(() => {});
    throw error;
  }
  // A leftover process must stop the run, or the next session starts beside it.
  await stopApp(app, before, user);
  return sample;
}

async function measureLight(which, app, opts, { child, at, before, user, project, loadAverageAtStart, tag }) {
  const found = spawnSync(opts.windowHelper, [String(child.pid), "20"], { encoding: "utf8" }).stdout.trim();
  const measured = {};
  measured.launch = found === "none" || found === "" ? null : { firstChangeMs: (Number(found) - at) * 1000, settledMs: null };
  if (measured.launch === null) throw new Error(`${which}: no window of the app appeared within 20 s of its launch; the run stops`);
  await sleep(12_000);
  const openedBy = openedTrace(opts.bundleId, project);
  if (!openedBy) throw new Error(`${which}: the app left no trace of opening ${project}; the run stops`);
  const owned = (value) => ownedBy(app, before, user, value);
  const working = owned("rss");
  const workingMemoryMiB = totalRssMb(working.text);
  const workingFootprintMiB = totalFootprintMiB(saveRegions(path.join(opts.out, "regions", `${tag}-${which}`), working.processes));
  const cpuBefore = owned("time").text;
  await sleep(60_000);
  const cpuAfter = owned("time").text;
  const idle = owned("rss");
  const idleMemoryMiB = totalRssMb(idle.text);
  const names = (list) => list.processes.map((p) => ({ name: p.command, rssKB: Number(p.value) }));
  return { which, loadAverageAtStart, projectOpenedBy: openedBy, measured, workingMemoryMiB, workingFootprintMiB, idleMemoryMiB, idleCpuPercent: cpuPercent(cpuBefore, cpuAfter, 60), counted: { working: names(working), idle: names(idle) } };
}
