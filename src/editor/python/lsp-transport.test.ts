import { invoke } from "@tauri-apps/api/core";
import { listen, type EventCallback } from "@tauri-apps/api/event";
import { beforeEach, expect, it, vi } from "vitest";
import { startServer } from "./lsp-transport";

// Intent: the web view reaches a language server only through the host's
// commands and events; messages keep their order both ways (LATT-644's
// classic part: the Tauri commands forward stdio).

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/api/event", () => ({ listen: vi.fn() }));

const listeners = new Map<string, EventCallback<unknown>>();
const unlistened: string[] = [];

function emit(event: string, payload: unknown) {
  listeners.get(event)?.({ event, id: 1, payload });
}
const sessionId = () => (vi.mocked(invoke).mock.calls.find(([command]) => command === "lsp_start")![1] as { sessionId: string }).sessionId;
const flush = () => new Promise((resolve) => setTimeout(resolve, 0));

beforeEach(() => {
  vi.clearAllMocks();
  listeners.clear();
  unlistened.length = 0;
  vi.mocked(listen).mockImplementation(async (event, handler) => {
    listeners.set(event, handler as EventCallback<unknown>);
    return () => void unlistened.push(event);
  });
  vi.mocked(invoke).mockResolvedValue(undefined);
});

it("listens before the server starts, so its first message is not lost, and hands it to the first subscriber", async () => {
  vi.mocked(invoke).mockImplementation(async (command) => {
    if (command === "lsp_start") emit("lsp-message", { sessionId: sessionId(), message: "{\"id\":1}" });
  });
  const server = await startServer("/p", "ty");
  const heard: string[] = [];
  server.subscribe((message) => heard.push(message));
  await flush();
  expect(heard).toEqual(["{\"id\":1}"]);
  expect(vi.mocked(invoke)).toHaveBeenCalledWith("lsp_start", expect.objectContaining({ projectRoot: "/p", server: "ty" }));
});

it("ignores another session's messages", async () => {
  const server = await startServer("/p", "ruff");
  const heard: string[] = [];
  server.subscribe((message) => heard.push(message));
  emit("lsp-message", { sessionId: "someone-else", message: "x" });
  emit("lsp-message", { sessionId: sessionId(), message: "mine" });
  expect(heard).toEqual(["mine"]);
});

it("sends messages one after another, each waiting for the previous call", async () => {
  const server = await startServer("/p", "ty");
  const finish: (() => void)[] = [];
  vi.mocked(invoke).mockClear();
  vi.mocked(invoke).mockImplementation(() => new Promise<void>((resolve) => void finish.push(resolve)));
  server.send("open");
  server.send("change");
  await flush();
  expect(vi.mocked(invoke).mock.calls.map(([, args]) => (args as { message: string }).message)).toEqual(["open"]);
  finish[0]();
  await flush();
  expect(vi.mocked(invoke).mock.calls.map(([, args]) => (args as { message: string }).message)).toEqual(["open", "change"]);
});

it("reports the end of the server's output, and that a failed send means it stopped answering", async () => {
  const server = await startServer("/p", "ty");
  emit("lsp-exit", { sessionId: sessionId(), reason: "broken pipe" });
  expect(await server.exited).toBe("broken pipe");

  const another = await startServer("/p", "ty");
  vi.mocked(invoke).mockRejectedValue("The language server is not running.");
  another.send("x");
  expect(await another.exited).toBe("The language server stopped answering.");
});

it("stops listening and stops the process when stopped, and refuses later sends", async () => {
  const server = await startServer("/p", "ty");
  await server.stop();
  expect(unlistened.sort()).toEqual(["lsp-exit", "lsp-message"]);
  expect(vi.mocked(invoke)).toHaveBeenCalledWith("lsp_stop", { sessionId: sessionId() });
  expect(() => server.send("x")).toThrow();
});

it("lets the launch's own message through when the server cannot start, and listens to nothing", async () => {
  vi.mocked(invoke).mockRejectedValue("Lattice's paper tools are not installed.");
  await expect(startServer("/p", "ty")).rejects.toBe("Lattice's paper tools are not installed.");
  expect(unlistened.sort()).toEqual(["lsp-exit", "lsp-message"]);
});
