import { msg } from "@lingui/core/macro";
import { i18n } from "@lingui/core";
/**
 * Python code help in the classic editor: `ty` (completion, hover, signatures,
 * go to definition, type errors) and Ruff (lint, formatting), run by the app
 * through the managed uvx and reached through `@codemirror/lsp-client`.
 *
 * One `PythonHelp` serves a project window. It starts when the first Python
 * file opens, never for a project without one; which interpreter `ty` reads
 * packages from follows the Run button's order unless the writer chose one
 * (kept by project folder in the app's settings). The servers and their
 * versions come from `lattice-core` (`TY`, `RUFF`), the same ones the native
 * app runs.
 */
import { invoke } from "@tauri-apps/api/core";
import { LSPClient, hoverTooltips, jumpToDefinition, jumpToDefinitionKeymap, serverCompletion, signatureHelp } from "@codemirror/lsp-client";
import { ChangeSet, Text, type Extension } from "@codemirror/state";
import { EditorView, keymap } from "@codemirror/view";
import DOMPurify from "dompurify";
import { toMessage } from "../../app-utils";
import { isMissingPaperToolsError } from "../../build/tex-setup";
import { loadPythonEnvironment, persistPythonEnvironment } from "../../settings/app-settings";
import type { LspTextEdit } from "./lsp-types";
import { fileUri, locateFile } from "./lsp-uri";
import { pairedTransport, type PairedTransport } from "./lsp-pair";
import { pythonDiagnostics } from "./python-diagnostics";
import { PythonWorkspace } from "./python-workspace";
import { startServer, type ServerConnection } from "./lsp-transport";

export function isPythonPath(path: string): boolean {
  return path.endsWith(".py") || path.endsWith(".pyi");
}

export type PythonEnvironment = {
  /** The interpreter the writer's choice is kept by. */
  python: string;
  ty: string;
  /** `Python 3.12 · .venv`. */
  label: string;
  name: string;
  kind: string;
  version: string | null;
};

type PythonEnvironments = { envs: PythonEnvironment[]; current: PythonEnvironment | null };

type PythonHelpPhase = "idle" | "starting" | "ready" | "restarting" | "missing" | "failed";

export type PythonHelpSnapshot = {
  phase: PythonHelpPhase;
  /** Why it is missing or failed, as the host said it. */
  message: string;
  envs: readonly PythonEnvironment[];
  current: PythonEnvironment | null;
  /** Counts each new client: files take the new help only through it. */
  generation: number;
};

/**
 * A request waits this long, because the first one waits for the server to
 * exist: uvx downloads `ty` and Ruff the first time, and `initialize` is
 * queued behind that.
 */
const REQUEST_TIMEOUT_MS = 120_000;
const RESTART_DELAY_MS = 1000;
const RESTARTS = 3;
/** A server that stays up this long earns its restarts back; one that dies right after starting does not loop forever. */
const STABLE_MS = 60_000;
const NONE: readonly Extension[] = [];

export const NO_SNAPSHOT: PythonHelpSnapshot = { phase: "idle", message: "", envs: [], current: null, generation: 0 };

/** Server documentation is Markdown from packages the project installs, so its HTML is cleaned like any page's. */
const sanitizeHTML = (html: string) => DOMPurify.sanitize(html, { USE_PROFILES: { html: true }, FORBID_TAGS: ["style", "form", "input", "img"] });

/** Command-click (Ctrl-click) on a name goes to its definition, as F12 does. */
const modClickDefinition = EditorView.domEventHandlers({
  mousedown(event, view) {
    if (!event.metaKey && !event.ctrlKey) return false;
    const pos = view.posAtCoords({ x: event.clientX, y: event.clientY });
    if (pos === null) return false;
    event.preventDefault();
    view.dispatch({ selection: { anchor: pos } });
    return jumpToDefinition(view);
  },
});

export class PythonHelp {
  private snapshot: PythonHelpSnapshot = NO_SNAPSHOT;
  private readonly listeners = new Set<() => void>();
  private client: LSPClient | null = null;
  private pair: PairedTransport | null = null;
  private connections: ServerConnection[] = [];
  private readonly extensions = new Map<string, readonly Extension[]>();
  private openProjectFile: (path: string) => void = () => {};
  private begun = false;
  /** Names the start in progress; a start that is no longer current stops what it began. */
  private run = 0;
  private failures = 0;
  private restartTimer: ReturnType<typeof setTimeout> | undefined;
  private stableTimer: ReturnType<typeof setTimeout> | undefined;

  constructor(readonly root: string) {}

  getSnapshot = () => this.snapshot;

  subscribe = (listener: () => void) => {
    this.listeners.add(listener);
    return () => void this.listeners.delete(listener);
  };

  private set(patch: Partial<PythonHelpSnapshot>) {
    this.snapshot = { ...this.snapshot, ...patch };
    this.listeners.forEach((listener) => listener());
  }

  /** How a jump to another file opens it in the app. */
  setOpener(open: (path: string) => void) {
    this.openProjectFile = open;
  }

  /** Start the servers, once, when the first Python file opens. */
  begin() {
    if (this.begun) return;
    this.begun = true;
    void this.start();
  }

  /** The editor extensions that make `path` (project-relative) a document of the server; none until the server is up. */
  extensionFor(path: string): readonly Extension[] {
    const client = this.client;
    if (!client) return NONE;
    // One array per path and client: the editor reconfigures on a new identity.
    let extension = this.extensions.get(path);
    if (!extension) {
      extension = [client.plugin(fileUri(this.root, path), "python")];
      this.extensions.set(path, extension);
    }
    return extension;
  }

  /** The writer picked an interpreter for this project. */
  async choose(python: string) {
    persistPythonEnvironment(this.root, python);
    await this.restart();
  }

  /** Start again after the servers gave up or the tools were installed. */
  async retry() {
    this.failures = 0;
    await this.restart();
  }

  /** Stop the servers, as turning the help off does. A later `begin` starts them again. */
  async stop() {
    this.begun = false;
    await this.halt();
    this.set({ phase: "idle", message: "" });
  }

  /** Ruff's formatting of `text`, the open file's text; null when it is already formatted. */
  async format(path: string, text: string): Promise<string | null> {
    const { client, pair } = this;
    if (!client || !pair || !pair.ruffRunning()) throw new Error(i18n._(msg`Ruff is not running.`));
    const uri = fileUri(this.root, path);
    // The server formats the text it holds: send the editor's latest first.
    client.sync();
    const file = client.workspace.getFile(uri);
    if (!file || file.doc.toString() !== text) throw new Error(i18n._(msg`The editor's text has not reached Ruff.`));
    const edits = await pair.format(uri);
    if (!edits) return null;
    const formatted = applyEdits(file.doc.toString(), edits);
    return formatted === text ? null : formatted;
  }

  private async restart() {
    await this.halt();
    this.begun = true;
    await this.start();
  }

  private async halt() {
    this.run += 1;
    clearTimeout(this.restartTimer);
    clearTimeout(this.stableTimer);
    const connections = this.connections;
    this.connections = [];
    this.client?.disconnect();
    this.client = null;
    this.pair = null;
    this.extensions.clear();
    this.set({ generation: this.snapshot.generation + 1 });
    await Promise.all(connections.map((connection) => connection.stop()));
  }

  private async start() {
    const run = ++this.run;
    const current = () => run === this.run;
    this.set({ phase: this.snapshot.phase === "restarting" ? "restarting" : "starting", message: "" });

    try {
      const found = await invoke<PythonEnvironments>("python_environments", {
        projectRoot: this.root,
        chosen: loadPythonEnvironment(this.root),
      });
      if (!current()) return;
      this.set({ envs: found.envs, current: found.current });
    } catch {
      // `ty` still runs without an interpreter, on the standard library.
      if (!current()) return;
    }

    let ty: ServerConnection;
    try {
      ty = await startServer(this.root, "ty");
    } catch (error) {
      if (!current()) return;
      const message = toMessage(error);
      this.set({ phase: isMissingPaperToolsError(message) ? "missing" : "failed", message });
      return;
    }
    // Ruff is the optional half: lint marks and formatting. Without it `ty` carries on.
    const ruff = await startServer(this.root, "ruff").catch(() => null);
    if (!current()) {
      await Promise.all([ty.stop(), ruff?.stop()]);
      return;
    }
    this.connections = ruff ? [ty, ruff] : [ty];

    const rootUri = fileUri(this.root);
    const pair = pairedTransport(ty, ruff, rootUri);
    const python = this.snapshot.current?.ty;
    const client = new LSPClient({
      rootUri,
      timeout: REQUEST_TIMEOUT_MS,
      // ty reads the interpreter from its start-up settings, as the native app gives it.
      initializationOptions: python ? { configuration: { environment: { python } } } : {},
      sanitizeHTML,
      workspace: (created) => new PythonWorkspace(created, (uri) => this.openLocated(uri)),
      extensions: [
        serverCompletion(),
        hoverTooltips({ hoverTime: 420 }),
        signatureHelp(),
        { editorExtension: [keymap.of([...jumpToDefinitionKeymap]), modClickDefinition] },
        pythonDiagnostics(),
      ],
    });
    this.client = client;
    this.pair = pair;
    this.set({ generation: this.snapshot.generation + 1 });
    client.connect(pair);

    client.initializing.then(
      () => {
        if (!current()) return;
        this.stableTimer = setTimeout(() => { this.failures = 0; }, STABLE_MS);
        this.set({ phase: "ready", message: "" });
      },
      (error: unknown) => current() && this.crashed(toMessage(error)),
    );
    void ty.exited.then((reason) => current() && this.crashed(reason ?? i18n._(msg`The Python language server stopped.`)));
    void ruff?.exited.then(() => pair.dropRuff());
  }

  /** `ty` ended on its own: start it again a few times, then say so and wait for the writer. */
  private crashed(reason: string) {
    if (this.failures >= RESTARTS) {
      void this.halt().then(() => this.set({ phase: "failed", message: reason }));
      return;
    }
    this.failures += 1;
    const delay = RESTART_DELAY_MS * 2 ** (this.failures - 1);
    void this.halt().then(() => {
      this.set({ phase: "restarting", message: reason });
      this.restartTimer = setTimeout(() => void this.start(), delay);
    });
  }

  private async openLocated(uri: string): Promise<boolean> {
    const located = locateFile(this.root, uri);
    if (!located || !("project" in located)) return false;
    this.openProjectFile(located.project);
    return true;
  }
}

/** `text` with a server's edits applied; positions are LSP's, line and UTF-16 offset. */
export function applyEdits(text: string, edits: readonly LspTextEdit[]): string {
  const doc = Text.of(text.split(/\r\n?|\n/));
  const offset = (position: { line: number; character: number }) => {
    if (position.line >= doc.lines) return doc.length;
    const line = doc.line(position.line + 1);
    return Math.min(line.from + position.character, line.to);
  };
  const specs = edits
    .map((edit) => ({ from: offset(edit.range.start), to: offset(edit.range.end), insert: edit.newText }))
    .sort((a, b) => a.from - b.from || a.to - b.to);
  return ChangeSet.of(specs, doc.length).apply(doc).toString();
}

let active: PythonHelp | null = null;

/** The window's Python help, for `root`; another project's is stopped. */
export function pythonHelpFor(root: string): PythonHelp {
  if (active?.root === root) return active;
  void active?.stop();
  active = new PythonHelp(root);
  return active;
}

/** The running help, if the window has one: Format document reads it. */
export function currentPythonHelp(): PythonHelp | null {
  return active;
}
