/**
 * The selection toolbar (spec R-CHR-2, R-FMT-1, R-SRC-6, R-SRC-9, R-SRC-11):
 * a text selection shows the block type and the inline formats, portalled to
 * the body and hidden when the editor loses focus. Marks write `**…**`,
 * `*…*`, `<u>…</u>`, `~~…~~`, `` `…` `` and `==…==`; the selection can also
 * become a link, a footnote, or an inline formula, be commented on, or be
 * shown in the Markdown source. A read-only document offers only Comment.
 * Where the host writes notes with the source's note form
 * (`annotationComposer`), Comment is Annotate, with the source's icon.
 *
 * A whole block selected by its grip (a NodeSelection) shows the same
 * toolbar, reduced to what applies to the whole block: no link, footnote or
 * inline-math conversion, and for a block that is not text (code, a table,
 * a formula) no block type or text style either. The block type and text
 * styles act on the block's whole text, not only its first child. Several
 * blocks selected together (block-selection.ts) are treated as one such
 * block: block type and text styles only when every one of them takes them,
 * and the blocks stay selected after a type change.
 *
 * Clean implementation for Lattice; spec: docs/visual-editor-spec.md.
 */
import { useLayoutEffect, useState } from "react";
import { useLingui } from "@lingui/react/macro";
import type { Editor, SingleCommands } from "@tiptap/core";
import { NodeSelection, TextSelection, type Command, type Transaction } from "@tiptap/pm/state";
import { CellSelection } from "@tiptap/pm/tables";
import { useEditorState } from "@tiptap/react";
import { BubbleMenu } from "@tiptap/react/menus";
import { FileCode, Link, MessageSquarePlus, MessageSquareText, Radical, Superscript } from "lucide-react";
import type { Node as ProseNode } from "@tiptap/pm/model";
import type { MarkdownBlockType } from "../../markdown-source-format";
import { BlockSelection, selectBlocks, selectedBlocks } from "../block-selection";
import { boxItems, itemListKind, setItemsList, styleItemText } from "../list-item-styles";
import { useChromeRequest, type ChromeHost } from "./chrome-host";
import { requestLinkEditor } from "./link-chrome";
import { requestComment, selectionTextRange } from "./review-chrome";
import { insertFootnote } from "./slash-items";
import { popupMotionClassName } from "../../../../components/ui/popup-motion";
import { BlockTypeMenu, ToolbarButton, ToolbarDivider } from "./selection-toolbar-parts";
import { TOOLBAR_BLOCK_TYPES, TOOLBAR_MARKS } from "./selection-toolbar-items";

type BlockCommand = { active: (editor: Editor) => boolean; apply: (editor: Editor) => void };

/**
 * Run `inItems` where the selection is in list items' text, which keeps them in their list at their level
 * (list-item-styles.ts), else `otherwise`, the editor's own command.
 */
const itemsFirst = (inItems: Command, otherwise: (commands: SingleCommands) => boolean) => (editor: Editor) => {
  editor.chain().focus().first(({ commands }) => [({ state, dispatch }) => inItems(state, dispatch), () => otherwise(commands)]).run();
};

const heading = (level: 1 | 2 | 3 | 4 | 5 | 6): BlockCommand => ({
  active: (editor) => editor.isActive("heading", { level }),
  apply: itemsFirst(styleItemText({ type: "heading", level }, "set"), (commands) => commands.setNode("heading", { level })),
});

/** Whether the item at the selection is of the list kind `kind`; outside an item, whether the selection is in such a list. */
const listActive = (kind: "bulletList" | "orderedList" | "taskList") => (editor: Editor) => {
  const own = itemListKind(editor.state);
  return own ? own === kind : editor.isActive(kind);
};

/** What each block type of the menu (selection-toolbar-parts.tsx) is in Tiptap (R-CHR-2). */
const BLOCK_COMMANDS: Record<MarkdownBlockType, BlockCommand> = {
  text: {
    active: (editor) => editor.isActive("paragraph") && !editor.isActive("bulletList") && !editor.isActive("orderedList") && !editor.isActive("taskList") && !editor.isActive("blockquote"),
    apply: itemsFirst(styleItemText({ type: "paragraph" }, "set"), (commands) => commands.clearNodes()),
  },
  "heading-1": heading(1),
  "heading-2": heading(2),
  "heading-3": heading(3),
  "heading-4": heading(4),
  "heading-5": heading(5),
  "heading-6": heading(6),
  "bullet-list": { active: listActive("bulletList"), apply: itemsFirst(setItemsList("bulletList", "set"), (commands) => commands.toggleBulletList()) },
  "ordered-list": { active: listActive("orderedList"), apply: itemsFirst(setItemsList("orderedList", "set"), (commands) => commands.toggleOrderedList()) },
  "task-list": { active: listActive("taskList"), apply: itemsFirst(boxItems("set"), (commands) => commands.toggleTaskList()) },
  quote: { active: (editor) => editor.isActive("blockquote"), apply: itemsFirst(styleItemText({ type: "blockquote" }, "set"), (commands) => commands.toggleBlockquote()) },
  "code-block": { active: (editor) => editor.isActive("codeBlock"), apply: itemsFirst(styleItemText({ type: "codeBlock" }, "set"), (commands) => commands.setCodeBlock()) },
};

/** Replace the selection with an inline formula of its text (R-FMT-1). */
function convertToMath(editor: Editor) {
  const { from, to } = editor.state.selection;
  const tex = editor.state.doc.textBetween(from, to, " ");
  const transaction = editor.state.tr.replaceWith(from, to, editor.schema.nodes.latticeMath!.create({ tex }));
  transaction.setSelection(TextSelection.create(transaction.doc, from + 1));
  editor.view.dispatch(transaction);
}

/** Replace the selection with a footnote reference whose note holds the selected text (R-BLK-6). */
function convertToFootnote(editor: Editor) {
  const { from, to, $from } = editor.state.selection;
  const content = editor.state.doc.slice(from, to).content;
  const inline: import("@tiptap/pm/model").Node[] = [];
  content.descendants((node) => {
    if (node.isInline) {
      inline.push(node);
      return false;
    }
    return true;
  });
  if ($from.parent.inlineContent) insertFootnote(editor, { from, to }, inline);
}

/** The blocks whose text a text style can be put on: text blocks and the containers of them. */
const TEXT_CONTAINERS = new Set(["blockquote", "bulletList", "orderedList", "taskList", "listItem", "taskItem"]);

/** The blocks a NodeSelection or BlockSelection holds, or null for a text, cell or inline selection. */
function blocksOf(editor: Editor): ProseNode[] | null {
  return selectedBlocks(editor.state.selection)?.map(({ node }) => node) ?? null;
}

/** Whether the block's text can take a style: not code, a table, a formula or an image. */
function takesTextStyle(node: ProseNode): boolean {
  return TEXT_CONTAINERS.has(node.type.name) || (node.isTextblock && !node.type.spec.code);
}

/** What the toolbar offers: a text range everything, selected blocks what applies to all of them ("text" or "other"). */
function scopeOf(editor: Editor): "range" | "text" | "other" {
  const blocks = blocksOf(editor);
  if (!blocks) return "range";
  return blocks.every(takesTextStyle) ? "text" : "other";
}

/**
 * The block the command's result stayed, or the list it was joined into,
 * or the list or quote that now holds only it, to reselect with
 * `NodeSelection.create`: the smallest
 * selectable block ancestor containing both `from` and `to`, then every
 * further ancestor that holds nothing else (a type change that wrapped the
 * text, such as a paragraph turned into a list, or kept it wrapped, such as
 * a quote turned into a heading, so the innermost holder alone is only the
 * list item's or quote's own content, not what the person converted).
 * `null` when the innermost holder itself has no such ancestor (it
 * dissolved into several sibling blocks at the top level, which share none
 * but the unselectable doc): the caller keeps a text selection over
 * everything the change produced.
 */
function wholeBlockAt(doc: ProseNode, from: number, to: number): { pos: number; node: ProseNode } | null {
  if (from > to) return null;
  // Resolve a position strictly inside the range, never `from` itself (which
  // can sit at a depth-0 boundary, outside every ancestor but the doc); an
  // empty range (an emptied block) has no inside to resolve, so its own
  // position is used, still strictly inside the block on either side of it.
  const $inside = doc.resolve(from === to ? from : Math.min(from + 1, doc.content.size));
  let result: { pos: number; node: ProseNode; depth: number } | null = null;
  for (let depth = $inside.depth; depth >= 1; depth--) {
    const node = $inside.node(depth);
    if (!node.isBlock || !NodeSelection.isSelectable(node)) continue;
    const pos = $inside.before(depth);
    if (pos <= from && pos + node.nodeSize >= to) {
      result = { pos, node, depth };
      break;
    }
  }
  if (!result) return null;
  for (let depth = result.depth - 1; depth >= 1; depth--) {
    const parent = $inside.node(depth);
    if (parent.childCount !== 1 || !parent.isBlock || !NodeSelection.isSelectable(parent)) break;
    result = { pos: $inside.before(depth), node: parent, depth };
  }
  return result;
}

/**
 * Run `command` over the whole of a selected block's text, as a text-range
 * selection already does for a list spanning several items (Tiptap's
 * `toggleList`/`setNode` find the parent list from the selection's own
 * start, which for a node selection sits outside the list, so they fall
 * back to `clearNodes` and act only on the block's first child); then
 * select what the command produced. The block's own text-range edges
 * (`selectionTextRange`, already computed to run the command over all of
 * it), not the NodeSelection's outer edges, are what gets mapped through
 * the command's steps: the outer edges sit on wrapper boundaries a lift or
 * a merge removes or restructures, where position mapping has no single
 * right answer, while the inner edges stay inside surviving text and map
 * cleanly. `wholeBlockAt` on the mapped edges afterward finds the block the
 * result stayed, the list it was joined into, or the list or quote that
 * now holds only it, even when that wrapping leaves the mapped edges inside
 * an inner block
 * (a paragraph turned into a list, a quote turned into a heading); with no
 * such ancestor (it dissolved into several sibling blocks), a text
 * selection over everything the change produced takes its place. Several
 * blocks selected together run the command over the text from the first's
 * start to the last's end, and are selected again as the run of siblings
 * holding that text afterward.
 */
function applyToWholeBlock(editor: Editor, command: (editor: Editor) => void) {
  const { selection, doc } = editor.state;
  if (!(selection instanceof NodeSelection || selection instanceof BlockSelection)) {
    command(editor);
    return;
  }
  const several = selection instanceof BlockSelection;
  const range = selectionTextRange(editor);
  editor.view.dispatch(editor.state.tr.setSelection(TextSelection.create(doc, range.from, range.to)));
  let mappedFrom = range.from;
  let mappedTo = range.to;
  const track = ({ transaction }: { transaction: Transaction }) => {
    mappedFrom = transaction.mapping.map(mappedFrom, -1);
    mappedTo = transaction.mapping.map(mappedTo, 1);
  };
  editor.on("transaction", track);
  command(editor);
  editor.off("transaction", track);
  const after = editor.state.doc;
  mappedFrom = Math.max(0, Math.min(mappedFrom, after.content.size));
  mappedTo = Math.max(mappedFrom, Math.min(mappedTo, after.content.size));
  // Blocks selected together stay selected as the run of siblings the change left their text in.
  const run = several ? after.resolve(mappedFrom).blockRange(after.resolve(mappedTo)) : null;
  const blocks = run ? selectBlocks(after, run.start, run.end) : null;
  const block = blocks ? null : wholeBlockAt(after, mappedFrom, mappedTo);
  const selectionAfter = blocks ?? (block ? NodeSelection.create(after, block.pos) : TextSelection.between(after.resolve(mappedFrom), after.resolve(mappedTo), 1));
  editor.view.dispatch(editor.state.tr.setSelection(selectionAfter));
}

function selectionShows(editor: Editor, host: ChromeHost): boolean {
  const { selection } = editor.state;
  if (selection.empty) return false;
  // Read-only, the toolbar exists only to comment, and the surface never takes focus.
  if (editor.isEditable ? !editor.view.hasFocus() : !host.props().onCreateComment) return false;
  if (selection instanceof CellSelection) return false;
  if (selection instanceof NodeSelection || selection instanceof BlockSelection) {
    // Selected blocks: only what applies to all of them. An inline node (a formula, a chip) has no toolbar.
    if (!blocksOf(editor)) return false;
    const { onCreateComment, onViewInSource } = host.props();
    if (scopeOf(editor) === "other" && !onCreateComment && !(editor.isEditable && onViewInSource)) return false;
    return !host.request || host.request.kind === "find";
  }
  if (editor.isEditable && selection.$from.parent.type.spec.code) return false;
  return !host.request || host.request.kind === "find";
}

/** Report where the selection starts in the Markdown, publishing a pending edit first (R-SRC-11). */
function viewInSource(editor: Editor, host: ChromeHost) {
  const map = host.sourceMap(true);
  if (!map) return;
  const { from } = selectionTextRange(editor);
  // Where the selection start has no exact place (inside syntax), its block's start.
  const offset = map.positionToOffset(from) ?? map.blockRange(editor.state.doc.resolve(from).index(0))?.from;
  if (offset != null) host.props().onViewInSource?.(offset);
}

export function SelectionToolbar({ editor, host }: { editor: Editor; host: ChromeHost }) {
  const { t, i18n } = useLingui();
  // The toolbar steps aside while the link editor it opened is showing.
  useChromeRequest(host);
  const state = useEditorState({
    editor,
    selector: ({ editor: current }) => ({
      marks: TOOLBAR_MARKS.map(({ mark }) => current.isActive(mark)),
      scope: scopeOf(current),
      block: TOOLBAR_BLOCK_TYPES.find((type) => BLOCK_COMMANDS[type.id].active(current))?.id ?? "text",
      link: current.isActive("link"),
    }),
  });
  // The toolbar floats in a layer of its own (outside the scrolling article so
  // it is never clipped). The menu decides it lost focus by whether focus left
  // that layer, so the block type menu mounts inside it too.
  const [layer] = useState(() => {
    const element = document.createElement("div");
    element.className = "lx-md-toolbar-layer";
    return element;
  });
  useLayoutEffect(() => {
    document.body.append(layer);
    return () => layer.remove();
  }, [layer]);
  const { onCreateComment, onViewInSource, annotationComposer } = host.props();
  const editable = editor.isEditable;
  // Selected blocks show only what applies to all of them; a text range shows everything.
  const scope = state.scope;
  const styled = editable && scope !== "other";
  const inlineOnly = editable && scope === "range";
  return (
    <BubbleMenu
      editor={editor}
      className={`lx-md-toolbar ${popupMotionClassName}`}
      role="toolbar"
      aria-label={t`Formatting`}
      appendTo={() => layer}
      updateDelay={0}
      shouldShow={({ editor: current }) => selectionShows(current as Editor, host)}
      options={{ placement: "top", offset: 8, flip: true }}
      data-side="top"
    >
      {styled && <><BlockTypeMenu active={state.block} container={layer} onSelect={(type) => applyToWholeBlock(editor, BLOCK_COMMANDS[type].apply)} />
      <ToolbarDivider />
      {TOOLBAR_MARKS.map(({ mark, label, icon: Icon }, index) => (
        <ToolbarButton key={mark} label={i18n._(label)} pressed={state.marks[index]} onPress={() => editor.chain().focus().toggleMark(mark).run()}>
          <Icon aria-hidden="true" />
        </ToolbarButton>
      ))}
      {inlineOnly && <><ToolbarDivider />
      <ToolbarButton label={t`Insert link`} pressed={state.link} onPress={() => requestLinkEditor(editor, host)}>
        <Link aria-hidden="true" />
      </ToolbarButton>
      <ToolbarButton label={t`Convert selection to footnote`} onPress={() => convertToFootnote(editor)}>
        <Superscript aria-hidden="true" />
      </ToolbarButton>
      <ToolbarButton label={t`Convert selection to inline math`} onPress={() => convertToMath(editor)}>
        <Radical aria-hidden="true" />
      </ToolbarButton></>}</>}
      {styled && (onCreateComment || onViewInSource) && <ToolbarDivider />}
      {onCreateComment && (
        <ToolbarButton label={annotationComposer ? t`Annotate` : t`Comment`} onPress={() => requestComment(host)}>
          {annotationComposer ? <MessageSquareText aria-hidden="true" /> : <MessageSquarePlus aria-hidden="true" />}
        </ToolbarButton>
      )}
      {editable && onViewInSource && (
        <ToolbarButton label={t`View in source Markdown`} onPress={() => viewInSource(editor, host)}>
          <FileCode aria-hidden="true" />
        </ToolbarButton>
      )}
    </BubbleMenu>
  );
}
