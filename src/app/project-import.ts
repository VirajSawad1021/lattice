import { readImage } from "@tauri-apps/plugin-clipboard-manager";
import { rgbaImageToPngBase64 } from "../editor/insert/clipboard-image";

/** What an import does with a name the target folder already has (see `NameConflict` in imports.rs). */
export type NameConflict = "keepBoth" | "replace" | "skip";

/** `import_project_files`' answer; `conflicts` is only filled when it was asked without a policy. */
export type ProjectImport = {
  conflicts: string[];
  files: { path: string; kind: string }[];
  /** The top-level files and folders that landed. */
  entries: string[];
  skipped: string[];
};

/** An import waiting for one answer about the names its target already has; `null` cancels it. */
export type ImportConflictRequest = {
  names: string[];
  targetDirectory: string;
  answer: (choice: NameConflict | null) => void;
};

/** Read the image on the system clipboard as PNG bytes. */
export async function readClipboardPng() {
  const image = await readImage();
  const size = await image.size();
  return { base64: await rgbaImageToPngBase64(await image.rgba(), size.width, size.height), type: "image/png" };
}

/**
 * The document an editor-saved image is recorded against (lattice-core's
 * `editor_images.rs`), or nothing: only Markdown files take part, and the
 * tree's own imports never do.
 */
export const recordedDocument = (path: string): { document?: string } => (
  /\.md$/i.test(path) ? { document: path } : {}
);

/** A text document whose figure paths are relative to its own folder, so a move rewrites them. */
export const isMovableDocument = (path: string) => /\.(?:tex|md)$/i.test(path);
