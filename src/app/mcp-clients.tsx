import { useCallback, useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { Plug } from "lucide-react";
import { useLingui } from "@lingui/react/macro";
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuLabel, DropdownMenuSeparator, DropdownMenuTrigger } from "../components/ui/dropdown-menu";
import { IconButton } from "../components/ui/icon-button";

type Client = { id: number; name: string };

/**
 * The programs connected to Lattice's MCP host, in the title bar. Shown only
 * while at least one is connected: it is how the writer sees that an outside
 * agent is reading and writing the project, and how they cut one off without
 * turning the host off.
 */
export function McpClients({ onConnectAnother }: { onConnectAnother: () => void }) {
  const { t } = useLingui();
  const [clients, setClients] = useState<Client[]>([]);
  useEffect(() => {
    let disposed = false;
    let unlisten: (() => void) | null = null;
    const read = () => invoke<Client[]>("mcp_host_clients").then((next) => {
      if (!disposed) setClients(Array.isArray(next) ? next : []);
    }, () => undefined);
    void read();
    void listen("mcp-host-changed", () => void read()).then((stop) => {
      if (disposed) stop();
      else unlisten = stop;
    });
    return () => {
      disposed = true;
      unlisten?.();
    };
  }, []);
  const disconnect = useCallback((id: number) => void invoke("mcp_host_disconnect", { id }), []);
  if (clients.length === 0) return null;
  const only = clients.length === 1 ? clients[0] : null;
  const count = clients.length;
  const tooltip = only ? only.name : t`${count} programs connected`;
  return (
    <DropdownMenu modal={false}>
      <DropdownMenuTrigger asChild>
        <IconButton label={t`Connected programs`} tooltip={tooltip} data-window-drag-exclude>
          <Plug size={14} aria-hidden="true" />
        </IconButton>
      </DropdownMenuTrigger>
      <DropdownMenuContent align="end">
        <DropdownMenuLabel>{t`Programs connected to Lattice`}</DropdownMenuLabel>
        {clients.map((client) => {
          const name = client.name;
          return (
            <DropdownMenuItem key={client.id} onSelect={() => disconnect(client.id)}>
              {t`Disconnect ${name}`}
            </DropdownMenuItem>
          );
        })}
        <DropdownMenuSeparator />
        <DropdownMenuItem onSelect={onConnectAnother}>{t`Connect another agent…`}</DropdownMenuItem>
      </DropdownMenuContent>
    </DropdownMenu>
  );
}
