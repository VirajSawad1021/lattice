// Stops a windowed e2e before it starts when a macOS system dialog holds the
// front. A SecurityAgent keychain prompt (a Chrome for Testing launched
// without --use-mock-keychain raises one) kept a Mac's front for hours; every
// windowed step then failed on the dialog, not on the app.
//
//   node scripts/lib/front-dialog.mjs guard <command name>   (for shell scripts: exits 1 when a system dialog is in front)
//
// LATTICE_E2E_FRONT_CHECK=0 skips the check for one process tree.
import { spawnSync } from "node:child_process";
import path from "node:path";
import { fileURLToPath } from "node:url";

// Processes that put a modal prompt in front of every app. A listed name is a
// prompt that needs a person; another app in front (including a parallel e2e
// run's) never stops a run.
const SYSTEM_DIALOG_PROCESSES = [
  "SecurityAgent",
  "UserNotificationCenter",
  "CoreServicesUIAgent",
  "coreautha",
  "LocalAuthenticationRemoteService",
  "universalAccessAuthWarn",
  "AuthenticationServicesHelper",
];

/** The front app's name and pid from `lsappinfo info -only name,pid <asn>` output, or null. */
export function parseFrontInfo(text) {
  const name = /^"([^"]+)"\s+ASN:/m.exec(text)?.[1] ?? /"(?:LSDisplayName|name)"\s*=\s*"([^"]+)"/.exec(text)?.[1];
  const pid = /\bpid\s*=\s*(\d+)/.exec(text)?.[1] ?? /"pid"\s*=\s*(\d+)/.exec(text)?.[1];
  if (!name || !pid) return null;
  return { name, pid: Number(pid) };
}

function run(cmd, args) {
  const r = spawnSync(cmd, args, { encoding: "utf8" });
  return r.status === 0 ? r.stdout : "";
}

/** The process holding the front, or null when macOS gives none (no GUI session, or not macOS). */
function frontProcess(exec = run) {
  const asn = exec("lsappinfo", ["front"]).trim();
  if (!asn) return null;
  return parseFrontInfo(exec("lsappinfo", ["info", "-only", "pid,name", asn]));
}

/** The refusal message when a system dialog is in front, else null. */
export function frontDialogRefusal(command, exec = run, platform = process.platform) {
  if (platform !== "darwin") return null;
  const front = frontProcess(exec);
  if (!front || !SYSTEM_DIALOG_PROCESSES.includes(front.name)) return null;
  const started = exec("ps", ["-o", "lstart=", "-p", String(front.pid)]).trim() || "an unknown time";
  return `${command}: refused, the system dialog ${front.name} (pid ${front.pid}, started ${started}) holds this Mac's front, so every windowed step would fail on it, not on the app. Dismiss it on this Mac (a keychain prompt usually comes from a browser launched without --use-mock-keychain --password-store=basic), then run again.`;
}

/** Call first in a command that opens windows; exits 1 with the refusal while a system dialog is in front. */
function refuseWhenFrontDialog(command, env = process.env) {
  if (env.LATTICE_E2E_FRONT_CHECK === "0") return;
  const message = frontDialogRefusal(command);
  if (!message) return;
  console.error(message);
  process.exit(1);
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const [command, name] = process.argv.slice(2);
  if (command === "guard" && name) refuseWhenFrontDialog(name);
  else {
    console.error("usage: front-dialog.mjs guard <command>");
    process.exit(2);
  }
}
