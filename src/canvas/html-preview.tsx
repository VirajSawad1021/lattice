import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { useLingui } from "@lingui/react/macro";
import type { EditorView } from "@codemirror/view";
import { openUrl } from "@tauri-apps/plugin-opener";
import { useNonPassiveWheel } from "../hooks/use-non-passive-wheel";
import { clamp } from "../lib/clamp";
import { clearTimer, frameCoalescer, restartTimer, type TimerRef } from "../app/effect-helpers";
import { calculateVerticalScrollGeometry, EXTERNAL_SCROLLBAR_TRACK_INSET } from "../components/ui/external-scrollbar-geometry";
import {
  buildPreviewDocument, externalUrlFromFrameMessage, HTML_PREVIEW_SCROLL, HTML_PREVIEW_SET_SCROLL_TOP, HTML_PREVIEW_SET_ZOOM,
  referencedProjectResources,
} from "./html-sandbox-document";
import type { HtmlFileViewState } from "../app-types";
import { scrollRange } from "./markdown-preview-sync";
import { useZoomScale } from "./use-zoom-scale";
import { ZoomControls } from "./zoom-controls";
import { DocumentSkeleton } from "./document-skeleton";

const HTML_PREVIEW_MIN_SCALE = 0.5;
const HTML_PREVIEW_MAX_SCALE = 2;

type ScrollMetrics = { clientHeight: number; scrollHeight: number; scrollTop: number };

function isScrollReport(data: object): data is ScrollMetrics {
  const { clientHeight, scrollHeight, scrollTop } = data as Partial<Record<keyof ScrollMetrics, unknown>>;
  return typeof clientHeight === "number" && typeof scrollHeight === "number" && typeof scrollTop === "number";
}

/** A sandboxed live preview of a project HTML file, with Lattice's own zoom and scrollbar. */
export function HtmlPreview({ path, source, assetRevision = 0, sourceEditorView, initialViewState, onViewState, onLoadAsset }: {
  path: string;
  source: string;
  assetRevision?: number;
  sourceEditorView?: EditorView | null;
  initialViewState?: HtmlFileViewState;
  onViewState?: (state: HtmlFileViewState) => void;
  onLoadAsset?: (path: string) => Promise<string | null>;
}) {
  const { t } = useLingui();
  const [previewSource, setPreviewSource] = useState(source);
  const [loadedProjectResources, setLoadedProjectResources] = useState<Map<string, string>>(() => new Map());
  const [scrollMetrics, setScrollMetrics] = useState({ clientHeight: 0, scrollHeight: 0, scrollTop: 0 });
  const scrollMetricsRef = useRef(scrollMetrics);
  const [scrollbarHovering, setScrollbarHovering] = useState(false);
  const [scrolling, setScrolling] = useState(false);
  // The frame is blank until its page has loaded once: it stays hidden, its
  // skeleton showing instead, so the page's first frame is the loaded one.
  const [pageLoaded, setPageLoaded] = useState(false);
  const [scale, updateScale] = useZoomScale(initialViewState?.scale ?? 1, HTML_PREVIEW_MIN_SCALE, HTML_PREVIEW_MAX_SCALE);
  const scaleRef = useRef(scale);
  const frameRef = useRef<HTMLIFrameElement>(null);
  const onViewStateRef = useRef(onViewState);
  const initialScrollTop = initialViewState?.scrollTop ?? 0;
  // Republishing srcDoc reloads the frame at the top; carry the reading position across.
  const restoreScrollTopRef = useRef(initialScrollTop);
  const scrollRangeRef = useRef(initialViewState?.scrollRange ?? 0);
  const awaitingInitialRestoreRef = useRef(initialScrollTop > 0);
  const dragRef = useRef<{ pointerId: number; scrollPerPixel: number; startClientY: number; startScrollTop: number } | null>(null);
  const scrollbarRef = useRef<HTMLDivElement | null>(null);
  const scrollGeometry = useMemo(() => calculateVerticalScrollGeometry(scrollMetrics), [scrollMetrics]);

  useLayoutEffect(() => {
    scrollMetricsRef.current = scrollMetrics;
    scaleRef.current = scale;
    onViewStateRef.current = onViewState;
  }, [onViewState, scale, scrollMetrics]);

  useEffect(() => {
    const timer = window.setTimeout(() => setPreviewSource(source), 180);
    return () => window.clearTimeout(timer);
  }, [source]);

  useEffect(() => {
    if (!onLoadAsset) return;
    const projectPaths = referencedProjectResources(previewSource, path);
    if (!projectPaths.size) return;
    let cancelled = false;
    for (const projectPath of projectPaths) {
      void onLoadAsset(projectPath).then((dataUrl) => {
        if (cancelled || !dataUrl) return;
        setLoadedProjectResources((current) => current.get(projectPath) === dataUrl ? current : new Map(current).set(projectPath, dataUrl));
      }).catch(() => undefined);
    }
    return () => { cancelled = true; };
  }, [assetRevision, onLoadAsset, path, previewSource]);

  useEffect(() => {
    const scrollingTimer: TimerRef = { current: null };
    const handleMessage = (event: MessageEvent<unknown>) => {
      if (event.source !== frameRef.current?.contentWindow) return;
      const data = event.data;
      if (!data || typeof data !== "object" || !("type" in data)) return;
      if (data.type === HTML_PREVIEW_SCROLL && isScrollReport(data)) {
        setScrollMetrics({ clientHeight: data.clientHeight, scrollHeight: data.scrollHeight, scrollTop: data.scrollTop });
        // A reloaded frame reports 0 before the restore lands; keep the last
        // real position so the restore has something to aim at.
        if (data.scrollTop > 0 || data.scrollHeight <= data.clientHeight) awaitingInitialRestoreRef.current = false;
        if (!awaitingInitialRestoreRef.current) {
          restoreScrollTopRef.current = data.scrollTop;
          scrollRangeRef.current = scrollRange(data);
          onViewStateRef.current?.({ scale: scaleRef.current, scrollTop: data.scrollTop, scrollRange: scrollRangeRef.current });
        }
        setScrolling(true);
        restartTimer(scrollingTimer, 500, () => setScrolling(false));
        return;
      }
      const url = externalUrlFromFrameMessage(data);
      if (url) void openUrl(url).catch(() => undefined);
    };
    window.addEventListener("message", handleMessage);
    return () => {
      window.removeEventListener("message", handleMessage);
      clearTimer(scrollingTimer);
      const range = scrollRange(scrollMetricsRef.current);
      onViewStateRef.current?.({ scale: scaleRef.current, scrollTop: restoreScrollTopRef.current, scrollRange: range });
    };
  }, []);

  const html = useMemo(
    () => buildPreviewDocument(previewSource, path, loadedProjectResources, t`Relative project links are unavailable in this preview`),
    [loadedProjectResources, path, previewSource, t],
  );

  const postToFrame = useCallback((message: object) => frameRef.current?.contentWindow?.postMessage(message, "*"), []);
  const setScrollTop = useCallback((scrollTop: number) => postToFrame({ type: HTML_PREVIEW_SET_SCROLL_TOP, scrollTop }), [postToFrame]);

  useEffect(() => {
    if (!sourceEditorView) return;
    const scroller = sourceEditorView.scrollDOM;
    const [followSource, cancelFollow] = frameCoalescer(() => {
      const sourceRange = scrollRange(scroller);
      const previewRange = scrollRange(scrollMetricsRef.current);
      if (sourceRange <= 0 || previewRange <= 0) return;
      setScrollTop(previewRange * clamp(scroller.scrollTop / sourceRange, 0, 1));
    });
    scroller.addEventListener("scroll", followSource, { passive: true });
    return () => {
      scroller.removeEventListener("scroll", followSource);
      cancelFollow();
    };
  }, [setScrollTop, sourceEditorView]);

  useEffect(() => {
    postToFrame({ type: HTML_PREVIEW_SET_ZOOM, scale });
    onViewStateRef.current?.({ scale, scrollTop: restoreScrollTopRef.current, scrollRange: scrollRangeRef.current });
  }, [postToFrame, scale]);

  // The track insets both ends, and the thumb travels what remains of it.
  const thumbTravel = Math.max(0, Math.max(0, scrollGeometry.height - EXTERNAL_SCROLLBAR_TRACK_INSET * 2) - scrollGeometry.thumbHeight);
  const endScrollbarDrag = (event: React.PointerEvent<HTMLDivElement>) => {
    if (dragRef.current?.pointerId !== event.pointerId) return;
    dragRef.current = null;
    if (event.currentTarget.hasPointerCapture(event.pointerId)) event.currentTarget.releasePointerCapture(event.pointerId);
    setScrolling(false);
  };

  useNonPassiveWheel(scrollbarRef, (event) => {
    if (!scrollGeometry.overflow) return;
    event.preventDefault();
    setScrollTop(scrollGeometry.scrollTop + event.deltaY);
  });

  return (
    <div className="html-preview" data-tour="document-preview">
      <iframe
        ref={frameRef}
        className="html-preview-frame"
        title={t({ message: `HTML preview for ${{ path }}` })}
        sandbox="allow-scripts"
        referrerPolicy="no-referrer"
        srcDoc={html}
        style={pageLoaded ? undefined : { visibility: "hidden" }}
        onLoad={() => {
          setPageLoaded(true);
          postToFrame({ type: HTML_PREVIEW_SET_ZOOM, scale: scaleRef.current });
          if (restoreScrollTopRef.current > 0) setScrollTop(restoreScrollTopRef.current);
        }}
      />
      {!pageLoaded && <DocumentSkeleton shape="page" page="html" label={t`Loading HTML preview…`} />}
      <ZoomControls
        className="asset-preview-zoom-controls html-preview-zoom-controls"
        groupLabel={t`HTML zoom controls`}
        scale={scale}
        min={HTML_PREVIEW_MIN_SCALE}
        max={HTML_PREVIEW_MAX_SCALE}
        onScale={updateScale}
        inputLabel={t`HTML zoom percentage`}
      />
      <div
        ref={scrollbarRef}
        aria-hidden="true"
        className="lattice-scrollbar html-preview-scrollbar"
        data-hovering={scrollbarHovering ? "" : undefined}
        data-orientation="vertical"
        data-overflow-y-end={scrollGeometry.overflow && scrollGeometry.scrollTop < scrollGeometry.maxScrollTop ? "" : undefined}
        data-overflow-y-start={scrollGeometry.overflow && scrollGeometry.scrollTop > 0 ? "" : undefined}
        data-scrolling={scrolling ? "" : undefined}
        onPointerCancel={endScrollbarDrag}
        onPointerDown={(event) => {
          if (!scrollGeometry.overflow) return;
          event.preventDefault();
          const isThumb = event.target instanceof HTMLElement && event.target.dataset.slot === "scroll-area-thumb";
          if (!isThumb && thumbTravel > 0) {
            const rect = event.currentTarget.getBoundingClientRect();
            const thumbOffset = clamp(event.clientY - rect.top - EXTERNAL_SCROLLBAR_TRACK_INSET - scrollGeometry.thumbHeight / 2, 0, thumbTravel);
            setScrollTop(scrollGeometry.maxScrollTop * (thumbOffset / thumbTravel));
          }
          dragRef.current = {
            pointerId: event.pointerId,
            scrollPerPixel: thumbTravel > 0 ? scrollGeometry.maxScrollTop / thumbTravel : 0,
            startClientY: event.clientY,
            startScrollTop: scrollGeometry.scrollTop,
          };
          event.currentTarget.setPointerCapture(event.pointerId);
          setScrolling(true);
        }}
        onPointerEnter={() => setScrollbarHovering(true)}
        onPointerLeave={() => {
          setScrollbarHovering(false);
          if (!dragRef.current) setScrolling(false);
        }}
        onPointerMove={(event) => {
          const drag = dragRef.current;
          if (!drag || drag.pointerId !== event.pointerId) return;
          setScrollTop(drag.startScrollTop + (event.clientY - drag.startClientY) * drag.scrollPerPixel);
        }}
        onPointerUp={endScrollbarDrag}
        style={{ height: scrollGeometry.height }}
      >
        <div
          className="lattice-scrollbar-thumb"
          data-slot="scroll-area-thumb"
          style={{ height: scrollGeometry.thumbHeight, transform: `translate3d(-2px, ${scrollGeometry.thumbOffset}px, 0)` }}
        />
      </div>
    </div>
  );
}
