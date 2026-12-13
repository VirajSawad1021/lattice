// The two apps as processes, for scripts/ab-bench.mjs: what they are, how one
// is launched into the fixture project, which processes are its own, how it is
// stopped, and the account state each session starts without.
import { execFileSync, spawn, spawnSync } from "node:child_process";
import { existsSync, mkdirSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import os from "node:os";
import path from "node:path";
import { appProcesses, webkitServicePids } from "./stats.mjs";

const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
const sh = (cmd, args, options = {}) => execFileSync(cmd, args, { encoding: "utf8", ...options });

export const plistValue = (app, key) => sh("/usr/libexec/PlistBuddy", ["-c", `Print :${key}`, path.join(app, "Contents/Info.plist")]).trim();

export function appInfo(app) {
  return { path: app, version: plistValue(app, "CFBundleShortVersionString"), build: plistValue(app, "CFBundleVersion") };
}

export const userRows = (columns, user) => sh("ps", ["-u", user, "-ww", "-o", columns]);

// What the app runs: pid, a value column and the command line, for appProcesses.
const appRows = (value, user) => userRows(`pid=,ppid=,${value}=,command=`, user);

/** The app's own processes plus the WebKit services launchd runs for them, which `ps` shows only as children of launchd. */
export function ownedBy(app, before, user, value) {
  const rows = appRows(value, user);
  const services = new Set();
  for (const line of rows.split("\n")) {
    const match = line.trim().match(/^(\d+)\s+\d+\s+\S+\s+(.*)$/);
    if (!match || before.has(match[1]) || !match[2].startsWith(`${app}/Contents/MacOS/`)) continue;
    const listing = spawnSync("launchctl", ["print", `pid/${match[1]}`], { encoding: "utf8" }).stdout ?? "";
    for (const pid of webkitServicePids(listing)) services.add(pid);
  }
  return appProcesses(rows, before, app, services);
}

/**
 * Where each counted process's memory sits, beside the resident figure: `vmmap -summary` (resident and dirty memory
 * by kind of region: the binary's pages, malloc, the GPU's buffers, mapped files) and `footprint`, one file per
 * process in `dir`. A process this account may not read (a notarized app's, on a macOS that guards it) is read again
 * through `sudo -n`, which the runner allows; a reading that still fails leaves the tool's error in the file.
 *
 * Returns each process's footprint in KiB, by pid (null where it could not be read): what Activity Monitor's Memory
 * column shows. The resident size also holds pages the process freed that macOS has not taken back yet and the
 * binary's clean pages, so a process that once parsed a large file keeps that high-water mark in it.
 */
export function saveRegions(dir, processes) {
  mkdirSync(dir, { recursive: true });
  const footprints = {};
  for (const { pid, command } of processes) {
    const parts = [];
    for (const [tool, args] of [["vmmap", ["-summary", pid]], ["footprint", ["-p", pid]]]) {
      let run = spawnSync(tool, args, { encoding: "utf8", timeout: 60_000 });
      if (run.status !== 0) run = spawnSync("sudo", ["-n", tool, ...args], { encoding: "utf8", timeout: 60_000 });
      parts.push(`$ ${tool} ${args.join(" ")}\n${run.stdout ?? ""}${run.stderr ?? ""}`);
      if (tool === "footprint") footprints[pid] = run.status === 0 ? footprintKiB(run.stdout ?? "") : null;
    }
    writeFileSync(path.join(dir, `memory-${path.basename(command.split(" ")[0])}-${pid}.txt`), parts.join("\n"));
  }
  return footprints;
}

const FOOTPRINT_UNITS = { B: 1 / 1024, KB: 1, MB: 1024, GB: 1024 * 1024 };

/** The footprint `footprint -p <pid>` reports for its process, in KiB (its units are powers of 1024), or null. */
export function footprintKiB(text) {
  const match = /Footprint:\s+([\d.]+)\s+(B|KB|MB|GB)\b/.exec(text);
  return match ? Number(match[1]) * FOOTPRINT_UNITS[match[2]] : null;
}

/** The counted processes' footprints together, in MiB; null when one of them could not be read. */
export function totalFootprintMiB(footprints) {
  const values = Object.values(footprints);
  return values.length && values.every((v) => typeof v === "number") ? values.reduce((a, b) => a + b, 0) / 1024 : null;
}

// The native app keeps its state under its own identifier, beside the classic one.
const STATE_PREFIXES = (bundleId) => [bundleId, "app.leo1oel.lattice"];

export function cleanState(bundleId) {
  const lib = path.join(os.homedir(), "Library");
  const leftovers = [];
  // Through cfprefsd, which caches preferences: deleting only the plist file would let it write the old values back.
  for (const domain of STATE_PREFIXES(bundleId)) spawnSync("defaults", ["delete", domain]);
  for (const sub of ["Application Support", "Caches", "WebKit", "HTTPStorages", "Saved Application State", "Logs", "Preferences"]) {
    const dir = path.join(lib, sub);
    for (const entry of existsSync(dir) ? readdirSync(dir) : []) {
      // Exact names: other builds keep their own folders beside these (such as app.leo1oel.researchwriter.beta).
      const ours = (prefix) => entry === prefix || entry === `${prefix}.plist` || entry === `${prefix}.savedState`;
      if (!STATE_PREFIXES(bundleId).some(ours)) continue;
      rmSync(path.join(dir, entry), { recursive: true, force: true });
      if (existsSync(path.join(dir, entry))) leftovers.push(path.join(dir, entry));
    }
  }
  if (leftovers.length) throw new Error(`state from an earlier session could not be removed, so this run would start warm:\n${leftovers.join("\n")}`);
}

/** Ends the app and what it started, and waits until none of it remains, so the next session's state reset does not race a dying app. */
export async function stopApp(app, before, user) {
  const deadline = Date.now() + 30_000;
  for (;;) {
    const left = ownedBy(app, before, user, "rss").processes;
    if (left.length === 0) return;
    for (const process of left) spawnSync("kill", [process.pid]);
    if (Date.now() > deadline) throw new Error(`still running 30 s after the app was stopped: ${left.map((p) => `${p.pid} ${p.command}`).join(", ")}`);
    await sleep(500);
  }
}

/** One launch through each release's own binding, which needs no grant: the classic app opens $LATTICE_PROJECT in its first window,
 * the native app takes the project as its first argument. `open -a` reaches neither (no file types, no open-URLs handler). */
export function launchInto(which, app, project) {
  const user = os.userInfo().username;
  const exe = path.join(app, "Contents/MacOS", plistValue(app, "CFBundleExecutable"));
  // A proxy that refuses connections keeps the updater from reaching its feed; loopback stays direct for the sidecar.
  const blackhole = "http://127.0.0.1:9";
  // What launchd gives an app, plus the proxy: the driver's own environment holds session secrets and a PATH that decides which tools the sidecar finds.
  const env = { HOME: os.homedir(), USER: user, LOGNAME: user, TMPDIR: process.env.TMPDIR ?? "/tmp/", SHELL: "/bin/zsh", PATH: "/usr/bin:/bin:/usr/sbin:/sbin", HTTPS_PROXY: blackhole, https_proxy: blackhole, NO_PROXY: "127.0.0.1,localhost", no_proxy: "127.0.0.1,localhost" };
  const child = spawn(exe, which === "A" ? [] : [project], { env: which === "A" ? { ...env, LATTICE_PROJECT: project } : env, stdio: "ignore", detached: true, cwd: "/" });
  child.unref();
  return child;
}

/** The first file of the app's own state or log that names `project`, which it writes once it has opened it; no process or window title shows that without a grant. */
export function openedTrace(bundleId, project) {
  const stateDirs = [path.join(os.homedir(), "Library/Application Support", bundleId), path.join(os.homedir(), "Library/Application Support/app.leo1oel.lattice"), path.join(os.homedir(), "Library/Logs", bundleId)].filter((dir) => existsSync(dir));
  return stateDirs.map((dir) => spawnSync("grep", ["-rlFm1", project, dir], { encoding: "utf8" }).stdout.split("\n")[0]).find(Boolean) ?? null;
}
