import type { Transport } from "@codemirror/lsp-client";
import { expect, it } from "vitest";
import { FROM_RUFF, pairedTransport } from "./lsp-pair";

// Intent: one LSP client talks to ty while Ruff follows the same documents
// (LATT-644's classic part: ty answers, Ruff adds lint and formatting).

type Fake = Transport & { sent: Record<string, unknown>[]; say(message: object): void; handlers: Set<(m: string) => void> };

function fakeServer(): Fake {
  const handlers = new Set<(message: string) => void>();
  const sent: Record<string, unknown>[] = [];
  return {
    sent,
    handlers,
    send: (message) => void sent.push(JSON.parse(message)),
    subscribe: (handler) => void handlers.add(handler),
    unsubscribe: (handler) => void handlers.delete(handler),
    say: (message) => handlers.forEach((handler) => handler(JSON.stringify(message))),
  };
}

const note = (method: string, params: object) => JSON.stringify({ jsonrpc: "2.0", method, params });
const open = note("textDocument/didOpen", { textDocument: { uri: "file:///p/a.py", languageId: "python", version: 0, text: "import os\n" } });
const change = note("textDocument/didChange", { textDocument: { uri: "file:///p/a.py", version: 1 }, contentChanges: [{ text: "import sys\n" }] });
const hover = JSON.stringify({ jsonrpc: "2.0", id: 5, method: "textDocument/hover", params: {} });

const ruffMethods = (ruff: Fake) => ruff.sent.map((message) => message.method);
const flush = () => new Promise((resolve) => setTimeout(resolve, 0));

async function started() {
  const ty = fakeServer();
  const ruff = fakeServer();
  const paired = pairedTransport(ty, ruff, "file:///p");
  const heard: Record<string, unknown>[] = [];
  paired.subscribe((message) => heard.push(JSON.parse(message)));
  await flush();
  return { ty, ruff, paired, heard };
}

it("sends every client message to ty, and Ruff only the document notifications", async () => {
  const { ty, ruff, paired } = await started();
  ruff.say({ jsonrpc: "2.0", id: "lattice-ruff-1", result: { capabilities: {} } });
  await flush();
  paired.send(open);
  paired.send(hover);
  paired.send(change);
  expect(ty.sent.map((message) => message.method)).toEqual(["textDocument/didOpen", "textDocument/hover", "textDocument/didChange"]);
  expect(ruffMethods(ruff)).toEqual(["initialize", "initialized", "textDocument/didOpen", "textDocument/didChange"]);
});

it("holds Ruff's documents back until its handshake is done, then sends them in order", async () => {
  const { ruff, paired } = await started();
  paired.send(open);
  paired.send(change);
  expect(ruffMethods(ruff)).toEqual(["initialize"]);
  ruff.say({ jsonrpc: "2.0", id: "lattice-ruff-1", result: { capabilities: {} } });
  await flush();
  expect(ruffMethods(ruff)).toEqual(["initialize", "initialized", "textDocument/didOpen", "textDocument/didChange"]);
});

it("gives the client Ruff's diagnostics marked as Ruff's, and ty's as they came", async () => {
  const { ty, ruff, heard } = await started();
  const diagnostics = { uri: "file:///p/a.py", version: 0, diagnostics: [{ range: { start: { line: 0, character: 0 }, end: { line: 0, character: 9 } }, message: "`os` imported but unused", code: "F401", source: "Ruff" }] };
  ruff.say({ jsonrpc: "2.0", method: "textDocument/publishDiagnostics", params: diagnostics });
  ty.say({ jsonrpc: "2.0", method: "textDocument/publishDiagnostics", params: { uri: diagnostics.uri, version: 0, diagnostics: [] } });
  expect(heard.map((message) => (message.params as Record<string, unknown>)[FROM_RUFF] === true)).toEqual([true, false]);
});

it("answers what Ruff asks the client, so it never waits", async () => {
  const { ruff } = await started();
  ruff.say({ jsonrpc: "2.0", id: 9, method: "workspace/configuration", params: { items: [{ section: "a" }, { section: "b" }] } });
  ruff.say({ jsonrpc: "2.0", id: 10, method: "client/registerCapability", params: {} });
  expect(ruff.sent.filter((message) => message.id === 9 || message.id === 10)).toEqual([
    { jsonrpc: "2.0", id: 9, result: [null, null] },
    { jsonrpc: "2.0", id: 10, result: null },
  ]);
});

it("asks Ruff to format a document and hands back its edits", async () => {
  const { ruff, paired } = await started();
  ruff.say({ jsonrpc: "2.0", id: "lattice-ruff-1", result: { capabilities: {} } });
  await flush();
  const formatting = paired.format("file:///p/a.py");
  const request = ruff.sent.find((message) => message.method === "textDocument/formatting")!;
  const edit = { range: { start: { line: 0, character: 6 }, end: { line: 0, character: 8 } }, newText: "sys" };
  ruff.say({ jsonrpc: "2.0", id: request.id, result: [edit] });
  expect(await formatting).toEqual([edit]);
});

it("carries on with ty alone once Ruff is dropped", async () => {
  const { ty, ruff, paired } = await started();
  ruff.say({ jsonrpc: "2.0", id: "lattice-ruff-1", result: { capabilities: {} } });
  await flush();
  const before = ruff.sent.length;
  paired.dropRuff();
  paired.send(open);
  expect(ty.sent).toHaveLength(1);
  expect(ruff.sent).toHaveLength(before);
  expect(paired.ruffRunning()).toBe(false);
  expect(await paired.format("file:///p/a.py")).toBeNull();
});

it("works with ty alone when Ruff could not start", async () => {
  const ty = fakeServer();
  const paired = pairedTransport(ty, null, "file:///p");
  paired.send(open);
  expect(ty.sent).toHaveLength(1);
  expect(paired.ruffRunning()).toBe(false);
});
