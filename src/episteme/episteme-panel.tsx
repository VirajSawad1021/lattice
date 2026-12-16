import { useCallback, useEffect, useReducer } from "react";
import { useLingui } from "@lingui/react/macro";
import { openUrl } from "@tauri-apps/plugin-opener";
import { ExternalLink, FlaskConical, Play, RefreshCw, ShieldCheck } from "lucide-react";
import { toMessage } from "../app-utils";
import { Button } from "../components/ui/button";
import { PanelHeader } from "../components/ui/panel-header";
import { ResizableDrawer } from "../components/ui/resizable-drawer";
import { SegmentedControl } from "../components/ui/segmented-control";
import {
  epistemeTabUrl,
  getEpistemeStatus,
  startEpisteme,
  type EpistemeStatus,
  type EpistemeTab,
} from "./episteme-client";

type PanelState = {
  tab: EpistemeTab;
  status: EpistemeStatus | null;
  busy: boolean;
  error: string | null;
};

type PanelAction =
  | { type: "tab"; tab: EpistemeTab }
  | { type: "connecting" }
  | { type: "connected"; status: EpistemeStatus }
  | { type: "failed"; error: string };

function panelReducer(state: PanelState, action: PanelAction): PanelState {
  switch (action.type) {
    case "tab":
      return { ...state, tab: action.tab };
    case "connecting":
      return { ...state, busy: true, error: null };
    case "connected":
      return { ...state, busy: false, error: null, status: action.status };
    case "failed":
      return { ...state, busy: false, error: action.error };
  }
}

export function EpistemePanel(props: {
  projectRoot: string;
  onClose: () => void;
  onVerifyClaims: () => Promise<void>;
}) {
  const { t } = useLingui();
  const [state, dispatch] = useReducer(panelReducer, {
    tab: "chat",
    status: null,
    busy: false,
    error: null,
  });
  const { tab, status, busy, error } = state;

  const connect = useCallback(async (forceStart: boolean) => {
    dispatch({ type: "connecting" });
    try {
      const current = await getEpistemeStatus();
      const sameRoot = current.running && current.workspaceRoot?.toLowerCase() === props.projectRoot.toLowerCase();
      const resolved = sameRoot && !forceStart ? current : await startEpisteme(props.projectRoot);
      dispatch({ type: "connected", status: resolved });
    } catch (reason) {
      dispatch({ type: "failed", error: toMessage(reason) });
    }
  }, [props.projectRoot]);

  useEffect(() => {
    void connect(false);
  }, [connect]);

  const iframeUrl = epistemeTabUrl(status, tab);

  return (
    <ResizableDrawer className="episteme-drawer" onClose={props.onClose}>
      <PanelHeader
        className="drawer-header"
        icon={<FlaskConical size={16} />}
        title={t`Episteme Kernel`}
        onClose={props.onClose}
      />
      <div
        style={{
          display: "flex",
          alignItems: "center",
          justifyContent: "space-between",
          gap: "8px",
          padding: "8px 12px",
          borderBottom: "1px solid var(--border-subtle, rgba(128,128,128,0.2))",
          flexWrap: "wrap",
        }}
      >
        <SegmentedControl<EpistemeTab>
          value={tab}
          onChange={(nextTab) => dispatch({ type: "tab", tab: nextTab })}
          ariaLabel={t`Episteme workspace view`}
          items={[
            { value: "chat", label: t`Chat` },
            { value: "knowledge", label: t`Knowledge` },
            { value: "experiments", label: t`Experiments` },
            { value: "compute", label: t`Compute` },
            { value: "artifacts", label: t`Artifacts` },
            { value: "gates", label: t`Gates` },
          ]}
        />
        <div style={{ display: "flex", alignItems: "center", gap: "6px" }}>
          <Button variant="secondary" size="compact" onClick={() => void props.onVerifyClaims()}>
            <ShieldCheck size={13} />
            <span>{t`Verify claims`}</span>
          </Button>
          <Button
            variant="ghost"
            size="compact"
            disabled={busy}
            onClick={() => void connect(true)}
            title={t`Start or reconnect the Episteme local kernel`}
          >
            {busy ? <RefreshCw size={13} /> : <Play size={13} />}
            <span>{status?.running ? t`Reconnect` : t`Start kernel`}</span>
          </Button>
          {iframeUrl && (
            <Button
              variant="ghost"
              size="compact"
              onClick={() => void openUrl(iframeUrl)}
              title={t`Open in browser (required for human-only gate/verdict overrides)`}
            >
              <ExternalLink size={13} />
              <span>{t`Browser`}</span>
            </Button>
          )}
        </div>
      </div>

      {error && (
        <div style={{ padding: "12px", fontSize: "12px", color: "var(--status-error, #d9534f)" }}>
          {error}
        </div>
      )}

      {iframeUrl ? (
        <iframe
          key={iframeUrl}
          src={iframeUrl}
          title={t`Episteme workspace`}
          style={{
            border: "none",
            width: "100%",
            flex: "1 1 auto",
            minHeight: "360px",
            background: "transparent",
          }}
        />
      ) : (
        <div style={{ padding: "16px", fontSize: "12px", opacity: 0.78 }}>
          {busy ? t`Starting local Episteme sidecar…` : t`Episteme kernel is not running yet.`}
        </div>
      )}

      <div
        style={{
          padding: "6px 12px",
          fontSize: "11px",
          opacity: 0.72,
          borderTop: "1px solid var(--border-subtle, rgba(128,128,128,0.2))",
        }}
      >
        {t`MCP auto-wired in .mcp.json (Claude Code, Codex, Cursor, OpenCode, and optional ResearchX/Pi).`}
      </div>
    </ResizableDrawer>
  );
}
