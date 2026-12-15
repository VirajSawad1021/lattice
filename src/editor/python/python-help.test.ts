import { invoke } from "@tauri-apps/api/core";
import { forEachDiagnostic } from "@codemirror/lint";
import { EditorState } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { loadPythonEnvironment } from "../../settings/app-settings";
import { startServer, type ServerConnection, type ServerKind } from "./lsp-transport";
import { applyEdits, PythonHelp, type PythonEnvironment } from "./python-help";

// Intent (LATT-644's classic part): the environment follows the Run button's
// order unless the writer chose one, the choice is kept in app settings and
// restarts the servers, and ty and Ruff both draw their marks in the editor.

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("./lsp-transport", () => ({ startServer: vi.fn() }));

type Sent = {
  id?: number | string;
  method?: string;
  params?: { rootUri?: string; textDocument?: object; initializationOptions?: { configuration: { environment: { python: string } } } };
};

type Fake = ServerConnection & {
  kind: ServerKind;
  received: Sent[];
  say(message: object): void;
  exit(reason: string | null): void;
  stopped: boolean;
};

const fakes: Fake[] = [];

function fakeConnection(kind: ServerKind): Fake {
  const handlers = new Set<(message: string) => void>();
  let exit: (reason: string | null) => void = () => {};
  const fake: Fake = {
    kind,
    received: [],
    stopped: false,
    exited: new Promise((resolve) => { exit = resolve; }),
    say: (message) => handlers.forEach((handler) => handler(JSON.stringify(message))),
    exit: (reason) => exit(reason),
    send(message) {
      const parsed = JSON.parse(message) as Sent;
      fake.received.push(parsed);
      if (parsed.method === "initialize") {
        queueMicrotask(() => fake.say({ jsonrpc: "2.0", id: parsed.id, result: { capabilities: { textDocumentSync: 2 } } }));
      }
    },
    subscribe: (handler) => void handlers.add(handler),
    unsubscribe: (handler) => void handlers.delete(handler),
    async stop() { fake.stopped = true; },
  };
  fakes.push(fake);
  return fake;
}

const env = (name: string, root = "/p"): PythonEnvironment => ({
  python: `${root}/${name}/bin/python`, ty: `${root}/${name}/bin/python`, label: `Python 3.12 · ${name}`, name, kind: "venv", version: "3.12.4",
});
const dotVenv = env(".venv");
const venv = env("venv");

let choose: (chosen: string | null) => PythonEnvironment;
const flush = async () => { for (let i = 0; i < 6; i += 1) await new Promise((resolve) => setTimeout(resolve, 0)); };
// The lint extension republishes after its own 150 ms delay.
const settle = () => new Promise((resolve) => setTimeout(resolve, 300));
const lastTy = () => fakes.filter((fake) => fake.kind === "ty").at(-1)!;
const initializeOf = (fake: Fake) => fake.received.find((message) => message.method === "initialize")!;

beforeEach(() => {
  vi.clearAllMocks();
  fakes.length = 0;
  localStorage.clear();
  choose = (chosen) => [dotVenv, venv].find((candidate) => candidate.python === chosen) ?? dotVenv;
  vi.mocked(invoke).mockImplementation(async (command, args) => {
    if (command !== "python_environments") throw new Error(`unexpected ${String(command)}`);
    return { envs: [dotVenv, venv], current: choose((args as { chosen: string | null }).chosen) };
  });
  vi.mocked(startServer).mockImplementation(async (_root, kind) => fakeConnection(kind));
});

afterEach(() => void vi.useRealTimers());

it("starts ty on the environment the Run button's order picks, then reports ready", async () => {
  const help = new PythonHelp("/p");
  help.begin();
  await flush();
  expect(invoke).toHaveBeenCalledWith("python_environments", { projectRoot: "/p", chosen: null });
  expect(initializeOf(lastTy()).params?.initializationOptions).toEqual({ configuration: { environment: { python: dotVenv.ty } } });
  expect(initializeOf(lastTy()).params?.rootUri).toBe("file:///p");
  expect(help.getSnapshot()).toMatchObject({ phase: "ready", current: dotVenv, envs: [dotVenv, venv] });
  await help.stop();
});

it("keeps the writer's choice in app settings and restarts both servers on that interpreter", async () => {
  const help = new PythonHelp("/p");
  help.begin();
  await flush();
  const first = [...fakes];
  await help.choose(venv.python);
  await flush();
  expect(loadPythonEnvironment("/p")).toBe(venv.python);
  expect(first.every((fake) => fake.stopped)).toBe(true);
  expect(invoke).toHaveBeenLastCalledWith("python_environments", { projectRoot: "/p", chosen: venv.python });
  expect(initializeOf(lastTy()).params?.initializationOptions?.configuration.environment.python).toBe(venv.ty);
  expect(help.getSnapshot().current).toEqual(venv);
  await help.stop();
});

it("reads the interpreter chosen in an earlier session for that project only", async () => {
  localStorage.setItem("lattice.python-environment.v1", JSON.stringify({ "/p": venv.python, "/other": "/x/python" }));
  const help = new PythonHelp("/p");
  help.begin();
  await flush();
  expect(invoke).toHaveBeenCalledWith("python_environments", { projectRoot: "/p", chosen: venv.python });
  await help.stop();
});

it("says the tools are missing when the managed uvx is not installed, and starts once they are", async () => {
  vi.mocked(startServer).mockRejectedValueOnce("Lattice's paper tools are not installed.\nuv is missing.");
  const help = new PythonHelp("/p");
  help.begin();
  await flush();
  expect(help.getSnapshot().phase).toBe("missing");
  expect(help.extensionFor("a.py")).toEqual([]);
  await help.retry();
  await flush();
  expect(help.getSnapshot().phase).toBe("ready");
  await help.stop();
});

it("runs on ty alone when Ruff cannot start", async () => {
  vi.mocked(startServer).mockImplementation(async (_root, kind) => {
    if (kind === "ruff") throw new Error("no ruff");
    return fakeConnection(kind);
  });
  const help = new PythonHelp("/p");
  help.begin();
  await flush();
  expect(help.getSnapshot().phase).toBe("ready");
  await expect(help.format("a.py", "x")).rejects.toThrow();
  await help.stop();
});

it("restarts ty a few times after it exits on its own, then gives up for the writer to retry", async () => {
  vi.useFakeTimers();
  const help = new PythonHelp("/p");
  help.begin();
  await vi.advanceTimersByTimeAsync(10);
  for (const delay of [1000, 2000, 4000]) {
    lastTy().exit("crashed");
    await vi.advanceTimersByTimeAsync(10);
    expect(help.getSnapshot().phase).toBe("restarting");
    await vi.advanceTimersByTimeAsync(delay);
    expect(help.getSnapshot().phase).toBe("ready");
  }
  lastTy().exit("crashed");
  await vi.advanceTimersByTimeAsync(10);
  expect(help.getSnapshot()).toMatchObject({ phase: "failed", message: "crashed" });
  await help.stop();
});

it("shows ty's and Ruff's marks together in an editor, each replaced only by its own server", async () => {
  const help = new PythonHelp("/p");
  help.begin();
  await flush();
  const ty = lastTy();
  const ruff = fakes.find((fake) => fake.kind === "ruff")!;
  const parent = document.createElement("div");
  const view = new EditorView({ parent, state: EditorState.create({ doc: "import os\nx: int = 'a'\n", extensions: help.extensionFor("a.py") }) });
  await flush();
  const opened = ty.received.find((message) => message.method === "textDocument/didOpen")!;
  expect(opened.params?.textDocument).toMatchObject({ uri: "file:///p/a.py", languageId: "python", version: 0 });
  const at = (line: number, from: number, to: number) => ({ start: { line, character: from }, end: { line, character: to } });
  ruff.say({ jsonrpc: "2.0", method: "textDocument/publishDiagnostics", params: { uri: "file:///p/a.py", version: 0, diagnostics: [{ range: at(0, 0, 9), severity: 2, code: "F401", source: "Ruff", message: "`os` imported but unused" }] } });
  ty.say({ jsonrpc: "2.0", method: "textDocument/publishDiagnostics", params: { uri: "file:///p/a.py", version: 0, diagnostics: [{ range: at(1, 9, 12), severity: 1, code: "invalid-assignment", source: "ty", message: "Object of type `Literal['a']` is not assignable to `int`" }] } });
  await settle();
  const marks: string[] = [];
  forEachDiagnostic(view.state, (mark, from, to) => marks.push(`${mark.source}:${mark.severity}:${from}-${to}`));
  expect(marks.sort()).toEqual(["Ruff F401:warning:0-9", "ty invalid-assignment:error:19-22"]);

  ty.say({ jsonrpc: "2.0", method: "textDocument/publishDiagnostics", params: { uri: "file:///p/a.py", version: 0, diagnostics: [] } });
  await settle();
  const left: string[] = [];
  forEachDiagnostic(view.state, (mark) => left.push(String(mark.source)));
  expect(left).toEqual(["Ruff F401"]);
  view.destroy();
  await help.stop();
});

it("formats with Ruff's edits against the text the editor sent", async () => {
  const help = new PythonHelp("/p");
  help.begin();
  await flush();
  const ruff = fakes.find((fake) => fake.kind === "ruff")!;
  const view = new EditorView({ parent: document.createElement("div"), state: EditorState.create({ doc: "x=1\n", extensions: help.extensionFor("a.py") }) });
  await flush();
  const formatting = help.format("a.py", "x=1\n");
  await flush();
  const request = ruff.received.find((message) => message.method === "textDocument/formatting")!;
  ruff.say({ jsonrpc: "2.0", id: request.id, result: [{ range: { start: { line: 0, character: 1 }, end: { line: 0, character: 2 } }, newText: " = " }] });
  expect(await formatting).toBe("x = 1\n");
  view.destroy();
  await help.stop();
});

it("applies a server's edits by line and character, in any order", () => {
  const text = "a=1\nb=2\n";
  const edit = (line: number, newText: string) => ({ range: { start: { line, character: 1 }, end: { line, character: 2 } }, newText });
  expect(applyEdits(text, [edit(1, " = "), edit(0, " = ")])).toBe("a = 1\nb = 2\n");
});
