// Registers Lattice with the real Claude Code and Codex (installed from npm)
// through `lattice-mcp-bridge setup`, reads their own config files, and takes
// it out again with `remove`. `mcp add` needs no sign-in, so no account is
// used. Run on Windows and Ubuntu by .github/workflows/agent-cli-e2e.yml:
//   node scripts/agent-cli-e2e.mjs <path to lattice-mcp-bridge[.exe]>
import { execFileSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";

const bridge = path.resolve(process.argv[2] ?? "");
if (!process.argv[2] || !fs.existsSync(bridge)) {
  console.error("usage: node scripts/agent-cli-e2e.mjs <lattice-mcp-bridge>");
  process.exit(2);
}

// The bridge puts itself at its stable path under this folder, as the app does
// at launch; the agents are then given that path.
const data = fs.mkdtempSync(path.join(os.tmpdir(), "lattice-mcp-data-"));
const env = { ...process.env, LATTICE_MCP_DATA: data };
const run = (...args) => {
  const out = execFileSync(bridge, args, { env, encoding: "utf8" });
  console.log(`$ lattice-mcp-bridge ${args.join(" ")}\n${out}`);
  return out;
};
const check = (ok, message) => {
  if (!ok) throw new Error(message);
};

const home = os.homedir();
const claudeFile = path.join(home, ".claude.json");
const codexFile = path.join(process.env.CODEX_HOME ?? path.join(home, ".codex"), "config.toml");
const read = (file) => (fs.existsSync(file) ? fs.readFileSync(file, "utf8") : "");
const claudeServer = () => JSON.parse(read(claudeFile) || "{}").mcpServers?.lattice;
const codexHasLattice = () => /^\[mcp_servers\.lattice\]/m.test(read(codexFile));

try {
  check(!claudeServer() && !codexHasLattice(), "Lattice was registered before setup ran");

  run("setup", "claude", "codex");
  const registered = claudeServer()?.command;
  check(registered, `Claude Code's ~/.claude.json has no lattice server after setup`);
  check(
    /lattice-mcp-bridge(\.exe)?$/.test(registered) && !registered.startsWith("\\\\?\\"),
    `Claude Code was given an unusable bridge path: ${registered}`,
  );
  check(fs.existsSync(registered), `the registered bridge does not exist: ${registered}`);
  check(codexHasLattice(), "Codex's config.toml has no [mcp_servers.lattice] after setup");
  check(read(codexFile).includes("lattice-mcp-bridge"), "Codex's lattice entry names no bridge");

  const status = run("status", "claude", "codex");
  check(/Claude Code\s+connected/.test(status), "status does not say Claude Code is connected");
  check(/Codex\s+connected/.test(status), "status does not say Codex is connected");

  run("remove", "claude", "codex");
  check(!claudeServer(), "Claude Code still has lattice after remove");
  check(!codexHasLattice(), "Codex still has lattice after remove");
  const after = run("status", "claude", "codex");
  check(/Claude Code\s+not connected/.test(after), "status still says Claude Code is connected");
  check(/Codex\s+not connected/.test(after), "status still says Codex is connected");
  console.log("agent CLI setup, status and remove passed");
} finally {
  fs.rmSync(data, { recursive: true, force: true });
}
