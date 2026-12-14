import { applyStoredTheme, browserRuntimeError, browserRuntimeReady } from "./platform/browser-runtime";
import "./index.css";
import ReactDOM from "react-dom/client";
import { I18nProvider } from "@lingui/react";
import { MotionConfig } from "motion/react";
import "@fontsource-variable/inter";
import "./assets/fonts/ioskeley-mono/ioskeley-mono.css";
import "@fontsource/instrument-serif/400.css";
// Faces a writer may choose for the editors; each downloads only once used.
import "./assets/fonts/reading-aids/reading-aids.css";
// Timeless @font-face rules and font tokens when this build embeds them, else empty.
import "virtual:lattice-private-fonts.css";
import App from "./App";
import { PRODUCTION_SURFACES } from "./app/production-surfaces";
import { LinuxReleaseNotice } from "./telemetry/linux-release-notice";
import { RootErrorBoundary } from "./telemetry/root-error-boundary";
import { ToastStack } from "./telemetry/toast-stack";
import { ConfirmActionProvider } from "./components/ui/confirm-action-dialog";
import { TipProvider } from "./components/icon-tip";
import { installGlobalErrorCapture } from "./telemetry/global-error-capture";
import { loadAppearance, resolveAppLocale } from "./settings/app-settings";
import { activateAppLocale, i18n } from "./i18n";
import { installSavedDownloadNotice } from "./telemetry/saved-downloads";
import { installPointerFocus } from "./components/ui/pointer-focus";
import { getCurrentWindow } from "@tauri-apps/api/window";

/** The compiled PDF's separate window (src-tauri/src/pdf_window.rs) runs the viewer alone. */
function pdfWindowPage() {
  try {
    return getCurrentWindow().label.startsWith("pdf-") ? import("./pdf/pdf-window-app") : null;
  } catch {
    // No native window: a browser tab or a test.
    return null;
  }
}

async function startApp() {
  await browserRuntimeReady();
  installGlobalErrorCapture();
  installPointerFocus();

  // Dev-only perf probe (docs/performance.md). The DEV guard makes the whole
  // branch dead code in production builds; the dynamic import keeps it out of
  // the startup chunk in dev.
  if (import.meta.env.DEV && localStorage.getItem("lattice-perf")) {
    void import("./platform/perf-probe").then((probe) => probe.installPerfProbe());
  }

  await activateAppLocale(resolveAppLocale(loadAppearance().interfaceLanguage));
  const root = ReactDOM.createRoot(document.getElementById("root") as HTMLElement);
  const pdfWindow = await pdfWindowPage();
  if (pdfWindow) return pdfWindow.renderPdfWindow(root);
  installSavedDownloadNotice();
  root.render(
    <MotionConfig reducedMotion="user">
      <I18nProvider i18n={i18n}>
        <RootErrorBoundary>
          <LinuxReleaseNotice />
          <ConfirmActionProvider>
            <TipProvider>
              <App surfaces={PRODUCTION_SURFACES} />
              <ToastStack />
            </TipProvider>
          </ConfirmActionProvider>
        </RootErrorBoundary>
      </I18nProvider>
    </MotionConfig>,
  );
}

function showUnavailable(reason: unknown) {
  const root = document.getElementById("root");
  if (!root) return;
  const unavailableStyle = `min-height:100vh;display:grid;place-items:center;padding:var(--space-16);font:var(--font-ui-body) system-ui;color-scheme:${applyStoredTheme()};color:var(--text-primary, CanvasText);background:var(--surface-app, Canvas)`;
  root.style.cssText = unavailableStyle;
  root.textContent = reason instanceof Error ? reason.message : String(reason);
}

const hostConfig = window.__LATTICE_BROWSER_HOST_CONFIG__;
const unavailable = browserRuntimeError();
if (hostConfig) {
  void import("./platform/browser-host-bridge").then(({ startBrowserHostBridge }) => {
    startBrowserHostBridge(hostConfig);
  });
} else if (unavailable) {
  showUnavailable(unavailable);
} else {
  void startApp().catch(showUnavailable);
}
