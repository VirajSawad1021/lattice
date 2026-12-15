// CI-only: drive the installed WebView2, never a dev server or a mock backend.
// CDP is scoped to this test app on a disposable runner, never to its installer.
import assert from "node:assert/strict";
import { execFileSync, execSync, spawn } from "node:child_process";
import { existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { parseArgs } from "node:util";
import { chromium } from "playwright-core";
import { FAKE_MODEL_ID, startFakeModelEndpoint } from "./lib/fake-model-endpoint.mjs";
import { synaraRequest } from "./lib/synara-rpc.mjs";
import { freePort, projectRoot } from "./lib/util.mjs";
import { checkMcpHost, checkMcpOffline } from "./lib/mcp-host-check.mjs";

if (process.platform !== "win32" || process.env.GITHUB_ACTIONS !== "true") {
  throw new Error("Installed-app checks run only on a disposable Windows Actions runner.");
}
const { values } = parseArgs({ options: { app: { type: "string" }, artifacts: { type: "string" } } });
if (!values.app || !values.artifacts) throw new Error("Pass --app and --artifacts");
const executable = resolve(values.app);
const artifacts = resolve(values.artifacts);
mkdirSync(artifacts, { recursive: true });
const port = await freePort();
let browser;
let page;
let child;
let startupError;
let policyAcquired = false;
let mcpBridge;
const policy = (mode) => execFileSync("pwsh.exe", ["-NoProfile", "-NonInteractive", "-File",
  join(projectRoot, "scripts/windows-webview2-test-policy.ps1"), "-Mode", mode, "-Port", String(port)], { stdio: "inherit", windowsHide: true });
let output = "";
const checks = [];
async function until(label, action, timeout = 60_000, interval = 250) {
  const deadline = Date.now() + timeout;
  let error;
  while (Date.now() < deadline) {
    if (startupError) throw startupError;
    if (child && child.exitCode !== null) throw new Error(`Lattice exited with ${child.exitCode}`);
    try { const value = await action(); if (value) return value; } catch (caught) { if (caught.terminal) throw caught; error = caught; }
    await new Promise((done) => setTimeout(done, interval));
  }
  throw new Error(`Timed out: ${label}${error ? `: ${error.message}` : ""}`);
}
const invoke = (command, args = {}) => page.evaluate(({ command, args }) => globalThis.__TAURI_INTERNALS__.invoke(command, args), { command, args });
const ok = (message) => { checks.push(message); console.log(`ok: ${message}`); };
try {
  policy("Acquire");
  policyAcquired = true;
  child = spawn(executable, [], {
    cwd: dirname(executable), stdio: ["ignore", "pipe", "pipe"],
    env: { ...process.env, WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${port}`,
      WEBVIEW2_USER_DATA_FOLDER: join(artifacts, "webview-profile") },
  });
  child.once("error", (error) => { startupError = error; });
  child.stdout.on("data", (bytes) => { output += bytes; });
  child.stderr.on("data", (bytes) => { output += bytes; });
  await until("WebView2 startup", () => fetch(`http://127.0.0.1:${port}/json/version`).then((response) => response.ok));
  browser = await chromium.connectOverCDP(`http://127.0.0.1:${port}`);
  page = await until("native app page", async () => browser.contexts().flatMap((context) => context.pages()).find((candidate) => candidate.url().includes("tauri.localhost")));
  // A first launch opens the tutorial by itself. When that takes longer than
  // the app's 1 s launch patience (a cold runner), the welcome screen shows
  // meanwhile with Guided tutorial disabled under "Preparing tutorial…", then
  // unmounts when the tutorial lands — clicking it then waits on a detached
  // button until Playwright gives up. Press it only once it is enabled, i.e.
  // the app settled on the welcome screen without opening the tutorial.
  const tutorial = page.locator(".welcome-screen button.welcome-tutorial");
  let busy = "";
  const first = await until("tutorial editor or an enabled Guided tutorial button", async () => {
    if (await page.locator(".cm-editor .cm-content").count()) return "editor";
    if (!await tutorial.count()) return null;
    if (await tutorial.isEnabled()) return "welcome";
    busy = await page.locator(".welcome-screen .busy-label").innerText().catch(() => "") || busy;
    return null;
  }, 120_000).catch((error) => {
    throw new Error(`${error.message}${busy ? ` (welcome screen busy: "${busy}")` : ""}`);
  });
  if (busy) console.log(`note: welcome screen was busy before the tutorial opened: "${busy}"`);
  if (first === "welcome") {
    console.log(`note: app settled on the welcome screen; pressing Guided tutorial`);
    // If the tutorial lands in between, the button is gone; the editor wait decides.
    await tutorial.click({ timeout: 10_000 }).catch((error) => console.log(`note: Guided tutorial click: ${error.message}`));
  }
  await page.locator(".cm-editor .cm-content").first().waitFor({ timeout: 90_000 });
  const project = await invoke("initial_project");
  assert.ok(project?.root, "Tutorial must be bound to this window");
  assert.match(await invoke("read_project_file", { projectRoot: project.root, path: "main.tex" }), /\\documentclass/);
  ok("installed application opens and reads the tutorial");

  // The Agent runs without a sandbox here, so Lattice keeps the .bib files
  // itself (review). The window's project is passed so the guard covers it.
  let agent = await invoke("synara_ensure_ready", { workspaceRoot: project.root });
  assert.equal(agent.state, "ready", `Agent must start: ${agent.message ?? agent.state}`);
  assert.equal(agent.guard, "review");
  assert.ok(agent.origin && agent.authToken, "Agent service must report its address and token");
  assert.ok((await fetch(agent.origin)).ok, "Agent web client must be served by the installed service");
  ok("bundled Agent service starts in review mode and serves its client");

  // Git panel: a committed file with an uncommitted edit must appear under Changes.
  const git = (...args) => execFileSync("git", args, { cwd: project.root, windowsHide: true, stdio: "pipe" });
  git("init", "-q");
  git("-c", "user.name=Lattice CI", "-c", "user.email=ci@example.invalid", "add", "-A");
  git("-c", "user.name=Lattice CI", "-c", "user.email=ci@example.invalid", "commit", "-q", "-m", "baseline");
  const main = await invoke("read_project_file", { projectRoot: project.root, path: "main.tex" });
  await invoke("write_project_file", { projectRoot: project.root, path: "main.tex", content: `${main}\n% edited for the Git panel check\n` });
  await page.locator('[data-tour="git"]').first().click();
  const changes = page.frameLocator('iframe[data-git-view="changes"]').first();
  await changes.locator("body").getByText(/main\.tex/).first().waitFor({ timeout: 60_000 });
  await page.screenshot({ path: join(artifacts, "git-changes.png") });
  ok("Git panel loads its Changes list on Windows");

  // Source control opens as a tab in main.tex's own panel and hides the
  // editor behind it; Escape closes no tab (run 49152692983). The editor's
  // tab is pressed, as a writer would, before the MCP check types into it.
  const editor = page.locator(".cm-editor .cm-content").first();
  await page.getByRole("tab", { name: /main\.tex/ }).first().click();
  await editor.waitFor({ state: "visible", timeout: 30_000 });

  // The MCP host, read through the real bridge program as an agent would.
  mcpBridge = await checkMcpHost({
    invoke, until, ok,
    typeAtEnd: async (text) => {
      await editor.click();
      await page.keyboard.press("Control+End");
      await page.keyboard.type(text);
    },
    save: () => page.keyboard.press("Control+s"),
    editorText: () => editor.innerText(),
  });

  // A whole Agent turn against a scripted local endpoint: no account, no network.
  const bibPath = "refs.bib";
  const baseline = "@article{base, title={Baseline}, year={2020}}\n";
  const agentBib = "@article{agent, title={Written by the Agent}, year={2024}}\n";
  await invoke("write_project_file", { projectRoot: project.root, path: bibPath, content: baseline });
  const apiKey = "lattice-e2e-key";
  const texPath = "main.tex";
  const agentTex = `${await invoke("read_project_file", { projectRoot: project.root, path: texPath })}\n% edited by the Agent\n`;
  const endpoint = await startFakeModelEndpoint({ apiKey, writes: [{ file: bibPath, content: agentBib }, { file: texPath, content: agentTex }] });
  try {
    await invoke("save_model_endpoint", {
      endpoint: { protocol: "openai-completions", baseUrl: endpoint.baseUrl,
        models: [{ id: FAKE_MODEL_ID, contextWindow: 32768, maxTokens: 4096, images: false }] },
      // The key reaches Pi through the helper command Lattice saves, run by
      // Git Bash or cmd.exe: the fake endpoint refuses a request without it.
      key: { action: "replace", value: apiKey },
    });
    // Pi runs this command with Git Bash when %ProgramFiles%\Git exists, as on
    // the runner, so the cmd.exe route it falls back to is run here directly:
    // Node's default shell on Windows is cmd.exe.
    const modelsFile = [process.env.APPDATA, process.env.LOCALAPPDATA].filter(Boolean)
      .map((base) => join(base, "app.leo1oel.researchwriter", "synara", "pi-agent", "models.json")).find((file) => existsSync(file));
    assert.ok(modelsFile, "saving an endpoint must write models.json under the app data folder");
    const saved = JSON.parse(readFileSync(modelsFile, "utf8")).providers.lattice.apiKey;
    assert.ok(saved.startsWith("!"), `a saved key is a helper command: ${saved}`);
    assert.equal(execSync(saved.slice(1), { encoding: "utf8", windowsHide: true }).trim(), apiKey, "cmd.exe must run the saved helper command and print the key");
    await invoke("synara_restart");
    agent = await until("Agent restarted", async () => {
      const info = await invoke("synara_ensure_ready", { workspaceRoot: project.root });
      return info.state === "ready" ? info : null;
    }, 120_000);
    // Pi is installed on demand from npm, as a writer's first use would.
    const service = { origin: agent.origin, token: agent.authToken };
    await synaraRequest(service, "server.installProviderRuntime", { provider: "pi" });
    // The request only starts the download; Pi's status drops its runtimeInstall once the files are in place.
    await until("Pi installed", async () => {
      const { providers } = await synaraRequest(service, "server.getConfig", {});
      const pi = providers.find((status) => (status.driver ?? status.provider) === "pi");
      if (pi?.runtimeInstall?.status === "failed") throw Object.assign(new Error(`Pi install failed: ${pi.runtimeInstall.message ?? pi.runtimeInstall.failure}`), { terminal: true });
      return pi && !pi.runtimeInstall ? pi : null;
    }, 300_000, 1000);
    // Pi has no default model, so the compile-repair choice (Codex until a writer picks another) finds
    // no runnable provider; the writer's step is choosing the endpoint's model, `lattice/<model id>`.
    await synaraRequest({ origin: agent.origin, token: agent.authToken }, "server.updateSettings",
      { compileRepairModelSelection: { provider: "pi", model: `lattice/${FAKE_MODEL_ID}` } });

    assert.equal(await invoke("agent_bib_guard_begin", { projectRoot: project.root }), true, "review mode must guard the project");
    const started = await invoke("compile_repair", {
      action: "start", projectRoot: project.root, rootDocument: "main.tex", runtimeMode: "full-access",
      diagnostics: [{ level: "error", message: "Undefined control sequence.", file: "main.tex", line: 1 }],
    });
    assert.ok(started?.threadId, "repair must return a task");
    const settled = await until("Agent turn settles", async () => {
      const status = await invoke("compile_repair", { action: "status", projectRoot: project.root, threadId: started.threadId });
      if (status.status === "failed") {
        // The service's answer alone does not say whether the turn never started or ended early, so the
        // repair thread's own session and turns are kept beside the failure, with the next few reads.
        const later = [];
        for (let read = 0; read < 3; read += 1) {
          await new Promise((done) => setTimeout(done, 1000));
          later.push(await invoke("compile_repair", { action: "status", projectRoot: project.root, threadId: started.threadId }).catch((error) => String(error)));
        }
        const detail = await synaraRequest(service, "orchestration.getThreadDetailSnapshot", { threadId: started.threadId }).catch((error) => String(error));
        writeFileSync(join(artifacts, "repair-thread.json"), JSON.stringify({ status, later, detail }, null, 2));
        throw Object.assign(new Error(`Agent turn failed: ${status.message ?? "no message"}`), { terminal: true });
      }
      return status.status === "completed" ? status : null;
    }, 240_000, 1000);
    assert.equal(settled.status, "completed");
    const sawToolResult = endpoint.requests.some((request) => request.messages?.some((message) => message.role === "tool"));
    assert.ok(sawToolResult, `The turn must run to its closing answer; requests: ${JSON.stringify(endpoint.requests.map((request) => request.path))}`);
    assert.equal(await invoke("read_project_file", { projectRoot: project.root, path: texPath }), agentTex, "the .tex edit must stay");
    ok("a full Agent turn runs against a keyed local scripted model endpoint and edits .tex");

    const held = await until("bibliography guard ends the turn", async () => await invoke("agent_bib_guard_end", { projectRoot: project.root }), 60_000);
    const change = held.find((entry) => entry.path === bibPath);
    assert.ok(change, `The direct .bib write must be held for review: ${JSON.stringify(held)}`);
    assert.equal(change.baseline, baseline);
    assert.equal(change.agent, agentBib);
    assert.equal(await invoke("read_project_file", { projectRoot: project.root, path: bibPath }), baseline);
    assert.deepEqual((await invoke("agent_bib_guard_pending", { projectRoot: project.root })).map((entry) => entry.id), held.map((entry) => entry.id));
    // Reopening builds the project, and with no LaTeX on this runner the
    // failed build opens the install wizard over the review sheet, whose
    // backdrop then intercepts clicks meant for Discard all (run
    // 48941540830). Registering a handler runs it before every click retry,
    // whenever the wizard shows; its own missing-LaTeX state is not this
    // scenario's concern.
    await page.addLocatorHandler(page.getByRole("button", { name: "Install later" }), (button) => button.click());
    // The held change reaches the review sheet when the project opens.
    await page.reload();
    await page.locator(".agent-bib-review").first().waitFor({ timeout: 90_000 });
    await page.screenshot({ path: join(artifacts, "bib-review.png") });
    // The sheet traps focus, so it is closed through its own Discard all, which resolves the hold.
    const sheet = page.locator(".agent-bib-review").first();
    await sheet.getByRole("button", { name: "Discard all" }).click();
    await sheet.waitFor({ state: "detached", timeout: 30_000 });
    assert.deepEqual(await invoke("agent_bib_guard_pending", { projectRoot: project.root }), []);
    assert.equal(await invoke("read_project_file", { projectRoot: project.root, path: bibPath }), baseline);
    ok("a direct .bib write is put back and goes into the review sheet");
  } finally {
    await endpoint.close();
    await invoke("remove_model_endpoint").catch(() => {});
  }

  for (const entering of [true, false]) {
    await page.keyboard.press("F11");
    await until(`native fullscreen = ${entering}`, async () => await invoke("plugin:window|is_fullscreen", { label: "main" }) === entering);
  }
  ok("F11 enters and leaves native fullscreen");

  const path = "notes/installation-é 中文.txt";
  for (const content of ["First save", "Replacement — 中文\n"]) {
    await invoke("write_project_file", { projectRoot: project.root, path, content });
    assert.equal(await invoke("read_project_file", { projectRoot: project.root, path }), content);
  }
  ok("Unicode project writes and atomic replacement round-trip");

  // Use the shipped xterm screen: ConPTY/PSReadLine query the terminal
  // during startup. A raw IPC consumer never answers those queries and can
  // leave the shell waiting before it executes the first command.
  await page.keyboard.press("Control+Backquote");
  const terminal = page.locator(".terminal-screen .xterm-helper-textarea").first();
  await page.locator(".terminal-screen .xterm-screen").first().waitFor({ state: "visible" });
  // xterm intentionally keeps its input textarea at 0x0 offscreen. Focus
  // works without visibility; wait for attachment rather than actionability.
  await terminal.waitFor({ state: "attached" });
  // The WebGL renderer draws the prompt into a canvas, not DOM text.
  // The command result below establishes shell readiness without scraping it.
  // PowerShell can expose the canonical Windows cwd with a provider prefix;
  // .NET file APIs need ProviderPath, rather than the display path.
  await terminal.focus();
  await page.keyboard.type("[IO.File]::WriteAllText(([IO.Path]::Combine($PWD.ProviderPath, 'terminal-proof.txt')), 'Lattice ConPTY works')", { delay: 5 });
  await page.keyboard.press("Enter");
  await until("real ConPTY command execution in project directory", async () => await invoke("read_project_file", { projectRoot: project.root, path: "terminal-proof.txt" }).catch(() => null) === "Lattice ConPTY works");
  // A viewport change exercises the panel's fit -> terminal_resize path.
  const columns = [];
  for (const width of [960, 1200]) {
    await page.setViewportSize({ width, height: 800 });
    await terminal.focus();
    const file = `terminal-columns-${width}.txt`;
    await page.keyboard.type(`[IO.File]::WriteAllText(([IO.Path]::Combine($PWD.ProviderPath, '${file}')), [string][Console]::WindowWidth)`, { delay: 5 });
    await page.keyboard.press("Enter");
    const value = await until("terminal reports its resized columns", async () =>
      await invoke("read_project_file", { projectRoot: project.root, path: file }).catch(() => null));
    columns.push(Number(value));
  }
  assert.ok(columns[1] > columns[0], `ConPTY must follow the terminal width: ${columns}`);
  await page.screenshot({ path: join(artifacts, "terminal.png") });
  ok("real terminal panel accepts input, renders output and resizes ConPTY in the project directory");

  // Readiness must be obtained through the installed host, whose resource
  // paths point at this installation rather than the source checkout.
  const presentation = await invoke("presentation_ensure_ready", { projectRoot: project.root, pageId: "windows-installer-smoke" });
  assert.equal(presentation.state, "ready");
  assert.ok(presentation.sessionUrl && presentation.leaseId);
  try {
    const response = await fetch(presentation.sessionUrl);
    assert.ok(response.ok, `Installed Open Slide bootstrap: ${response.status}`);
  } finally {
    await invoke("presentation_release", { projectRoot: project.root, leaseId: presentation.leaseId });
  }
  ok("installed Node and Open Slide start through real IPC");

  // Exercise the real Windows .tex file association and single-instance handoff:
  // Start-Process invokes Explorer's registered handler, which hands the file to
  // the running Lattice process instead of spawning a second one.
  const assocDir = join(process.env.USERPROFILE || dirname(artifacts), `lattice-e2e-assoc-${Date.now()}`);
  const paperTex = join(assocDir, "paper.tex");
  const chapterTex = join(assocDir, "chapters", "ch2.tex");
  mkdirSync(join(assocDir, "chapters"), { recursive: true });
  writeFileSync(paperTex, "\\documentclass{article}\n\\begin{document}\nLATTICE_ASSOC_PAPER\n\\end{document}\n");
  writeFileSync(chapterTex, "% !TEX root = ../paper.tex\n\\section{LATTICE_ASSOC_CH2}\n");
  try {
    const startAssociated = (filePath) => execFileSync(
      "pwsh.exe",
      ["-NoProfile", "-NonInteractive", "-Command", "Start-Process -FilePath $args[0]", filePath],
      { stdio: "inherit", windowsHide: true },
    );
    const runningPids = () => execFileSync(
      "pwsh.exe",
      ["-NoProfile", "-NonInteractive", "-Command", "@(Get-Process -Name 'research-writer' -ErrorAction SilentlyContinue | Select-Object -ExpandProperty Id) -join ','"],
      { encoding: "utf8", windowsHide: true },
    ).trim().split(",").filter(Boolean).map(Number);

    startAssociated(paperTex);
    const assocPage = await until("Start-Process opens paper.tex in a Lattice window", async () => {
      for (const candidate of browser.contexts().flatMap((context) => context.pages())) {
        if (candidate === page || !candidate.url().includes("tauri.localhost")) continue;
        const text = await candidate.locator(".cm-editor .cm-content").first().innerText().catch(() => "");
        if (text.includes("LATTICE_ASSOC_PAPER")) return candidate;
      }
      return null;
    }, 60_000);
    assert.deepEqual(runningPids(), [child.pid], "opening paper.tex must reuse the running Lattice process");

    startAssociated(chapterTex);
    await until("second Start-Process reveals ch2.tex in the same project window", async () => {
      const text = await assocPage.locator(".cm-editor .cm-content").first().innerText().catch(() => "");
      return text.includes("LATTICE_ASSOC_CH2");
    }, 60_000);
    assert.deepEqual(runningPids(), [child.pid], "opening ch2.tex must stay in the single Lattice process");
    await assocPage.evaluate(() => globalThis.__TAURI_INTERNALS__.invoke("plugin:window|close", { label: "project-1" })).catch(() => {});
    ok("Start-Process opens .tex via Windows association and reuses the single running Lattice process");
  } finally {
    rmSync(assocDir, { recursive: true, force: true });
  }

  await page.screenshot({ path: join(artifacts, "installed.png") });
  writeFileSync(join(artifacts, "checks.json"), JSON.stringify(checks, null, 2));
} catch (error) {
  if (page) {
    await page.screenshot({ path: join(artifacts, "failure.png") }).catch(() => {});
    writeFileSync(join(artifacts, "page.txt"), await page.locator("body").innerText().catch(() => "unavailable"));
  }
  throw error;
} finally {
  writeFileSync(join(artifacts, "process.log"), output);
  if (page) await invoke("plugin:window|close", { label: "main" }).catch(() => {});
  if (browser) await browser.close().catch(() => {});
  if (child && child.exitCode === null) await new Promise((done) => { child.once("exit", done); setTimeout(done, 10_000).unref(); });
  if (child && child.exitCode === null) child.kill();
  if (mcpBridge && !startupError) {
    // The app has exited: the bridge answers from the catalog Lattice left in its data folder.
    await checkMcpOffline({ bridge: mcpBridge, ok }).catch((error) => { console.error(`MCP offline check failed: ${error.message}`); process.exitCode = 1; });
    writeFileSync(join(artifacts, "checks.json"), JSON.stringify(checks, null, 2));
  }
  if (policyAcquired) policy("Release");
}
