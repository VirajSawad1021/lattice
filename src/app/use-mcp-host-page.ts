import { useEffect, type RefObject } from "react";
import { invoke } from "@tauri-apps/api/core";
import type { PaperSummary } from "../app-types";
import { isPaperTabKey, toMessage } from "../app-utils";
import type { AgentSelectionLines } from "../agent/agent-host-context";
import type { OpenDocuments } from "./use-open-documents";
import type { BuildOutcome } from "./build-outcome";
import type { BuildResult } from "../app-types";
import {
  executeAgentCanvasToolRequest,
  waitForAgentCanvasAdapter,
  SYNARA_CANVAS_TOOL_REQUEST,
} from "../agent/agent-canvas-tools";
import {
  executeAgentSpreadsheetToolRequest,
  waitForAgentSpreadsheetDocument,
  SYNARA_SPREADSHEET_TOOL_REQUEST,
} from "../agent/agent-spreadsheet-tools";
import {
  SYNARA_PROJECT_DOCUMENT_TOOL_REQUEST,
  type AgentProjectDocumentToolRequest,
} from "../agent/agent-project-document-tools";
import { diagnosticSeverity, type CompileDiagnostic } from "../build/compile-diagnostics";
import { useLatestRef } from "../hooks/use-latest-ref";
import { listenInThisWindow } from "./window-events";
import type { AgentHostContextSnapshot } from "../agent/agent-host-context";

/** What the window shows, as the host's `state` request reads it (`src-tauri/src/mcp_host/survey.rs`). */
export type McpHostPageState = {
  root: string | null;
  document: { path: string; text: string; line: number; column: number } | null;
  selection: { text: string; startLine: number; endLine: number } | null;
  build: { state: "idle" | "running" | "succeeded" | "failed"; rootDocument: string | null; diagnostics: CompileDiagnostic[] } | null;
  pdf: { page: number; pageCount: number } | null;
  /** The keys `lattice-mcp`'s tools read (`gpui .../agent/host_context.rs::workspace`), not the panel's snapshot. */
  context: Record<string, unknown>;
  documents: Array<{ path: string; front: boolean; paper: boolean }>;
};

export type McpHostPageActions = {
  /** Bring `path` in front and put the caret at the start of `line`. */
  reveal: (path: string, line?: number) => Promise<void>;
  /** The Agent's create-a-document tool for this project. */
  createDocument: ((request: AgentProjectDocumentToolRequest) => Promise<string>) | null;
};

type HostRequest = { id: string; kind: string; payload: Record<string, unknown> | null };

const BOARD = /\.excalidraw$/i;
/** How long a call waits for its document to open and answer; the host gives up at 60 s. */
const CALL_PATIENCE_MS = 55_000;
// eslint-disable-next-line lingui/no-unlocalized-strings -- reply to the program connected over MCP, never shown in Lattice
const NO_PROJECT = "Open a Lattice project before creating a document.";

function diagnosticsOf(state: McpHostPageState["build"]) {
  return state?.diagnostics.map((diagnostic) => ({
    file: diagnostic.file ?? null,
    line: diagnostic.line ?? null,
    severity: diagnosticSeverity(diagnostic.level),
    message: diagnostic.message,
  })) ?? [];
}

function shown(state: McpHostPageState) {
  return {
    root: state.root,
    document: state.document,
    selection: state.selection
      ? { text: state.selection.text, startLine: state.selection.startLine, endLine: state.selection.endLine }
      : null,
    build: state.build ? { ...state.build, diagnostics: diagnosticsOf(state.build) } : null,
    pdf: state.pdf,
    context: state.context,
    documents: state.documents,
  };
}

/** The host and the page spell one folder alike up to separators, a trailing slash and Windows letter case. */
function sameRoot(left: string, right: string | null) {
  const plain = (path: string) => path.replace(/\\/g, "/").replace(/\/+$/, "").toLowerCase();
  return right !== null && plain(left) === plain(right);
}

async function runDocumentCall(
  actions: McpHostPageActions, payload: Record<string, unknown>,
) {
  const path = String(payload.path ?? "");
  const action = String(payload.action ?? "");
  const expiresAt = Date.now() + CALL_PATIENCE_MS;
  const board = BOARD.test(path);
  if (action === "create") {
    if (!actions.createDocument) throw new Error(NO_PROJECT);
    const created = await actions.createDocument({
      type: SYNARA_PROJECT_DOCUMENT_TOOL_REQUEST,
      version: 1,
      id: "mcp",
      args: { path, documentType: board ? "board" : "spreadsheet" },
      expiresAt,
    });
    return { created };
  }
  // The board or sheet is brought in front first, as the Agent's own tools expect it open.
  await actions.reveal(path, 1);
  const remaining = () => Math.max(1, expiresAt - Date.now());
  const args = (typeof payload.args === "object" && payload.args ? payload.args : {}) as Record<string, unknown>;
  const envelope = board
    ? await waitForAgentCanvasAdapter(path, remaining()).then(() => executeAgentCanvasToolRequest({
      type: SYNARA_CANVAS_TOOL_REQUEST, version: 1, id: "mcp", action: action as "list", args, expiresAt,
    }))
    : await waitForAgentSpreadsheetDocument(path, remaining()).then(() => executeAgentSpreadsheetToolRequest({
      type: SYNARA_SPREADSHEET_TOOL_REQUEST, version: 1, id: "mcp", action: action as "read", args: { ...args, path }, expiresAt,
    }));
  // eslint-disable-next-line lingui/no-unlocalized-strings -- reply to the program connected over MCP, never shown in Lattice
  if (!envelope.ok) throw new Error(envelope.error?.message ?? "Lattice's document tool failed.");
  return envelope.result ?? null;
}

/** What the host's requests read and do, from the window's live state (use-agent-context.ts passes it). */
export type McpHostPageInput = {
  root: string | null;
  activeFile: string;
  activePaper: PaperSummary | null;
  editorPositionRef: RefObject<{ line: number; column: number } | null>;
  selection: string;
  selectionSource: string | null;
  selectionLines: AgentSelectionLines | null;
  hostContextRef: RefObject<unknown>;
  pdfPage: number;
  pdfPageCount: number | null;
  sourceRef: RefObject<string>;
  build: { build: BuildResult | null; building: boolean; outcome: BuildOutcome | null };
  documents: Pick<OpenDocuments, "tabs" | "activeTab" | "asset" | "open">;
  requestEditorLine: (path: string, line: number) => void;
  projectDocumentCreatorRef: RefObject<McpHostPageActions["createDocument"]>;
};

/**
 * What the shared tools read of the window, under the native app's keys. The
 * panel's snapshot (`AgentHostContextSnapshot`) nests the same facts by
 * surface, so the surface, presentation, paper and the PDF a selection was
 * made in come from it and the rest from the live state.
 */
function toolContext(input: McpHostPageInput, position: { line: number; column: number } | null) {
  const snapshot = input.hostContextRef.current as AgentHostContextSnapshot | null;
  const owner = input.selectionSource;
  const context: Record<string, unknown> = {
    activeFile: input.activePaper ? snapshot?.paper?.path ?? input.activeFile : input.activeFile,
    editorPosition: position,
    activeSurface: snapshot?.activeSurface ?? (input.activePaper ? "paper" : "editor"),
    pdfPage: Math.max(1, input.pdfPage),
    pdfPageCount: input.pdfPageCount,
    presentation: snapshot?.presentation ?? null,
    activePaper: input.activePaper ? snapshot?.paper ?? input.activePaper : null,
    paperView: snapshot?.paper?.view ?? "blog",
  };
  if (owner) {
    const pdf = owner === "pdf" ? snapshot?.pdf : undefined;
    context.selection = input.selection;
    context.selectionLength = input.selection.length;
    context.selectionSource = owner;
    context.selectionLines = owner === "editor" && input.selectionLines
      ? { start: input.selectionLines.start, end: input.selectionLines.end }
      : null;
    context.selectionPdfDocument = pdf?.path ? { path: pdf.path, page: pdf.page, pageCount: pdf.pageCount } : null;
  }
  return context;
}

function readState(input: McpHostPageInput): McpHostPageState {
  const { activeFile, documents, build: pipeline, selection, selectionLines: lines } = input;
  const position = input.editorPositionRef.current;
  const { build, building, outcome } = pipeline;
  return {
    root: input.root,
    document: activeFile && !input.activePaper && !documents.asset
      ? { path: activeFile, text: input.sourceRef.current, line: position?.line ?? 1, column: position?.column ?? 0 }
      : null,
    selection: selection && input.selectionSource === "editor"
      ? { text: selection, startLine: lines?.start ?? position?.line ?? 1, endLine: lines?.end ?? position?.line ?? 1 }
      : null,
    build: build || building || outcome
      ? {
        state: building ? "running" : outcome?.status ?? "idle",
        rootDocument: outcome?.rootDocument ?? build?.rootDocument ?? null,
        diagnostics: build?.diagnostics ?? [],
      }
      : null,
    pdf: input.pdfPageCount ? { page: input.pdfPage, pageCount: input.pdfPageCount } : null,
    context: toolContext(input, position),
    documents: documents.tabs.map((tab) => ({ path: tab, front: tab === documents.activeTab, paper: isPaperTabKey(tab) })),
  };
}

/**
 * One request's answer: what the program reads back, or why this window could
 * not do it. Outside the hook because the React Compiler skips a function
 * whose try block holds a conditional or optional chain.
 */
async function replyTo(
  request: HostRequest,
  root: string | null,
  read: () => McpHostPageState,
  actions: McpHostPageActions,
): Promise<{ result: unknown; error?: string }> {
  try {
    const meant = typeof request.payload?.root === "string" ? request.payload.root : null;
    if (meant !== null && !sameRoot(meant, root)) {
      // eslint-disable-next-line lingui/no-unlocalized-strings -- reply to the program connected over MCP, never shown in Lattice
      return { result: null, error: "That project is not the one this window shows." };
    }
    if (request.kind === "state") return { result: shown(read()) };
    if (request.kind === "reveal") {
      const { path, line } = request.payload as { path: string; line?: number };
      await actions.reveal(path, line);
      return { result: { revealed: path } };
    }
    if (request.kind === "document") return { result: await runDocumentCall(actions, request.payload ?? {}) };
    // eslint-disable-next-line lingui/no-unlocalized-strings -- reply to the program connected over MCP, never shown in Lattice
    return { result: null, error: "That request is not known to this window." };
  } catch (reason) {
    return { result: null, error: toMessage(reason) };
  }
}

/**
 * Answers the MCP host's requests for this window (`src-tauri/src/mcp_host`):
 * what the window shows, which the host asks for on every call from a program
 * connected through `lattice-mcp-bridge`, and the work only a page can do.
 * The state is read through refs at the moment of the request, so a program
 * sees the unsaved buffer and the caret as they are now.
 */
export function useMcpHostPage(input: McpHostPageInput) {
  const readRef = useLatestRef(() => readState(input));
  const actionsRef = useLatestRef<McpHostPageActions>({
    reveal: async (path, line) => {
      await input.documents.open(path);
      if (typeof line === "number") input.requestEditorLine(path, line);
    },
    createDocument: (request) => input.projectDocumentCreatorRef.current?.(request)
      ?? Promise.reject(new Error(NO_PROJECT)),
  });
  const rootRef = useLatestRef(input.root);
  useEffect(() => {
    let disposed = false;
    let unlisten: (() => void) | null = null;
    const answer = (id: string, result: unknown, error?: string) => (
      invoke("mcp_host_reply", { id, result: result ?? null, error: error ?? null }).catch(() => undefined)
    );
    // `emit_to` reaches every webview's untargeted listener, so a request
    // meant for another window is dropped here: by the listener's own window,
    // and by the project it names.
    void listenInThisWindow<HostRequest>("mcp-host-request", ({ payload: request }) => {
      void replyTo(request, rootRef.current, readRef.current, actionsRef.current)
        .then(({ result, error }) => answer(request.id, result, error));
    }).then((stop) => {
      if (disposed) stop();
      else unlisten = stop;
    });
    return () => {
      disposed = true;
      unlisten?.();
    };
  }, [actionsRef, readRef, rootRef]);
}
