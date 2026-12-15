import { useCallback, useEffect, useMemo, useReducer, type RefObject } from "react";
import type { PendingOpenConfirmation, ProjectSnapshot } from "../app-types";
import type { OpenFolderConfirmChoice, OpenFolderConfirmRequest } from "../project/open-folder-confirm-dialog";
import { listenInThisWindow } from "./window-events";

export type OpenFolderConfirmDeps = {
  projectRef: RefObject<ProjectSnapshot | null>;
  openDocument: (path: string) => Promise<unknown>;
  chooseExisting: (inThisWindow?: boolean) => Promise<void>;
  openWindow: (
    path: string,
    here?: (path: string) => Promise<unknown>,
    initialFile?: string | null,
  ) => Promise<string | null>;
  openInThisWindow: (
    path: string,
    onError?: () => void,
    initialFile?: string | null,
  ) => Promise<boolean>;
};

/**
 * Manages the loose/shared-folder open confirmation prompt shown when a user
 * double-clicks a `.tex` file directly inside Home, Desktop, Downloads,
 * Documents, a drive root, or a system temporary folder.
 */
export function useOpenFolderConfirm(deps: OpenFolderConfirmDeps) {
  const [pending, setPending] = useReducer(
    (_: PendingOpenConfirmation | null, next: PendingOpenConfirmation | null) => next,
    null,
  );
  const { projectRef, openDocument, chooseExisting, openWindow, openInThisWindow } = deps;

  useEffect(() => {
    let disposed = false;
    let unlisten: (() => void) | null = null;
    void listenInThisWindow<PendingOpenConfirmation>("open-target-confirm", ({ payload }) => {
      setPending(payload);
    }).then((stop) => {
      if (disposed) stop();
      else unlisten = stop;
    });
    return () => {
      disposed = true;
      unlisten?.();
    };
  }, []);

  const answer = useCallback((choice: OpenFolderConfirmChoice) => {
    const target = pending;
    setPending(null);
    if (!target || choice === "cancel") return;
    if (choice === "choose") {
      void chooseExisting(false);
      return;
    }
    void (async () => {
      const currentRoot = projectRef.current?.root;
      if (currentRoot) {
        if (currentRoot === target.projectRoot) {
          if (target.file) await openDocument(target.file);
          return;
        }
        await openWindow(target.projectRoot, openInThisWindow, target.file);
        return;
      }
      // Route through `openInThisWindow` so `project_shown_elsewhere` still
      // raises any other window already showing this folder.
      await openInThisWindow(target.projectRoot, undefined, target.file);
    })();
  }, [chooseExisting, openDocument, openInThisWindow, openWindow, pending, projectRef]);

  const request = useMemo<OpenFolderConfirmRequest | null>(
    () => (pending ? { pending, answer } : null),
    [answer, pending],
  );

  return { request, setPending };
}
