/**
 * The visual editor's extensions: what any view of a document reads with
 * (the engine's schema and its block views), and the complete editor's set.
 *
 * Clean implementation for Lattice; spec: docs/visual-editor-spec.md.
 */
import type { AnyExtension } from "@tiptap/core";
import { blockAnchors } from "./block-anchors";
import { blockWindow } from "./block-window";
import { CjkSpacing } from "./cjk-spacing";
import { CompositionCommit } from "./composition-commit";
import type { ImeGuard } from "./engine-keymap";
import { engineNodeViews } from "./engine-node-views";
import { engineSchemaExtensions, type RawBlockKind } from "./engine-schema";
import { HeadingAnchors } from "./heading-anchors";
import { RevealFlash } from "./reveal-flash";
import { SmartTypography } from "./smart-typography";
import { Typewriter } from "./typewriter";
import { SourceOverlays } from "./source-overlays";
import { chromeExtensions, type Chrome } from "./chrome/engine-chrome";

/** What any view of a document needs: the engine's schema and its block views. */
export function readingExtensions(labels: Partial<Record<RawBlockKind, string>>, ime: ImeGuard): AnyExtension[] {
  const views = engineNodeViews({ ime });
  const viewNames = new Set(views.map((view) => view.name));
  return [...engineSchemaExtensions({ rawBlockLabels: labels }).filter((extension) => !viewNames.has(extension.name)), ...views];
}

/**
 * The complete editor: a long document is drawn only near the viewport
 * (R-PERF-3). `history` routes undo and redo to the host.
 */
export function editorExtensions(labels: Partial<Record<RawBlockKind, string>>, ime: ImeGuard, chrome: Chrome, history: AnyExtension): AnyExtension[] {
  return blockWindow([
    ...readingExtensions(labels, ime),
    ...chromeExtensions(chrome),
    SourceOverlays,
    RevealFlash,
    HeadingAnchors.configure({ paper: () => Boolean(chrome.host.props().optimizeForReading) }),
    CompositionCommit,
    CjkSpacing.configure({ enabled: () => Boolean(chrome.host.props().cjkSpacing) }),
    SmartTypography.configure({ enabled: () => Boolean(chrome.host.props().smartTypography) }),
    Typewriter.configure({ enabled: () => Boolean(chrome.host.props().typewriter) }),
    history,
  ], { anchors: blockAnchors });
}
