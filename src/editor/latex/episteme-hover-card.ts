import { hoverTooltip, type EditorView } from "@codemirror/view";
import { msg } from "@lingui/core/macro";
import { i18n } from "../../i18n";
import { getEpistemeClaim } from "../../episteme/episteme-client";
import { element } from "../dom-utils";
import { hoverAnchor } from "../hover-anchor";
import type { LatexEditorLiveData } from "./latex-editor";
import { coveredByVisual } from "./latex-visual-switch";

export type ClaimMatch = {
  id: string;
  from: number;
  to: number;
};

const CLAIM_PATTERN = /\\epistemeclaim\{([A-Za-z0-9_-]+)\}|\[claim:([A-Za-z0-9_-]+)\]/g;

export function findEpistemeClaimAt(text: string, position: number): ClaimMatch | null {
  const lineStart = text.lastIndexOf("\n", Math.max(0, position - 1)) + 1;
  const lineEndIdx = text.indexOf("\n", position);
  const lineEnd = lineEndIdx === -1 ? text.length : lineEndIdx;
  const line = text.slice(lineStart, lineEnd);

  CLAIM_PATTERN.lastIndex = 0;
  let match: RegExpExecArray | null;
  while ((match = CLAIM_PATTERN.exec(line)) !== null) {
    const from = lineStart + match.index;
    const to = from + match[0].length;
    if (position >= from && position <= to) {
      const id = match[1] ?? match[2];
      if (id) return { id, from, to };
    }
  }
  return null;
}

function statusTone(status: string): "success" | "warning" | "neutral" {
  if (status === "supported" || status === "verified") return "success";
  if (status === "tainted" || status === "falsified" || status === "contested") return "warning";
  return "neutral";
}

export function epistemeClaimTooltips(live: () => LatexEditorLiveData) {
  return hoverTooltip((view: EditorView, position: number, side: 1 | -1) => {
    if (coveredByVisual(view.state, position, side)) return null;
    const match = findEpistemeClaimAt(view.state.doc.toString(), position);
    if (!match) return null;

    const projectRoot = live().projectRoot;
    return {
      pos: match.from,
      end: match.to,
      above: true,
      create() {
        let destroyed = false;
        const dom = element("div", "citation-hover-card");
        dom.style.maxWidth = `${Math.max(220, view.dom.clientWidth - 16)}px`;

        const header = element("small", "", match.id);
        const body = element("em", "", i18n._(msg`Loading claim status…`));
        dom.append(header, body);

        void getEpistemeClaim(projectRoot, match.id)
          .then((detail) => {
            if (destroyed) return;
            dom.replaceChildren();
            const claim = detail.claim;

            const confidence = (claim.confidence * 100).toFixed(0);
            const badgeText = i18n._(msg`${claim.status} · Tier ${claim.max_tier} · ${confidence}%`);
            const badge = element("span", "citation-card-fact", badgeText);
            badge.classList.add("ui-badge");
            badge.dataset.slot = "badge";
            badge.dataset.tone = statusTone(claim.status);

            const title = element("strong", "", claim.statement);
            const idLine = element("small", "", claim.id);
            dom.append(badge, title, idLine);

            const assumptions = Object.values(detail.assumptions ?? {});
            if (assumptions.length > 0) {
              const summary = assumptions
                .slice(0, 4)
                .map((a) => `${a.kind}:${a.key}=${a.value} (${a.status})`)
                .join("; ");
              dom.append(element("small", "", i18n._(msg`Assumptions: ${summary}`)));
            }

            if (detail.run_ids && detail.run_ids.length > 0) {
              const runs = detail.run_ids.join(", ");
              dom.append(element("small", "", i18n._(msg`Runs: ${runs}`)));
            }
          })
          .catch(() => {
            if (destroyed) return;
            dom.replaceChildren(
              element("small", "", match.id),
              element("em", "", i18n._(msg`Start Episteme or click Verify claims to inspect live claim state.`)),
            );
          });

        return {
          dom,
          getCoords: hoverAnchor(view, match.from),
          destroy() {
            destroyed = true;
          },
        };
      },
    };
  });
}
