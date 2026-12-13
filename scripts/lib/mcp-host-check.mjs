// The classic app's MCP host, checked through the real `lattice-mcp-bridge`
// the way an agent uses it (Windows and Linux; macOS runs the native app).
// Shared by windows-installed-e2e.mjs and linux-e2e.mjs, which supply their
// own driver: `invoke` runs a Tauri command in the page, `typeAtEnd` types
// into the source editor after its last line, `save` saves it, `editorText` reads it, and
// `until` polls.
import assert from "node:assert/strict";
import { execFile, spawn } from "node:child_process";
import { promisify } from "node:util";

const run = promisify(execFile);

async function call(bridge, tool, args) {
  const { stdout } = await run(bridge, ["call", tool, JSON.stringify(args)], { windowsHide: true, timeout: 60_000 });
  return stdout;
}

/** Reads the host live: list_open, unsaved text, write_file into the editor, and a title-bar disconnect. */
export async function checkMcpHost({ invoke, typeAtEnd, save, editorText, until, ok, file = "main.tex" }) {
  const project = await invoke("initial_project");
  // Pressing Connect turns the host on; the switch is the file `mcp/host.json`, which the app watches.
  await invoke("mcp_host_act", { action: { kind: "switch", on: true } });
  const state = await until("MCP host listens", async () => {
    const next = await invoke("mcp_host_state");
    return next.on && next.socket ? next : null;
  });
  const bridge = state.bridge;
  assert.ok(bridge, "the host must report where its bridge is");
  await until("bridge placed at its fixed path", async () => (await run(bridge, ["status"], { windowsHide: true }).then(() => true, () => false)));

  const listed = await call(bridge, "list_open", {});
  assert.ok(listed.includes(project.name ?? project.root.split(/[\\/]/).pop()) || listed.includes(project.root.replaceAll("\\", "\\\\")) || listed.includes(project.root),
    `list_open must list the fixture project: ${listed}`);
  ok("lattice-mcp-bridge call list_open lists the fixture project");

  // Text typed and not saved is what the program reads.
  const marker = `% unsaved-by-mcp-${Date.now()}`;
  await typeAtEnd(`\n${marker}`);
  await until("read_document sees the unsaved text", async () => (await call(bridge, "read_document", {})).includes(marker));
  ok("read_document reads text that is not saved yet");

  // Saved first, so the program's write meets no unsaved edit of the same file.
  await save();
  await until("the typed text is on disk", async () => (await invoke("read_project_file", { projectRoot: project.root, path: file })).includes(marker));

  // A write by the program reaches the open editor.
  const written = `% written-by-mcp-${Date.now()}`;
  const current = await invoke("read_project_file", { projectRoot: project.root, path: file });
  await call(bridge, "write_file", { path: file, content: `${current}\n${written}\n` });
  await until("write_file content shows in the editor", async () => (await editorText()).includes(written), 30_000);
  ok("write_file's content appears in the editor");

  // A connected program is listed and can be cut off from the title bar.
  const agent = spawn(bridge, [], { stdio: ["pipe", "pipe", "ignore"], windowsHide: true });
  const lines = [];
  let pending = "";
  agent.stdout.on("data", (bytes) => {
    pending += bytes;
    for (let end = pending.indexOf("\n"); end >= 0; end = pending.indexOf("\n")) {
      lines.push(pending.slice(0, end));
      pending = pending.slice(end + 1);
    }
  });
  const send = (message) => agent.stdin.write(`${JSON.stringify(message)}\n`);
  try {
    send({ jsonrpc: "2.0", id: 1, method: "initialize", params: { protocolVersion: "2024-11-05", capabilities: {}, clientInfo: { name: "e2e-agent", version: "1" } } });
    const client = await until("the program is listed as connected", async () =>
      (await invoke("mcp_host_clients")).find((entry) => entry.name === "e2e-agent"));
    await invoke("mcp_host_disconnect", { id: client.id });
    await until("the bridge reports the disconnection", async () => {
      send({ jsonrpc: "2.0", id: 2, method: "tools/call", params: { name: "list_open", arguments: {} } });
      await new Promise((done) => setTimeout(done, 500));
      return lines.some((line) => /disconnected/i.test(line));
    }, 30_000, 500);
    ok("a program disconnected from the title bar hears it from the bridge");
  } finally {
    agent.kill();
  }
  return bridge;
}

/** After Lattice has exited: the bridge still answers a tool listing from the offline catalog. */
export async function checkMcpOffline({ bridge, ok }) {
  const { stdout } = await run(bridge, ["tools"], { windowsHide: true, timeout: 30_000 });
  for (const tool of ["list_open", "read_document", "write_file"]) assert.ok(stdout.includes(tool), `offline tools must list ${tool}: ${stdout}`);
  assert.ok(!stdout.includes("wait_for_activity"), "the classic app's tool list has no discussion tools");
  ok("after Lattice exits the bridge lists the tools from the offline catalog");
}
