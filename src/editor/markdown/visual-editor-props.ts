/**
 * Lattice's host contract for visual Markdown editing: the props the document
 * canvas hands the visual editor, so the canvas needs nothing of the engine
 * behind it.
 *
 * Clean implementation for Lattice; spec: docs/visual-editor-spec.md.
 */
import type { PaperSummary } from "../../app-types";
import type { PresenceCursor, TrackedChangeTooltipActions } from "../../overleaf/overleaf-editor-extensions";
import type { TrackedChange } from "../../overleaf/use-overleaf-realtime";
import type { AnnotationIntent, EditorComment, NoteProgress } from "../comments/editor-comment-data";
import type { MarkdownWorkspaceIndex } from "./markdown-workspace-index";
import type { ListFolds } from "./engine/list-folds";
import type { TableColumnWidths } from "./engine/table-column-widths";

/** Where a jump sends the visual editor: a 1-based line of its text, or a comment's anchor. */
export type VisualRevealTarget = { line: number } | { commentId: string };

/** How the selection toolbar's Annotate writes a note (`annotationComposer`). */
export type VisualAnnotationComposer = {
  /** Where the passage starting at this offset of the text is, as the note names it (`notes.md:12`). */
  location: (offset: number) => string;
  /** The agent can be asked about the note as it is saved: Save and revise now (⇧⌘↵). */
  canRevise: boolean;
  /**
   * The host's own Annotate selection: each new value opens the composer on
   * the selection, as the toolbar's Annotate does. The value the editor first
   * sees opens nothing.
   */
  request?: number;
};

/** What the annotation composer adds to a note: the passage as the editor quotes it, the intent and Save and revise now. */
export type VisualNoteDetails = { quote: string; intent?: AnnotationIntent; revise: boolean };

export type VisualMarkdownEditorProps = {
  text: string;
  activePath: string;
  projectRoot?: string;
  onChangeMarkdown: (next: string, expected: string) => boolean;
  onFlushPendingChange?: (flush: (() => boolean) | null) => void;
  optimizeForReading?: boolean;
  /**
   * Show `<span style="color: …">` runs in their colour and keep them through
   * edits (inline-color.ts). The native app's editor sets it; the classic
   * app leaves them as raw HTML, since new features go to the native app.
   */
  textColors?: boolean;
  /**
   * Space CJK and Latin apart and set adjacent CJK punctuation at half width,
   * as drawing only (cjk-spacing.ts). The native app's editor sets it.
   */
  cjkSpacing?: boolean;
  /** Typed quotes, dashes and ellipses in their typographic form (smart-typography.ts). */
  smartTypography?: boolean;
  /** Keep the caret's line in the middle of the pane, gliding to it (typewriter.ts). */
  typewriter?: boolean;
  /** Lets a parent place the eligibility notice outside the article body. */
  onEligibilityChange?: (reason: string | null) => void;
  synchronizeSourceScroll?: boolean;
  onRequestViewportLock?: (anchor: HTMLElement | null, anchorTop: number | null, reveal: HTMLElement | null) => void;
  onOpenProjectPath?: (path: string) => void;
  workspaceIndex?: MarkdownWorkspaceIndex | null;
  /** Downloaded paper library backing the `@` citation typeahead. */
  papers?: PaperSummary[];
  macros?: Record<string, string>;
  onUndo: () => boolean;
  onRedo: () => boolean;
  onEditSource?: () => void;
  onViewInSource?: (sourceOffset: number, viewportY?: number, blockViewportY?: number) => void;
  onImportAsset?: (file: File) => Promise<string | null>;
  onLoadAsset?: (path: string) => Promise<string | null>;
  assetRevision?: number;
  presenceCursors?: PresenceCursor[];
  onCaretChange?: (row: number, column: number) => void;
  onSelectionMarkdown?: (value: string) => void;
  overleafChanges?: TrackedChange[];
  /**
   * Comments anchored in this file, painted as highlights over the prose; a
   * local annotation's (one with a `number`) also takes its numbered pin
   * before its passage, in its status colour.
   */
  editorComments?: EditorComment[];
  activeEditorCommentId?: string | null;
  /** A click on a comment's highlight, or on an annotation's pin unless `onOpenAnnotation` is given. */
  onEditorCommentClick?: (id: string) => void;
  /**
   * A click on an annotation's pin: open the note, as the source editor's
   * gutter pin does. With it and no `onEditorCommentClick`, a click in the
   * passage only places the caret there, so the passage is edited as any text.
   */
  onOpenAnnotation?: (id: string) => void;
  overleafTrackChangeActions?: TrackedChangeTooltipActions;
  /**
   * Saves a note on `[from, to)`. `report` hears null once it is made, so the
   * composer closes, and how a note sent to Overleaf is getting on until then;
   * nothing when it was not made, so the composer keeps it. With
   * `annotationComposer`, `details` says what the note's form chose.
   */
  onCreateComment?: (
    from: number, to: number, body: string, report: (progress: NoteProgress) => void, details?: VisualNoteDetails,
  ) => void;
  /**
   * The toolbar's Comment as the source's Annotate: it opens the source's
   * note form (`AnnotationForm`), the quote with where it is, "What should
   * change here?", the intent chips, Save (⌘↵) and Save and revise now
   * (⇧⌘↵), and a note may carry an intent alone. Without it, Comment opens
   * "Add comment".
   */
  annotationComposer?: VisualAnnotationComposer;
  editable?: boolean;
  /**
   * A jump to land on once the text it names is shown: the target is
   * selected, centered and briefly marked. Answered by `onRevealHandled`
   * with its id, landed or not.
   */
  revealRequest?: { id: string; target: VisualRevealTarget } | null;
  onRevealHandled?: (id: string) => void;
  /**
   * Tables' column widths the host keeps outside the file, by table index:
   * with it, a column's border drags to resize and a double-click fits it
   * (table-column-widths.ts). Without it, tables size to their content.
   */
  tableColumnWidths?: TableColumnWidths;
  /**
   * List items folded, which the host keeps outside the file, by signature:
   * with it, an item with nested lists folds and unfolds (a click on its
   * bullet or number, ⌘.), the outline keys act on folded and unfolded
   * parents, and folding sends nothing to `onChangeMarkdown`
   * (list-folds.ts). With its `onZoom`, an item can also be zoomed into
   * (list-zoom.ts). Without it, lists are as Tiptap draws them. The native
   * app's editor sets it.
   */
  listFolds?: ListFolds;
};
