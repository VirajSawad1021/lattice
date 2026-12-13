/**
 * The Agent island's `settings` surface: Settings › Providers, MCP, Skills
 * and Usage & limits, Synara's own settings pages for the open project, as
 * the Tauri app's Settings dialog hosts them (`src/settings/settings-dialog.tsx`,
 * `synara-settings-pane.tsx`). One frame serves the four, so switching
 * between them is a message to the loaded page, never a reload.
 * The page is the dialog's content column: its scroll area here is the one
 * the Tauri dialog's page scrolls in, and the pane sizes the frame and
 * forwards its wheel to it exactly as it does there.
 *
 * MCP's page also holds the app's own MCP host section, under the
 * connections and in the same scroll area. It is the one page the app opens
 * without a project, since the section serves whatever project a window opens.
 *
 * Host to page, for `settings` (beside `main.tsx`'s protocol):
 *   agent:settings-layout { compact, section, label }  Settings' compact insets and the Synara page
 *                                            on screen (providers, integrations, skills, usage)
 *   agent:settings-target { target }         a place on Settings › Providers to reveal
 *   agent:settings-reveal { row }            a row of the app's own on a Settings page to reveal
 *   agent:mcp-host    { supported, on, socket, bridge, wslBridge, agents }  the MCP host, for MCP's section of it
 * Page to host:
 *   agent:mcp-host-action { kind, on?, what?, agent? }  a press in MCP's host section: the switch
 *                                            (`switch`, on), Copy (`copy`, socket or bridge), `connect` / `remove` (an agent), `connect-all`, `rescan`, `open-log`
 */
import { useEffect, useRef, useState } from "react";
import { useLingui } from "@lingui/react/macro";
import { ScrollArea } from "../../../src/components/ui/scroll-area";
import { EmptyState } from "../../../src/components/ui/empty-state";
import { SynaraSettingsPane } from "../../../src/settings/synara-settings-pane";
import { McpHostSection, type McpHostAction, type McpHostState } from "../../../src/settings/mcp-host-section";
import { useSynaraRuntime } from "../../../src/agent/use-synara-runtime";
import { synaraFrameUrl } from "../../../src/agent/synara-runtime";
import { host } from "../shared/host";
import type { ThemeAccent, ThemeTint, Translucency } from "../../../src/settings/theme-customization";

export type SettingsLayout = {
  /** Settings' compact insets (the GPUI dialog in its narrow form). */
  compact: boolean;
  /** Synara's settings section on screen (`SYNARA_SETTINGS_SECTIONS`'s values). */
  section: string;
  /** The Settings tab's own label, in the interface language; null for Providers'. */
  label: string | null;
  /** A place on the page to open and reveal; a fresh object per request. */
  target: { target: string } | null;
  /** A row of the app's own to reveal (Settings search); a fresh object per request. */
  reveal: { row: string } | null;
};

/**
 * Settings' layout as the host sends it. Called by the page's root, so it
 * listens from the page's first message on, whichever surface opens.
 */
export function useSettingsLayout(): SettingsLayout {
  const [settings, setSettings] = useState<SettingsLayout>({ compact: false, section: "providers", label: null, target: null, reveal: null });
  useEffect(() => {
    const bridge = host();
    const stops = [
      bridge.on("agent:settings-layout", (payload) => {
        const layout = (payload ?? {}) as { compact?: unknown; section?: unknown; label?: unknown };
        setSettings((current) => ({
          ...current,
          compact: Boolean(layout.compact),
          section: typeof layout.section === "string" ? layout.section : current.section,
          label: typeof layout.label === "string" ? layout.label : current.label,
        }));
      }),
      bridge.on("agent:settings-target", (payload) => {
        const target = (payload as { target?: unknown } | null)?.target;
        if (typeof target === "string") setSettings((current) => ({ ...current, target: { target } }));
      }),
      bridge.on("agent:settings-reveal", (payload) => {
        const row = (payload as { row?: unknown } | null)?.row;
        if (typeof row === "string") setSettings((current) => ({ ...current, reveal: { row } }));
      }),
    ];
    return () => { for (const stop of stops) stop(); };
  }, []);
  return settings;
}

/** The MCP host as the host last sent it, or null until it has; heard as `useSettingsLayout` is. */
export function useMcpHost(): McpHostState | null {
  const [state, setState] = useState<McpHostState | null>(null);
  useEffect(() => host().on("agent:mcp-host", (payload) => setState(mcpHostState(payload))), []);
  return state;
}

function mcpHostState(payload: unknown): McpHostState | null {
  if (!payload || typeof payload !== "object") return null;
  const value = payload as Record<string, unknown>;
  const text = (key: string) => (typeof value[key] === "string" && value[key] ? value[key] as string : null);
  const agents = Array.isArray(value.agents)
    ? (value.agents as Record<string, unknown>[]).map((agent) => ({
        id: String(agent.id),
        name: String(agent.name),
        status: agent.status === "connected" || agent.status === "elsewhere" ? agent.status : "not-connected" as const,
        restart: agent.restart === true,
        busy: agent.busy === true,
        error: typeof agent.error === "string" ? agent.error : null,
      }))
    : null;
  return { supported: value.supported === true, on: value.on === true, socket: text("socket"), bridge: text("bridge"), wslBridge: text("wslBridge"), agents };
}

function postMcpHostAction(action: McpHostAction) {
  host().post("agent:mcp-host-action", action);
}

export function SettingsSurface(props: {
  projectRoot: string | null;
  locale: "en" | "zh-CN";
  theme: "light" | "dark";
  tint: ThemeTint;
  appearance: { translucency: Translucency; translucent: boolean; accent: ThemeAccent };
  layout: SettingsLayout;
  /** The MCP host as the app last reported it; null until it has. */
  mcpHost: McpHostState | null;
}) {
  const { t } = useLingui();
  const { projectRoot } = props;
  const { runtime, retry } = useSynaraRuntime(projectRoot !== null);
  const viewportRef = useRef<HTMLDivElement>(null);
  const url = projectRoot && runtime.state === "ready" && runtime.origin
    ? synaraFrameUrl({
      origin: runtime.origin,
      path: "/settings",
      workspaceRoot: projectRoot,
      theme: props.theme,
      locale: props.locale,
      surface: "drawer",
      hostOrigin: window.location.origin,
      authToken: runtime.authToken,
    })
    : null;
  // A search's reveal is spent once shown, so coming back to MCP later
  // does not wash the row again.
  const [revealed, setRevealed] = useState<{ row: string } | null>(null);
  const reveal = props.layout.reveal === revealed ? null : props.layout.reveal;
  const section = props.layout.section === "integrations" && props.mcpHost
    ? (
      <McpHostSection
        state={props.mcpHost}
        onAction={postMcpHostAction}
        compact={props.layout.compact}
        reveal={reveal}
        onRevealed={setRevealed}
      />
    )
    : null;
  return (
    <ScrollArea className="settings-content agent-island-host" viewportRef={viewportRef} fadeEdges={false}>
      {projectRoot ? (
        <SynaraSettingsPane
          runtime={runtime}
          section={props.layout.section}
          url={url}
          synaraSettingsLabel={props.layout.label ?? t`Providers`}
          viewportRef={viewportRef}
          appearance={{ theme: props.theme, tint: props.tint, ...props.appearance }}
          target={props.layout.target}
          compact={props.layout.compact}
          footer={section}
          onRetry={retry}
        />
      ) : (
        <>
          <div className="synara-settings-state"><EmptyState fill title={t`No project open`} /></div>
          {section}
        </>
      )}
    </ScrollArea>
  );
}
