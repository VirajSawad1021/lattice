import { useCallback } from "react";
import { invoke } from "@tauri-apps/api/core";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { toMessage } from "../app-utils";
import { browserRuntimeDetached } from "../platform/browser-runtime";
import { showError } from "./notify";

export type WorkspaceHandoffDeps = {
  browserHosted: boolean;
  holdWindow: <T>(refused: T, task: () => Promise<T>) => Promise<T>;
  startProjectTransition: () => Promise<boolean>;
  cancelProjectTransition: () => void;
  setMovingWorkspace: (moving: boolean) => void;
};

/**
 * Hands the current workspace between a native Lattice window and a browser
 * tab ("Open in browser" / "Open in Lattice app").
 */
export function useWorkspaceHandoff({
  browserHosted, holdWindow, startProjectTransition, cancelProjectTransition, setMovingWorkspace,
}: WorkspaceHandoffDeps) {
  return useCallback(() => holdWindow(undefined, async () => {
    if (browserHosted) {
      if (!await startProjectTransition()) return;
      setMovingWorkspace(true);
      const failure = await invoke("return_to_desktop").then(() => null, (reason: unknown) => reason);
      // Once the window has taken over, this page is detached and the
      // reply never arrives: that is the success case. A reply means the
      // workspace stayed in this tab.
      if (browserRuntimeDetached()) return;
      cancelProjectTransition();
      setMovingWorkspace(false);
      if (failure !== null) showError(toMessage(failure));
      return;
    }
    // A native window closes, and the tab starts relaying only once it
    // has, so the two never edit together. Claim the switch meanwhile.
    if (!await startProjectTransition()) return;
    setMovingWorkspace(true);
    try {
      await invoke("open_in_browser");
    } catch (reason) {
      cancelProjectTransition();
      setMovingWorkspace(false);
      showError(toMessage(reason));
      return;
    }
    await getCurrentWindow().close();
  }), [browserHosted, cancelProjectTransition, holdWindow, setMovingWorkspace, startProjectTransition]);
}
