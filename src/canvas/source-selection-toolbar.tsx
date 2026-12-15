import { LatexSelectionToolbar } from "../editor/latex/latex-selection-toolbar";
import { useStoreSlice } from "../hooks/use-store-slice";
import { MarkdownSourceToolbar } from "./markdown-source-toolbar";
import type { SourceSelectionAction } from "./source-selection-edits";
import { toolbarPlacement, type SelectionToolbarStore } from "./use-selection-toolbar";

/**
 * The source editor's selection toolbar for the placement shown: the
 * Markdown one over a Markdown selection (the placement read its format),
 * the LaTeX one over any other. It reads the placement itself, so a new one
 * (each scroll notch with a selection held) renders the toolbar alone.
 */
export function SourceSelectionToolbar(props: {
  store: SelectionToolbarStore;
  /** The selected text, which the highlight picker previews. */
  sample: string;
  editable: boolean;
  canProofread: boolean;
  documentColors: readonly string[];
  onAction: (action: SourceSelectionAction, value?: string) => void;
  onDismiss: () => void;
}) {
  const { editable, onAction, onDismiss } = props;
  const placement = useStoreSlice(props.store, toolbarPlacement);
  if (!placement) return null;
  if (placement.format) {
    return <MarkdownSourceToolbar position={placement.position} format={placement.format} editable={editable} onAction={onAction} onDismiss={onDismiss} />;
  }
  return (
    <LatexSelectionToolbar
      position={placement.position}
      canComment
      canProofread={props.canProofread}
      highlight={placement.highlight}
      formats={placement.latexFormats}
      sample={props.sample}
      documentColors={props.documentColors}
      commentOnly={!editable}
      onAction={onAction}
      onDismiss={onDismiss}
    />
  );
}
