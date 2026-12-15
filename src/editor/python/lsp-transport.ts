import { i18n } from "@lingui/core";
import { msg } from "@lingui/core/macro";
/**
 * A language server's stdio as the `Transport` `@codemirror/lsp-client`
 * talks through. The Rust side (`lsp_host.rs`) owns the process and the
 * `Content-Length` framing; this side hands whole JSON messages across.
 */
import { invoke } from "@tauri-apps/api/core";
// eslint-disable-next-line no-restricted-imports -- the listeners must exist before lsp_start returns, or the server's first answers are lost; the effect-less caller disposes them itself.
import { listen } from "@tauri-apps/api/event";
import type { Transport } from "@codemirror/lsp-client";

export type ServerKind = "ty" | "ruff";

export type ServerConnection = Transport & {
  /** Resolves when the server's output ends: null for a clean end, else why. */
  exited: Promise<string | null>;
  stop(): Promise<void>;
};

type MessageEvent = { sessionId: string; message: string };
type ExitEvent = { sessionId: string; reason: string | null };

/** Start `server` in the project and connect to it. Rejects with the launch's own message when it cannot start. */
export async function startServer(projectRoot: string, server: ServerKind): Promise<ServerConnection> {
  const sessionId = crypto.randomUUID();
  const handlers = new Set<(message: string) => void>();
  // What the server says before the client subscribes (its answers can
  // outrun `connect`) waits here and is delivered to the first subscriber.
  const backlog: string[] = [];
  let resolveExit: (reason: string | null) => void = () => {};
  const exited = new Promise<string | null>((resolve) => { resolveExit = resolve; });

  const unlistenMessage = await listen<MessageEvent>("lsp-message", ({ payload }) => {
    if (payload.sessionId !== sessionId) return;
    if (handlers.size === 0) backlog.push(payload.message);
    else for (const handler of [...handlers]) handler(payload.message);
  });
  const unlistenExit = await listen<ExitEvent>("lsp-exit", ({ payload }) => {
    if (payload.sessionId === sessionId) resolveExit(payload.reason);
  });
  const dispose = () => {
    unlistenMessage();
    unlistenExit();
  };
  try {
    await invoke("lsp_start", { projectRoot, sessionId, server });
  } catch (error) {
    dispose();
    throw error;
  }

  // Each send is its own IPC call and the host may run calls in any order,
  // so they go one after another: a didChange must not pass its didOpen.
  let sending = Promise.resolve();
  let stopped = false;
  return {
    exited,
    send(message) {
      if (stopped) throw new Error(i18n._(msg`The language server was stopped.`));
      sending = sending
        .then(() => invoke<void>("lsp_send", { sessionId, message }))
        .catch(() => resolveExit(i18n._(msg`The language server stopped answering.`)));
    },
    subscribe(handler) {
      handlers.add(handler);
      if (backlog.length > 0) {
        const waiting = backlog.splice(0);
        queueMicrotask(() => waiting.forEach((message) => handler(message)));
      }
    },
    unsubscribe(handler) {
      handlers.delete(handler);
    },
    async stop() {
      if (stopped) return;
      stopped = true;
      dispose();
      resolveExit(null);
      await invoke("lsp_stop", { sessionId }).catch(() => {});
    },
  };
}
