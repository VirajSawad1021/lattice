/**
 * Runnable HTML inside a Markdown document: the same opaque-origin sandboxed
 * frame an .html file previews in (scripts allowed, no access to the app or
 * the project), with project images and project .html pages inlined, sized to
 * its content. Used by ```html code blocks and by HTML blocks that hold an
 * iframe or a script.
 */
import { useEffect, useMemo, useRef, useState } from "react";
import { useLingui } from "@lingui/react/macro";
import { openUrl } from "@tauri-apps/plugin-opener";
import { buildPreviewDocument, externalUrlFromFrameMessage, HTML_EMBED_HEIGHT, referencedProjectResources } from "../../../../canvas/html-sandbox-document";
import { useProjectAssetHost } from "../../project-image-host";

const INITIAL_HEIGHT = 96;
/** Taller pages scroll inside the frame; an unbounded frame would push the rest of the document away. */
const MAX_HEIGHT = 1600;

export function HtmlSandboxFrame({ source }: { source: string }) {
  const { t } = useLingui();
  const { activePath, loadAsset, revision } = useProjectAssetHost();
  const [resources, setResources] = useState<Map<string, string>>(() => new Map());
  const [height, setHeight] = useState(INITIAL_HEIGHT);
  const frame = useRef<HTMLIFrameElement>(null);

  useEffect(() => {
    if (!loadAsset) return;
    let cancelled = false;
    for (const projectPath of referencedProjectResources(source, activePath)) {
      void loadAsset(projectPath).then((dataUrl) => {
        if (cancelled || !dataUrl) return;
        setResources((current) => current.get(projectPath) === dataUrl ? current : new Map(current).set(projectPath, dataUrl));
      }).catch(() => undefined);
    }
    return () => { cancelled = true; };
  }, [activePath, loadAsset, revision, source]);

  useEffect(() => {
    const handleMessage = (event: MessageEvent<unknown>) => {
      if (event.source !== frame.current?.contentWindow) return;
      const data = event.data as { type?: unknown; height?: unknown } | null;
      if (data?.type === HTML_EMBED_HEIGHT && typeof data.height === "number" && Number.isFinite(data.height)) {
        setHeight(Math.min(MAX_HEIGHT, Math.max(INITIAL_HEIGHT, Math.ceil(data.height))));
        return;
      }
      const url = externalUrlFromFrameMessage(data);
      if (url) void openUrl(url).catch(() => undefined);
    };
    window.addEventListener("message", handleMessage);
    return () => window.removeEventListener("message", handleMessage);
  }, []);

  const html = useMemo(
    () => buildPreviewDocument(source, activePath, resources, t`Relative project links are unavailable in this preview`, "embedded"),
    [activePath, resources, source, t],
  );

  return (
    <iframe
      ref={frame}
      className="lx-md-html-frame"
      title={t`HTML preview`}
      sandbox="allow-scripts"
      referrerPolicy="no-referrer"
      srcDoc={html}
      style={{ height }}
    />
  );
}
