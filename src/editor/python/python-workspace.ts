import { LSPPlugin, Workspace, type LSPClient, type WorkspaceFile } from "@codemirror/lsp-client";
import type { ChangeSet, Text } from "@codemirror/state";
import type { EditorView } from "@codemirror/view";

type OpenFile = WorkspaceFile & { view: EditorView };

/** How long a jump to another file waits for its editor to appear. */
const DISPLAY_WAIT_MS = 4000;
const DISPLAY_POLL_MS = 40;

/**
 * The files the Python help follows: the ones that have an editor open. The
 * library's own workspace refuses a second editor on one file, and this app
 * parks editors and mounts a new one for the same file as tabs switch, so the
 * latest editor of a file is the one the server follows.
 */
export class PythonWorkspace extends Workspace {
  files: OpenFile[] = [];
  private versions = new Map<string, number>();

  constructor(client: LSPClient, private readonly openProjectFile: (uri: string) => Promise<boolean>) {
    super(client);
  }

  private nextVersion(uri: string): number {
    const version = (this.versions.get(uri) ?? -1) + 1;
    this.versions.set(uri, version);
    return version;
  }

  syncFiles() {
    const updates: { file: WorkspaceFile; prevDoc: Text; changes: ChangeSet }[] = [];
    for (const file of this.files) {
      const plugin = LSPPlugin.get(file.view);
      if (!plugin || plugin.unsyncedChanges.empty) continue;
      const { unsyncedChanges: changes } = plugin;
      updates.push({ file, changes, prevDoc: file.doc });
      file.doc = file.view.state.doc;
      file.version = this.nextVersion(file.uri);
      plugin.clear();
    }
    return updates;
  }

  openFile(uri: string, languageId: string, view: EditorView) {
    const known = this.getFile(uri);
    if (known) this.dropFile(uri);
    const file: OpenFile = {
      uri,
      languageId,
      version: this.nextVersion(uri),
      doc: view.state.doc,
      view,
      getView: () => view,
    };
    this.files.push(file);
    this.client.didOpen(file);
  }

  closeFile(uri: string, view: EditorView) {
    // A replaced editor closes after its successor opened.
    if (this.getFile(uri)?.getView() === view) this.dropFile(uri);
  }

  private dropFile(uri: string) {
    this.files = this.files.filter((file) => file.uri !== uri);
    this.client.didClose(uri);
  }

  /** A definition in another file: open it in the app, then wait for its editor to join the workspace. */
  async displayFile(uri: string): Promise<EditorView | null> {
    const open = this.getFile(uri);
    if (open) return open.getView();
    if (!(await this.openProjectFile(uri))) return null;
    const deadline = Date.now() + DISPLAY_WAIT_MS;
    while (Date.now() < deadline) {
      const file = this.getFile(uri);
      if (file) return file.getView();
      await new Promise((resolve) => setTimeout(resolve, DISPLAY_POLL_MS));
    }
    return null;
  }
}
