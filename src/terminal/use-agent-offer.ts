import { useCallback, useEffect, useReducer } from "react";
import { invoke } from "@tauri-apps/api/core";
import { hostPlatform } from "../platform/host-platform";
import { terminals } from "./terminal-window";

/** Half-second looks at the agent's row before the offer gives up on it. */
const CONNECT_PATIENCE_TRIES = 120;

type Offer = { key: number; id: string; name: string; state: "ask" | "working" | "done" | "failed" };

type OfferAction =
  | { kind: "found"; offer: Offer }
  /** The terminal's agent quit: an offer it was still asking about goes with it. */
  | { kind: "gone"; key: number }
  /** A connection the offer started moved on; a later offer for another agent keeps its own state. */
  | { kind: "progress"; key: number; id: string; state: "working" | "done" | "failed" }
  | { kind: "dismiss" };

function reduceOffer(current: Offer | null, action: OfferAction): Offer | null {
  switch (action.kind) {
    case "found":
      return action.offer;
    case "gone":
      return current && current.key === action.key && current.state === "ask" ? null : current;
    case "progress":
      return current && current.key === action.key && current.id === action.id ? { ...current, state: action.state } : current;
    case "dismiss":
      return null;
  }
}

/**
 * An agent that just started in the terminal in front and is not connected
 * to Lattice, offered a connection once per agent (`mcp_host_agent_offer`).
 * Linux only: it names the terminal's foreground program reliably. Windows
 * reports the shell's child, which is `node` or a launcher for most agents,
 * so no offer is made there rather than a wrong one.
 */
export function useAgentOffer(activeKey: number | null) {
  const [offer, dispatch] = useReducer(reduceOffer, null);
  useEffect(() => {
    if (hostPlatform() !== "linux" || activeKey === null) return;
    let disposed = false;
    const look = async () => {
      const [command] = await terminals.running([activeKey]);
      if (disposed) return;
      if (!command) {
        dispatch({ kind: "gone", key: activeKey });
        return;
      }
      const found = await invoke<{ id: string; name: string } | null>("mcp_host_agent_offer", { command }).catch(() => null);
      if (!disposed && found) dispatch({ kind: "found", offer: { key: activeKey, ...found, state: "ask" } });
    };
    const timer = window.setInterval(() => void look(), 1000);
    return () => {
      disposed = true;
      window.clearInterval(timer);
    };
  }, [activeKey]);
  const connect = useCallback(() => {
    if (!offer) return;
    const { key, id } = offer;
    const settle = (state: "done" | "failed") => dispatch({ kind: "progress", key, id, state });
    dispatch({ kind: "progress", key, id, state: "working" });
    // The press only starts the connection (it runs in the background), so
    // the line says done once the agent's row reads connected, not when the press returns.
    void invoke("mcp_host_act", { action: { kind: "connect", agent: id } }).then(async () => {
      for (let tries = 0; tries < CONNECT_PATIENCE_TRIES; tries += 1) {
        await new Promise((resolve) => window.setTimeout(resolve, 500));
        const state = await invoke<{ agents: Array<{ id: string; status: string; busy: boolean; error: string | null }> | null }>("mcp_host_state").catch(() => null);
        const row = state?.agents?.find((agent) => agent.id === id);
        if (!row || row.busy) continue;
        return settle(row.error || row.status !== "connected" ? "failed" : "done");
      }
      settle("failed");
    }, () => settle("failed"));
  }, [offer]);
  const dismiss = useCallback(() => dispatch({ kind: "dismiss" }), []);
  return { offer: offer && offer.key === activeKey ? offer : null, connect, dismiss };
}
