import { useCallback, useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { hostPlatform } from "../platform/host-platform";
import { terminals } from "./terminal-window";

/** Half-second looks at the agent's row before the offer gives up on it. */
const CONNECT_PATIENCE_TRIES = 120;

type Offer = { key: number; id: string; name: string; state: "ask" | "working" | "done" | "failed" };

/**
 * An agent that just started in the terminal in front and is not connected
 * to Lattice, offered a connection once per agent (`mcp_host_agent_offer`).
 * Linux only: it names the terminal's foreground program reliably. Windows
 * reports the shell's child, which is `node` or a launcher for most agents,
 * so no offer is made there rather than a wrong one.
 */
export function useAgentOffer(activeKey: number | null) {
  const [offer, setOffer] = useState<Offer | null>(null);
  useEffect(() => {
    if (hostPlatform() !== "linux" || activeKey === null) return;
    let disposed = false;
    const look = async () => {
      const [command] = await terminals.running([activeKey]);
      if (disposed) return;
      if (!command) {
        setOffer((current) => (current && current.key === activeKey && current.state === "ask" ? null : current));
        return;
      }
      const found = await invoke<{ id: string; name: string } | null>("mcp_host_agent_offer", { command }).catch(() => null);
      if (!disposed && found) setOffer({ key: activeKey, ...found, state: "ask" });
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
    const settle = (state: "done" | "failed") => (
      setOffer((current) => (current && current.key === key && current.id === id ? { ...current, state } : current))
    );
    setOffer({ ...offer, state: "working" });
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
  const dismiss = useCallback(() => setOffer(null), []);
  return { offer: offer && offer.key === activeKey ? offer : null, connect, dismiss };
}
