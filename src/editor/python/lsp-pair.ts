import { msg } from "@lingui/core/macro";
import { i18n } from "@lingui/core";
/**
 * One transport for two language servers.
 *
 * `@codemirror/lsp-client` puts one client on an editor, and the editor's
 * Python help has two servers: `ty` answers (completion, hover, signatures,
 * definitions, type errors) and Ruff adds lint marks and formatting. The
 * client talks to `ty` as usual; this transport copies its document
 * notifications to Ruff, runs Ruff's own handshake, and hands Ruff's
 * diagnostics to the client's handlers marked as Ruff's, so the one client
 * and its document versions serve both.
 */
import type { Transport } from "@codemirror/lsp-client";
import type { LspTextEdit } from "./lsp-types";

/** Marks a notification as Ruff's, on its params. */
export const FROM_RUFF = "latticeFromRuff";

const DOCUMENT_NOTIFICATION = /^\{"jsonrpc":"2\.0","method":"textDocument\/did(?:Open|Change|Close)"/;

type Pending = { resolve: (value: unknown) => void; reject: (error: unknown) => void };

export type PairedTransport = Transport & {
  /** Ruff's formatting of an open document, null when Ruff is not running or has no edits. */
  format(uri: string): Promise<LspTextEdit[] | null>;
  /** Whether Ruff is answering. */
  ruffRunning(): boolean;
  /** Drop Ruff (it exited or failed to start) and carry on with `ty` alone. */
  dropRuff(): void;
};

export function pairedTransport(
  ty: Transport, ruff: Transport | null, rootUri: string,
): PairedTransport {
  const handlers = new Set<(message: string) => void>();
  const pending = new Map<string, Pending>();
  // Document notifications that came before Ruff finished starting, in order.
  let queue: string[] | null = [];
  let live = ruff !== null;
  let nextId = 0;

  const toRuff = (message: string) => {
    if (!ruff || !live) return;
    try {
      ruff.send(message);
    } catch {
      live = false;
    }
  };
  const request = (method: string, params: unknown): Promise<unknown> => {
    const id = `lattice-ruff-${++nextId}`;
    return new Promise((resolve, reject) => {
      pending.set(id, { resolve, reject });
      toRuff(JSON.stringify({ jsonrpc: "2.0", id, method, params }));
    });
  };

  const fromRuff = (text: string) => {
    let message: { id?: string | number; method?: string; params?: Record<string, unknown>; result?: unknown; error?: unknown };
    try {
      message = JSON.parse(text);
    } catch {
      return;
    }
    if (message.method === undefined) {
      const waiting = message.id === undefined ? undefined : pending.get(String(message.id));
      if (!waiting || message.id === undefined) return;
      pending.delete(String(message.id));
      if (message.error) waiting.reject(message.error);
      else waiting.resolve(message.result);
      return;
    }
    if (message.id !== undefined) {
      // Ruff asking the client something: its settings, or to register a
      // capability. Nothing here has an answer beyond "none".
      const items = (message.params as { items?: unknown[] } | undefined)?.items;
      const result = message.method === "workspace/configuration" && Array.isArray(items) ? items.map(() => null) : null;
      toRuff(JSON.stringify({ jsonrpc: "2.0", id: message.id, result }));
      return;
    }
    if (message.method === "textDocument/publishDiagnostics") {
      const tagged = JSON.stringify({ ...message, params: { ...message.params, [FROM_RUFF]: true } });
      for (const handler of [...handlers]) handler(tagged);
    }
  };

  const start = async () => {
    if (!ruff) return;
    ruff.subscribe(fromRuff);
    try {
      await request("initialize", {
        processId: null,
        clientInfo: { name: "Lattice" },
        rootUri,
        capabilities: { textDocument: { publishDiagnostics: { versionSupport: true }, formatting: {} } },
      });
      toRuff(JSON.stringify({ jsonrpc: "2.0", method: "initialized", params: {} }));
      const waiting = queue ?? [];
      queue = null;
      waiting.forEach(toRuff);
    } catch {
      live = false;
      queue = null;
    }
  };
  void start();

  return {
    send(message) {
      ty.send(message);
      if (!live || !DOCUMENT_NOTIFICATION.test(message.slice(0, 80))) return;
      if (queue) queue.push(message);
      else toRuff(message);
    },
    subscribe(handler) {
      handlers.add(handler);
      if (handlers.size === 1) ty.subscribe(forward);
    },
    unsubscribe(handler) {
      handlers.delete(handler);
      if (handlers.size === 0) ty.unsubscribe(forward);
    },
    async format(uri) {
      if (!live || queue) return null;
      // eslint-disable-next-line lingui/no-unlocalized-strings -- LSP method name
      const edits = await request("textDocument/formatting", {
        textDocument: { uri },
        options: { tabSize: 4, insertSpaces: true },
      });
      return Array.isArray(edits) && edits.length > 0 ? (edits as LspTextEdit[]) : null;
    },
    ruffRunning: () => live && queue === null,
    dropRuff() {
      live = false;
      queue = null;
      for (const waiting of pending.values()) waiting.reject(new Error(i18n._(msg`Ruff stopped.`)));
      pending.clear();
    },
  };

  function forward(message: string) {
    for (const handler of [...handlers]) handler(message);
  }
}
