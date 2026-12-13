#!/usr/bin/env node
// Builds `lattice-mcp-bridge` and stages it in src-tauri/mcp-bridge/, which
// tauri.conf.json bundles as a resource: the classic app copies it from there
// to a fixed path in its data folder (src-tauri/src/mcp_host/mod.rs), and the
// agents it connects launch it from that path.

import { copyFileSync, mkdirSync } from "node:fs";
import { join } from "node:path";
import { isMain, projectRoot, run } from "./lib/util.mjs";

const executable = process.platform === "win32" ? "lattice-mcp-bridge.exe" : "lattice-mcp-bridge";

function prepareMcpBridge() {
  const debug = process.env.TAURI_ENV_DEBUG === "true";
  const manifest = join(projectRoot, "src-tauri", "Cargo.toml");
  run("cargo", ["build", "--manifest-path", manifest, "-p", "lattice-mcp", "--bin", "lattice-mcp-bridge", ...(debug ? [] : ["--release"])]);
  const folder = join(projectRoot, "src-tauri", "mcp-bridge");
  mkdirSync(folder, { recursive: true });
  copyFileSync(join(projectRoot, "src-tauri", "target", debug ? "debug" : "release", executable), join(folder, executable));
  console.log(`Staged ${executable} for the package.`);
}

if (isMain(import.meta.url)) {
  prepareMcpBridge();
}
