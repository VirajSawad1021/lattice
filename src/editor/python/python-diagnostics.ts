/**
 * The marks a Python language server draws: `ty`'s type errors and Ruff's
 * lint, through the classic editor's own lint (its underlines, gutter and
 * hover card).
 *
 * `@codemirror/lsp-client`'s `serverDiagnostics` writes the lint state
 * directly, which the editor's other lint sources erase on their next run, and
 * it knows one server. These marks are kept in a field of their own that a
 * lint source reads back, so every source's run keeps them, and each server's
 * list replaces only its own.
 */
import { linter, type Diagnostic } from "@codemirror/lint";
import { LSPPlugin, type LSPClientExtension } from "@codemirror/lsp-client";
import { StateEffect, StateField } from "@codemirror/state";
import { ViewPlugin, type ViewUpdate } from "@codemirror/view";
import { FROM_RUFF } from "./lsp-pair";
import type { LspDiagnostic, LspPublishDiagnostics } from "./lsp-types";

type Marks = { ty: Diagnostic[]; ruff: Diagnostic[] };
type Server = keyof Marks;

const setMarks = StateEffect.define<{ server: Server; marks: Diagnostic[] }>();

const pythonMarks = StateField.define<Marks>({
  create: () => ({ ty: [], ruff: [] }),
  update(value, transaction) {
    let marks = value;
    if (transaction.docChanged) {
      // The server's answer comes after the edit that prompted it; until
      // then each mark follows its text.
      const follow = (list: Diagnostic[]) => list
        .map((mark) => ({ ...mark, from: transaction.changes.mapPos(mark.from, 1), to: transaction.changes.mapPos(mark.to, -1) }))
        .filter((mark) => mark.from <= mark.to);
      marks = { ty: follow(marks.ty), ruff: follow(marks.ruff) };
    }
    for (const effect of transaction.effects) {
      if (effect.is(setMarks)) marks = { ...marks, [effect.value.server]: effect.value.marks };
    }
    return marks;
  },
});

const SEVERITIES = ["error", "error", "warning", "info", "info"] as const;

/** A server's diagnostic as a lint mark in the document the server judged; null when its range is outside it. */
function markOf(item: LspDiagnostic, plugin: LSPPlugin): Diagnostic | null {
  const length = plugin.view.state.doc.length;
  const from = plugin.unsyncedChanges.mapPos(plugin.fromPosition(item.range.start, plugin.syncedDoc));
  const to = plugin.unsyncedChanges.mapPos(plugin.fromPosition(item.range.end, plugin.syncedDoc));
  if (from > length) return null;
  return {
    from,
    to: Math.min(Math.max(to, from), length),
    severity: SEVERITIES[item.severity ?? 1] ?? "error",
    message: item.message,
    source: [item.source, item.code].filter((part) => part !== undefined && part !== "").join(" ") || undefined,
  };
}

/** Pushes the edits made since the last sync to the server, so its marks follow the text without a request to carry them. */
const autoSync = ViewPlugin.fromClass(class {
  pending: ReturnType<typeof setTimeout> | undefined;
  update(update: ViewUpdate) {
    if (!update.docChanged) return;
    clearTimeout(this.pending);
    this.pending = setTimeout(() => {
      this.pending = undefined;
      LSPPlugin.get(update.view)?.client.sync();
    }, 400);
  }
  destroy() {
    clearTimeout(this.pending);
  }
});

export function pythonDiagnostics(): LSPClientExtension {
  return {
    clientCapabilities: { textDocument: { publishDiagnostics: { versionSupport: true } } },
    notificationHandlers: {
      "textDocument/publishDiagnostics": (client, params: LspPublishDiagnostics & { [FROM_RUFF]?: boolean }) => {
        const file = client.workspace.getFile(params.uri);
        if (!file) return true;
        // An answer for a text the file no longer has would mark the wrong words.
        if (params.version != null && params.version !== file.version) return true;
        const view = file.getView();
        const plugin = view && LSPPlugin.get(view);
        if (!view || !plugin) return true;
        const marks = params.diagnostics.flatMap((item) => markOf(item, plugin) ?? []);
        view.dispatch({ effects: setMarks.of({ server: params[FROM_RUFF] ? "ruff" : "ty", marks }) });
        return true;
      },
    },
    editorExtension: [
      pythonMarks,
      autoSync,
      linter((view) => {
        const { ty, ruff } = view.state.field(pythonMarks);
        return [...ty, ...ruff];
      }, {
        delay: 150,
        // forceLinting only reruns a pass a document change already scheduled, so a mark that arrives on its own asks for one here.
        needsRefresh: (update) => update.transactions.some((transaction) => transaction.effects.some((effect) => effect.is(setMarks))),
      }),
    ],
  };
}
