// Intent: gpui/script/e2e stops at once, naming the process, its pid and its
// start time, when a system dialog such as a SecurityAgent keychain prompt
// holds the Mac's front (the Dec 13 incident), and otherwise runs unchanged.
import { spawnSync } from "node:child_process";
import { chmodSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import os from "node:os";
import path from "node:path";
import { afterAll, describe, expect, it } from "vitest";
import { frontDialogRefusal, parseFrontInfo } from "./front-dialog.mjs";

const repo = path.resolve(import.meta.dirname, "../..");
const scratch = mkdtempSync(path.join(os.tmpdir(), "front-dialog-test-"));
afterAll(() => rmSync(scratch, { recursive: true, force: true }));

// Output as `lsappinfo info -only pid,name <asn>` prints it on macOS.
const info = (name, pid) => `"${name}" ASN:0x0-0x1df9af7d: (in front) \n    bundleID=[ NULL ] \n    pid = ${pid} !cgsConnection !signalled type=[ NULL ]  flavor=[ NULL ]  Version=[ NULL ]  Arch=!!none\n`;

const fakeExec = (name, pid) => (cmd, args) => {
  if (cmd === "lsappinfo" && args[0] === "front") return "ASN:0x0-0x1df9af7d:\n";
  if (cmd === "lsappinfo") return info(name, pid);
  if (cmd === "ps") return "Sat Dec 13 17:52:04 2026\n";
  return "";
};

describe("front dialog check", () => {
  it("reads the front process from lsappinfo output", () => {
    expect(parseFrontInfo(info("SecurityAgent", 4242))).toEqual({ name: "SecurityAgent", pid: 4242 });
    expect(parseFrontInfo("")).toBeNull();
  });

  it("names SecurityAgent, its pid and start time", () => {
    const message = frontDialogRefusal("gpui/script/e2e", fakeExec("SecurityAgent", 4242), "darwin");
    expect(message).toMatch(/^gpui\/script\/e2e: refused, the system dialog SecurityAgent \(pid 4242, started Sat Dec 13 17:52:04 2026\) holds this Mac's front/);
  });

  it("lets an ordinary app in front, a parallel run's included, through", () => {
    expect(frontDialogRefusal("gpui/script/e2e", fakeExec("lattice-gpui", 77), "darwin")).toBeNull();
    expect(frontDialogRefusal("gpui/script/e2e", fakeExec("Finder", 78), "darwin")).toBeNull();
  });

  it("does nothing off macOS or with no front app", () => {
    expect(frontDialogRefusal("x", fakeExec("SecurityAgent", 1), "linux")).toBeNull();
    expect(frontDialogRefusal("x", () => "", "darwin")).toBeNull();
  });

  it("exits 1 from the command line while a dialog is in front, and 0 when skipped", () => {
    const bin = path.join(scratch, "bin");
    spawnSync("mkdir", ["-p", bin]);
    writeFileSync(
      path.join(bin, "lsappinfo"),
      `#!/bin/sh\nif [ "$1" = front ]; then echo ASN:0x0-0x1:; else printf '%s\\n' '"SecurityAgent" ASN:0x0-0x1: (in front)' '    pid = ${process.pid} !cgsConnection'; fi\n`,
    );
    chmodSync(path.join(bin, "lsappinfo"), 0o755);
    const env = { ...process.env, PATH: `${bin}:${process.env.PATH}` };
    const script = path.join(repo, "scripts/lib/front-dialog.mjs");
    const blocked = spawnSync("node", [script, "guard", "gpui/script/e2e"], { env, encoding: "utf8" });
    if (process.platform === "darwin") {
      expect(blocked.status).toBe(1);
      expect(blocked.stderr).toContain(`SecurityAgent (pid ${process.pid}, started `);
    }
    const skipped = spawnSync("node", [script, "guard", "gpui/script/e2e"], { env: { ...env, LATTICE_E2E_FRONT_CHECK: "0" }, encoding: "utf8" });
    expect(skipped.status).toBe(0);
  });
});
