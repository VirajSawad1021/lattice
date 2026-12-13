// The screen redraw the full mode of scripts/ab-bench.mjs keeps running beside its recorder.
//
// On the runner's virtual Mac, a frame the native app draws on its own, with no key pressed (a Markdown file's lines
// wrapping after the open, a PDF page arriving), can stay off the screen until something else on the screen changes,
// such as the menu-bar clock turning to a new minute (docs/ab-benchmark.md). The helper changes one 2-point square at
// the screen's top-left corner every frame, above the menu bar and outside the rows the readings compare (WINDOW_AREA),
// so the screen never sits unchanged and the app's frames show when it draws them.
import { execFileSync, spawn } from "node:child_process";
import { writeFileSync } from "node:fs";
import path from "node:path";

const REDRAW_HELPER = `
import AppKit

let app = NSApplication.shared
// An accessory app has no Dock icon and never becomes the active app, so the keys the steps press still reach the app measured.
app.setActivationPolicy(.accessory)
guard let screen = NSScreen.screens.first else { FileHandle.standardError.write("no screen\\n".data(using: .utf8)!); exit(1) }
let side: CGFloat = 2
let window = NSWindow(
  contentRect: NSRect(x: screen.frame.minX, y: screen.frame.maxY - side, width: side, height: side),
  styleMask: .borderless, backing: .buffered, defer: false)
// Above the menu bar: a window the menu bar covers changes nothing on the screen.
window.level = .screenSaver
window.ignoresMouseEvents = true
window.hasShadow = false
window.isOpaque = true
window.collectionBehavior = [.canJoinAllSpaces, .stationary, .ignoresCycle]
let square = NSView(frame: NSRect(x: 0, y: 0, width: side, height: side))
square.wantsLayer = true
window.contentView = square
window.orderFrontRegardless()
var lit = false
let tick = Timer(timeInterval: 1.0 / 60.0, repeats: true) { _ in
  lit.toggle()
  CATransaction.begin()
  CATransaction.setDisableActions(true)
  square.layer?.backgroundColor = CGColor(gray: lit ? 0.35 : 0.25, alpha: 1)
  CATransaction.commit()
}
RunLoop.main.add(tick, forMode: .common)
DispatchQueue.main.async { print("ready"); fflush(stdout) }
app.run()
`;

/** Compiles the redraw helper into `dir` and returns its path. */
export function buildRedrawHelper(dir) {
  const helper = path.join(dir, "redraw-helper");
  const source = path.join(dir, "redraw-helper.swift");
  writeFileSync(source, REDRAW_HELPER);
  execFileSync("swiftc", ["-O", source, "-o", helper], { encoding: "utf8" });
  return helper;
}

/**
 * Starts the helper and resolves once its square is on the screen. `stop()` ends it and waits until it has exited; it
 * throws when the helper had already exited, since the session's readings then ran partly without it.
 */
export async function startRedraw(helper, { readyWithinMs = 10_000 } = {}) {
  const child = spawn(helper, [], { stdio: ["ignore", "pipe", "pipe"] });
  let exited = null;
  const done = new Promise((resolve) => child.on("close", (code, signal) => { exited = code ?? signal; resolve(); }));
  let errors = "";
  child.stderr.on("data", (chunk) => { errors += chunk; });
  const end = async () => {
    if (exited === null) child.kill("SIGTERM");
    await done;
  };
  try {
    await new Promise((resolve, reject) => {
      const timer = setTimeout(() => reject(new Error(`the redraw helper was not ready within ${readyWithinMs} ms`)), readyWithinMs);
      child.stdout.on("data", (chunk) => { if (String(chunk).includes("ready")) { clearTimeout(timer); resolve(); } });
      done.then(() => { clearTimeout(timer); reject(new Error(`the redraw helper exited (${exited}) before it was ready: ${errors.trim()}`)); });
    });
  } catch (error) {
    await end();
    throw error;
  }
  return {
    async stop() {
      if (exited !== null) throw new Error(`the redraw helper exited (${exited}) during the session: ${errors.trim()}`);
      await end();
    },
  };
}
