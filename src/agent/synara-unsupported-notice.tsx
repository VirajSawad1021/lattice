import { ShieldOff } from "lucide-react";
import { useLingui } from "@lingui/react/macro";
import type { SynaraRuntimeInfo } from "./synara-runtime";
import { hostErrorText } from "../platform/host-error-text";

/**
 * The Agent where this build does not bundle its service: there is nothing to
 * start, retry or diagnose, so no Retry, logs or Details. The runtime's
 * message says why: a development build with no Synara staged, for one.
 */
export function SynaraUnsupportedNotice({ runtime }: { runtime: SynaraRuntimeInfo }) {
  const { t } = useLingui();
  const reason = runtime.message?.trim();
  return (
    <div className="synara-loading-surface synara-unsupported-notice" role="status">
      <span className="synara-loading-mark" aria-hidden="true">
        <ShieldOff size={17} />
      </span>
      <div className="synara-loading-copy">
        <strong>{t`Agent isn’t available here`}</strong>
        <p>{reason ? hostErrorText(reason) : t`This build of Lattice does not include the Agent’s service.`}</p>
      </div>
    </div>
  );
}
