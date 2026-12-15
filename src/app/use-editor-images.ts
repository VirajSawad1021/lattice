import { useEffect, useRef, type RefObject } from "react";
import { invoke } from "@tauri-apps/api/core";
import type { OpenDocuments } from "./use-open-documents";

/** What `tidy_editor_images` did (lattice-core's `editor_images.rs` `Report`). */
type EditorImageReport = { held: string[]; restored: string[]; removed: string[]; kept: string[] };

/** After the text stops changing, as long as it takes to be sure it is not mid-edit. */
const HOLD_DELAY_MS = 500;
type Scope = { onlyDocumentsUnder?: string; openDocuments?: string[]; afterClose?: boolean };

const tidy = (projectRoot: string, pass: "hold" | "settle", buffers: string[], scope: Scope = {}) => (
  invoke<EditorImageReport>("tidy_editor_images", { projectRoot, pass, buffers, scope })
);

/**
 * The window is leaving `projectRoot` for another project: send the images
 * nothing mentions to the Trash while the backend still has it open (it
 * refuses a project the window has left). The caller has waited out any
 * Overleaf sync.
 */
export const settleImagesBeforeLeaving = (projectRoot: string, buffer: string) => (
  tidy(projectRoot, "settle", [buffer], { afterClose: true }).catch(() => undefined)
);

/**
 * Looks after the images the Markdown editor saved into the project: once
 * nothing mentions one, lattice-core moves it out of the tree (and back when
 * the text mentions it again), and sends it to the Trash when the document or
 * the project closes. See `project/editor_images.rs`; the native app does the
 * same through the same calls.
 *
 * Only the document in front has a buffer here: every other open file was
 * saved when it left the front.
 */
export function useEditorImages(
  projectRoot: string | undefined,
  { text, tabs, live: { text: textRef, file: activeFileRef } }: Pick<OpenDocuments, "text" | "tabs" | "live">,
  overleafSyncingRef: RefObject<boolean>,
  refreshProject: () => Promise<unknown>,
) {
  const refreshRef = useRef(refreshProject);

  const run = (pass: "hold" | "settle", root: string, scope: Scope = {}) => tidy(root, pass, [textRef.current], scope)
    .then((report) => {
      if (report.held.length + report.restored.length + report.removed.length > 0) return refreshRef.current();
      return undefined;
    })
    .catch(() => undefined);
  const runRef = useRef(run);
  // Declared before the effects below so each sees the latest closures.
  useEffect(() => {
    refreshRef.current = refreshProject;
    runRef.current = run;
  });

  // Opening a project settles what an earlier run left behind (a crash, an
  // image saved but never inserted); a project linked to Overleaf waits for
  // the sweep at a close.
  useEffect(() => {
    if (projectRoot) void runRef.current("settle", projectRoot);
  }, [projectRoot]);

  useEffect(() => {
    if (!projectRoot) return undefined;
    const timer = setTimeout(() => { void runRef.current("hold", projectRoot, { openDocuments: [activeFileRef.current] }); }, HOLD_DELAY_MS);
    return () => clearTimeout(timer);
  }, [activeFileRef, projectRoot, text]);

  // A document that left the tabs is closed: settle its images, unless an
  // Overleaf sync is running (the next close sweeps them). A project switch
  // empties the tabs too, but the switch already settled the outgoing project.
  const openTabs = useRef({ root: projectRoot, tabs });
  useEffect(() => {
    const before = openTabs.current;
    openTabs.current = { root: projectRoot, tabs };
    if (!projectRoot || before.root !== projectRoot || overleafSyncingRef.current) return;
    const closed = before.tabs.filter((tab) => !tabs.includes(tab));
    for (const tab of closed) void runRef.current("settle", projectRoot, { onlyDocumentsUnder: tab, afterClose: true });
  }, [overleafSyncingRef, projectRoot, tabs]);

  /** The open buffer, unless `path` (a file or a folder) holds the document it belongs to. */
  const bufferOutside = (path: string) => {
    const open = activeFileRef.current;
    return open === path || open.startsWith(`${path}/`) ? [] : [textRef.current];
  };

  /** How many saved images deleting `paths` would leave unmentioned, for the confirmation. */
  const countLeavingImages = async (paths: string[]) => {
    let count = 0;
    for (const path of paths) {
      const images = await invoke<string[]>("editor_images_leaving_with", {
        projectRoot, path, buffers: bufferOutside(path),
      }).catch(() => []);
      count += images.length;
    }
    return count;
  };

  /** After `paths` were deleted: their images go with them unless something else mentions them. */
  const settleImagesOf = async (paths: string[]) => {
    if (!projectRoot) return;
    for (const path of paths) {
      await invoke("tidy_editor_images", {
        projectRoot, pass: "settle", buffers: bufferOutside(path), scope: { onlyDocumentsUnder: path },
      }).catch(() => undefined);
    }
    await refreshRef.current();
  };

  return { countLeavingImages, settleImagesOf };
}
