import { useEffect, useLayoutEffect, useReducer, useRef } from "react";
import { Check } from "lucide-react";
import { useLingui } from "@lingui/react/macro";
import { Button } from "../components/ui/button";
import { InlineMessage } from "../components/ui/inline-message";
import { SettingsGroup, SettingsRow } from "../components/ui/settings-row";
import { SwitchField } from "../components/ui/switch-field";
import { prefersReducedMotion } from "../lib/reduced-motion";
import { hostErrorText } from "../platform/host-error-text";
import "./mcp-host-section.css";

/** One agent found on this computer. */
export type McpAgent = {
  id: string;
  name: string;
  /** `elsewhere`: Lattice is registered, but with a path that no longer leads to this app. */
  status: "connected" | "not-connected" | "elsewhere";
  /** Connected in this session, and an app that is already open reads its servers only at its next start. */
  restart: boolean;
  /** Its Connect or Remove is running. */
  busy: boolean;
  error: string | null;
};

/** The MCP host as the GPUI app reports it (`agent:mcp-host`). */
export type McpHostState = {
  /** The build can open a local socket (a Unix socket, or a named pipe on Windows). */
  supported: boolean;
  on: boolean;
  /** This session's socket, while the host listens. */
  socket: string | null;
  /** The path an agent that is not in the list takes as its command. */
  bridge: string | null;
  /** The same program as an agent inside WSL runs it; null away from Windows. */
  wslBridge?: string | null;
  /** The agents found; null while the app is still looking. */
  agents: McpAgent[] | null;
};

export type McpHostAction =
  | { kind: "switch"; on: boolean }
  | { kind: "copy"; what: "socket" | "bridge" | "entry" }
  | { kind: "connect"; agent: string }
  | { kind: "remove"; agent: string }
  | { kind: "connect-all" }
  | { kind: "rescan" }
  | { kind: "open-log" };

/** As `CopyButton`: the check shows this long. */
const COPIED_MS = 1600;

const setCopiedState = (_: boolean, copied: boolean) => copied;

/**
 * A Copy button whose clipboard write is the app's (it owns the socket and
 * the command), so it only shows the answer: a green check and "Copied" for
 * a moment. Both labels size the button, so it does not change width.
 */
function CopyAction(props: { onCopy: () => void }) {
  const { t } = useLingui();
  const [copied, setCopied] = useReducer(setCopiedState, false);
  const timer = useRef<number | null>(null);
  useEffect(() => () => {
    if (timer.current !== null) window.clearTimeout(timer.current);
  }, []);
  return (
    <Button
      size="compact"
      data-copy-state={copied ? "copied" : "idle"}
      onClick={() => {
        props.onCopy();
        setCopied(true);
        if (timer.current !== null) window.clearTimeout(timer.current);
        timer.current = window.setTimeout(() => {
          setCopied(false);
          timer.current = null;
        }, COPIED_MS);
      }}
    >
      <span className="mcp-host-copy">
        <span className="mcp-host-copy-mark" aria-hidden="true">
          {copied ? <Check size={13} /> : null}
        </span>
        <span className="mcp-host-copy-labels">
          <span className="mcp-host-copy-size">{t`Copy`}</span>
          <span className="mcp-host-copy-size">{t`Copied`}</span>
          <span className="mcp-host-copy-shown">{copied ? t`Copied` : t`Copy`}</span>
        </span>
      </span>
    </Button>
  );
}

/**
 * Settings › Agent › MCP's "Use your agents with Lattice" section, under
 * Synara's connections. It is drawn in the same page as the connections so
 * the two scroll as one: drawn natively beside the page, it could only sit
 * pinned under it. The app owns everything it shows and does (the setting,
 * the socket, the confirm before the host turns on), so the section only
 * reports what was pressed.
 */
export function McpHostSection(props: {
  state: McpHostState;
  onAction: (action: McpHostAction) => void;
  /** Settings' compact insets, as the page above the section takes them. */
  compact?: boolean;
  /** The classic app hosts a smaller tool set: no annotation notes, replies, questions or proposals. */
  classic?: boolean;
  /** A row Settings search opened, to bring into view and wash once. */
  reveal?: { row: string } | null;
  onRevealed?: (reveal: { row: string }) => void;
}) {
  const { t } = useLingui();
  const { state, onAction, reveal, onRevealed, classic = false } = props;
  const on = state.on && state.supported;
  const agents = state.agents;
  const agentNote = (agent: McpAgent): string => {
    if (agent.error) return hostErrorText(agent.error);
    if (agent.busy) return t`Working…`;
    if (agent.status === "elsewhere") return t`Registered with a path that no longer leads to this Lattice. Fix registers it again.`;
    if (agent.status === "connected") return agent.restart ? t`Connected. Restart ${agent.name} for it to take effect.` : t`Connected.`;
    return t`Not connected.`;
  };
  const sectionRef = useRef<HTMLElement>(null);
  // As the Tauri dialog reveals a search result (`settings-dialog.tsx`), but
  // without taking the keyboard: GPUI's search keeps it, as it does for the
  // app's native rows.
  useLayoutEffect(() => {
    if (!reveal) return;
    const frame = window.requestAnimationFrame(() => {
      const row = sectionRef.current?.querySelector<HTMLElement>(`[data-setting="${CSS.escape(reveal.row)}"]`);
      if (!row) return;
      row.scrollIntoView({ block: "center", behavior: prefersReducedMotion() ? "auto" : "smooth" });
      // Restarted on every reveal, even of the same row twice.
      row.removeAttribute("data-setting-revealed");
      void row.offsetWidth;
      row.setAttribute("data-setting-revealed", "");
      onRevealed?.(reveal);
    });
    return () => window.cancelAnimationFrame(frame);
  }, [reveal, onRevealed]);
  return (
    <section
      ref={sectionRef}
      className="settings-section mcp-host-section"
      data-compact={props.compact ?? false}
      aria-labelledby="mcp-host-title"
    >
      <h3 id="mcp-host-title" className="ui-settings-group-title">{t`Use your agents with Lattice`}</h3>
      <p className="mcp-host-summary">{classic
        ? t`A connected agent works in the projects open in Lattice: it reads their files, annotations, the selection and the build’s diagnostics, and writes files in them. Lattice connects it for every folder, and again after Lattice restarts.`
        : t`A connected agent works in the projects open in Lattice: it reads their files, annotations, the selection and the build’s diagnostics, writes files in them and adds notes. Lattice connects it for every folder, and again after Lattice restarts.`}</p>
      <SettingsGroup>
        {state.supported && (
          <SettingsRow
            data-setting="mcp-agents"
            aria-busy={agents === null}
            label={t`Agents on this computer`}
            description={agents === null
              ? t`Looking…`
              : agents.length === 0
                ? t`None of the agents Lattice knows were found.`
                : t`${agents.length} found.`}
          >
            <Button size="compact" onClick={() => onAction({ kind: "rescan" })}>{t`Look again`}</Button>
            {agents !== null && agents.some((agent) => agent.status !== "connected") && (
              <Button
                size="compact"
                variant="primary"
                disabled={agents.some((agent) => agent.busy)}
                onClick={() => onAction({ kind: "connect-all" })}
              >{t`Connect all`}</Button>
            )}
          </SettingsRow>
        )}
        {state.supported && (agents ?? []).map((agent) => (
          <SettingsRow
            key={agent.id}
            data-setting={`mcp-agent-${agent.id}`}
            label={agent.name}
            description={agentNote(agent)}
          >
            {agent.status === "connected"
              ? <Button size="compact" disabled={agent.busy} onClick={() => onAction({ kind: "remove", agent: agent.id })}>{t`Remove`}</Button>
              : (
                <Button
                  size="compact"
                  variant="primary"
                  disabled={agent.busy}
                  onClick={() => onAction({ kind: "connect", agent: agent.id })}
                >{agent.status === "elsewhere" ? t`Fix` : t`Connect`}</Button>
              )}
          </SettingsRow>
        ))}
        {state.bridge && (
          <SettingsRow
            data-setting="mcp-other-agent"
            label={t`Another agent`}
            description={<>
              {t`Give it this as its MCP server command, with no arguments, or paste it as a JSON entry.`}
              <span className="mcp-host-command">{state.bridge}</span>
              {state.wslBridge && (
                <>
                  {t`Inside WSL, use this path instead.`}
                  <span className="mcp-host-command">{state.wslBridge}</span>
                </>
              )}
            </>}
          >
            <CopyAction onCopy={() => onAction({ kind: "copy", what: "bridge" })} />
            <Button size="compact" onClick={() => onAction({ kind: "copy", what: "entry" })}>{t`Copy as JSON`}</Button>
          </SettingsRow>
        )}
        <SwitchField
          data-setting="mcp-host"
          label={t`MCP host`}
          description={on
            ? t`On. Connected agents reach the projects open in Lattice while Lattice runs. Turn it off to disconnect them all at once.`
            : t`Off. Connecting an agent turns it on; until then Lattice listens for no one.`}
          checked={on}
          disabled={!state.supported}
          onChange={(next) => onAction({ kind: "switch", on: next })}
        />
        {!state.supported && (
          <InlineMessage className="mcp-host-joined">
            {t`The MCP host runs where Lattice can open a local socket: macOS, Linux and Windows. This build has no way to open one.`}
          </InlineMessage>
        )}
        {state.socket && (
          <SettingsRow
            data-setting="mcp-socket"
            label={t`Socket`}
            description={t`This session’s socket, with the token in its name. A client presents the token before Lattice hears anything it asks.`}
          >
            <CopyAction onCopy={() => onAction({ kind: "copy", what: "socket" })} />
          </SettingsRow>
        )}
        {state.socket && (
          <SettingsRow
            data-setting="mcp-log"
            label={t`Log`}
            description={t`Every call is logged with its tool and the path it touched.`}
          >
            <Button size="compact" onClick={() => onAction({ kind: "open-log" })}>{t`Open log`}</Button>
          </SettingsRow>
        )}
        <InlineMessage>
          {classic
            ? t`A client gains Lattice’s own tools: the open projects’ files and documents, the caret and selection, the annotations, the build’s diagnostics, the compiled PDF’s page, and the bibliography Lattice verifies. It can write text files in an open project, create and edit boards and sheets, and open a file at a line; it cannot reach a project that is not open, add to the annotations, or reach a slide or Overleaf.`
            : t`A client gains Lattice’s own tools: the open projects’ files and documents, the caret and selection, the annotations, the build’s diagnostics, the compiled PDF’s page, and the bibliography Lattice verifies. It can write text files in an open project, add notes, replies, questions and proposals to its annotations under its own name, and open a file at a line; it cannot reach a project that is not open, the bibliography’s file, a figure, a slide or Overleaf.`}
        </InlineMessage>
        {state.supported && (
          <InlineMessage>
            {t`In Lattice’s terminal, lattice-mcp-bridge setup does the same for every agent found.`}
          </InlineMessage>
        )}
      </SettingsGroup>
    </section>
  );
}
