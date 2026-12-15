/**
 * The few Language Server Protocol shapes the Python help reads. The full set
 * lives in `vscode-languageserver-protocol`, which `@codemirror/lsp-client`
 * depends on but the app does not.
 */
type LspPosition = { line: number; character: number };
type LspRange = { start: LspPosition; end: LspPosition };

/** 1 error, 2 warning, 3 information, 4 hint. */
type LspSeverity = 1 | 2 | 3 | 4;

export type LspDiagnostic = {
  range: LspRange;
  severity?: LspSeverity;
  code?: string | number;
  source?: string;
  message: string;
};

export type LspPublishDiagnostics = {
  uri: string;
  version?: number | null;
  diagnostics: LspDiagnostic[];
};

export type LspTextEdit = { range: LspRange; newText: string };
