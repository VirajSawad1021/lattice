import { useEffect, useSyncExternalStore } from "react";
import type { Extension } from "@codemirror/state";
import { isPythonPath, NO_SNAPSHOT, pythonHelpFor, type PythonHelp, type PythonHelpSnapshot } from "./python-help";

const NONE: readonly Extension[] = [];
const noSubscription = () => () => {};

/**
 * The editor extensions that give the open file Python code help: none for a
 * file that is not Python, while the help is off in Settings, or until the
 * server is up. The extensions keep one identity until the servers restart,
 * so the editor reconfigures only then.
 */
export function usePythonHelpExtensions(
  projectRoot: string, path: string, enabled: boolean, open: (path: string) => void,
): readonly Extension[] {
  const help = enabled && projectRoot && isPythonPath(path) ? pythonHelpFor(projectRoot) : null;
  // Renders again when the servers come up or restart, which is when `extensionFor` has a new answer.
  useSyncExternalStore(help ? help.subscribe : noSubscription, help ? help.getSnapshot : () => NO_SNAPSHOT);
  useEffect(() => {
    help?.setOpener(open);
    help?.begin();
  }, [help, open]);
  return help ? help.extensionFor(path) : NONE;
}

/** Turning the help off in Settings stops its servers. */
export function useStopPythonHelpWhenOff(projectRoot: string, enabled: boolean) {
  useEffect(() => {
    if (enabled || !projectRoot) return;
    void pythonHelpFor(projectRoot).stop();
  }, [enabled, projectRoot]);
}

export function usePythonHelpStatus(projectRoot: string, enabled: boolean): { help: PythonHelp; snapshot: PythonHelpSnapshot } | null {
  const help = enabled && projectRoot ? pythonHelpFor(projectRoot) : null;
  const snapshot = useSyncExternalStore(help ? help.subscribe : noSubscription, help ? help.getSnapshot : () => NO_SNAPSHOT);
  return help ? { help, snapshot } : null;
}
