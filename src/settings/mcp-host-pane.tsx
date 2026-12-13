import { useCallback, useEffect, useReducer } from "react";
import { invoke } from "@tauri-apps/api/core";
import { writeText } from "@tauri-apps/plugin-clipboard-manager";
import { useLingui } from "@lingui/react/macro";
import { confirmAction, toMessage } from "../app-utils";
import { McpHostSection, type McpHostAction, type McpHostState } from "./mcp-host-section";
import { showError } from "../app/notify";
import { subscribeTauriEvent } from "../app/effect-helpers";

const replaceState = (_: McpHostState | null, next: McpHostState) => next;

/**
 * The classic app's MCP host, as the shared section draws it. The host switch
 * is a file in the app's data folder that `lattice-mcp-bridge setup` also
 * writes (`src-tauri/lattice-mcp/src/hostfile.rs`), so the state is read from
 * Rust and re-read whenever the host reports a change.
 */
function useMcpHostState(): McpHostState | null {
  const [state, setState] = useReducer(replaceState, null);
  useEffect(() => {
    let active = true;
    const read = () => invoke<McpHostState>("mcp_host_state").then((next) => {
      if (active) setState(next);
    }, () => undefined);
    void read();
    const unsubscribe = subscribeTauriEvent<unknown>("mcp-host-changed", () => void read());
    return () => {
      active = false;
      unsubscribe();
    };
  }, []);
  return state;
}

/**
 * Carries out one of the section's actions; `confirmOn` asks before the host
 * is turned on. Outside the component because the React Compiler skips a
 * function whose try block holds a conditional.
 */
async function runAction(action: McpHostAction, confirmOn: () => Promise<boolean>) {
  try {
    if (action.kind === "open-log") {
      await invoke("open_app_log_dir");
      return;
    }
    // Off at once; on only once the writer agrees.
    if (action.kind === "switch" && action.on && !await confirmOn()) return;
    const copied = await invoke<string | null>("mcp_host_act", { action });
    if (action.kind === "copy" && copied) await writeText(copied);
  } catch (reason) {
    showError(toMessage(reason));
  }
}

export function McpHostPane({ compact, reveal }: { compact?: boolean; reveal?: { row: string } | null }) {
  const { t } = useLingui();
  const state = useMcpHostState();
  const onAction = useCallback((action: McpHostAction) => {
    void runAction(action, () => confirmAction({
      title: t`Turn on the Lattice MCP host?`,
      message: t`A program you run on this computer can then read the projects open in Lattice: their files, annotations and open documents, and for the project on screen what you select, the build’s diagnostics and the compiled PDF’s page. It can write text files in them, open a file at a line and change the bibliography through Lattice’s citation tools. It cannot reach a project that is not open, or Overleaf. Several programs can be connected at once, each listed in the title bar, and every call is logged.`,
      confirmLabel: t`Turn it on`,
    }));
  }, [t]);
  if (!state) return null;
  return <McpHostSection state={state} onAction={onAction} compact={compact} reveal={reveal} classic />;
}
