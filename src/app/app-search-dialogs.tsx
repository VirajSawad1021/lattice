/**
 * The search surfaces.
 *
 * `AppSearchDialogs` holds the ones that resolve to a place in the open
 * document set — quick open, go to symbol, go to line, and the two insert
 * pickers. `AppProjectSearchDialogs` renders the two that run a query across
 * the whole project, find and replace, whose queries useProjectSearch runs.
 */
import { lazy } from "react";
import { useLingui } from "@lingui/react/macro";
import { GotoLineDialog } from "../editor/goto-line-dialog";
import { QuickOpenDialog } from "../project/quick-open-dialog";
import { SearchPickerDialog, type SearchPickerItem } from "../components/ui/search-picker-dialog";
import { CitationPicker } from "./citation-picker";
import { parsePaperLinkPath } from "../papers/paper-link";
import { paperBylineAuthors } from "../papers/paper-identity";
import { flattenOutline, type OutlineNode } from "../editor/latex/latex-outline";
import type { ProjectSearch } from "./use-project-search";
import { referenceKindLabel, type CitationInfo, type ReferenceInfo } from "../editor/latex/latex-text";
import { isProjectAssetFilePath } from "../app-utils";
import { collectFilePaths } from "./workspace-restore";
import { useTrellisController } from "../trellis/trellis-controller";
import { LazyMountOnce } from "../components/lazy-mount";
import type { EditorPosition, FileNode, OpenProjectFile } from "../app-types";

// Find and Replace in project load on their first opening: neither is part of
// what a window needs to start. Each stays mounted after that, since both keep
// their last query (and Replace its options) across closing.
const ProjectFindDialog = lazy(() => import("../project/project-find-dialog").then((module) => ({ default: module.ProjectFindDialog })));
const ProjectReplaceDialog = lazy(() => import("../project/project-replace-dialog").then((module) => ({ default: module.ProjectReplaceDialog })));

/** The navigation dialogs; at most one is open at a time. */
export type SearchDialog = "quick-open" | "goto-symbol" | "goto-line" | "cite" | "ref";

export function AppSearchDialogs({ open, setOpen, activeFile, openProjectFile, outlineNodes, liveReferences, ...props }: {
  open: SearchDialog | null;
  setOpen: (dialog: SearchDialog | null) => void;
  activeFile: string;
  /** The document a `:line` jump lands in (the one on screen), or null when what is shown has no lines. */
  lineTarget: string | null;
  files: FileNode[];
  citations: CitationInfo[];
  citationKeys: string[];
  editorPosition: EditorPosition | null;
  liveReferences: ReferenceInfo[];
  outlineNodes: OutlineNode[];
  source: string;
  openProjectAsset: (path: string) => Promise<boolean>;
  openProjectFile: OpenProjectFile;
  prewarmLikelyProjectFile: (path: string) => void;
  /** Write a citation or a `\ref{key}` at the editor caret; a citation also ticks Get started's Cite. */
  insertAtCaret: (text: string, citation: boolean) => void;
  goToLine: (line: number) => void;
  /** The files visited this session, newest first (quick open's Recent). */
  recentPaths: () => string[];
}) {
  const { t } = useLingui();
  const trellis = useTrellisController();
  const close = () => setOpen(null);
  /** Every pick closes the dialog on screen before acting on it. */
  const closeThen = <A extends unknown[]>(act: (...args: A) => void) => (...args: A) => {
    close();
    act(...args);
  };
  // Items are derived only for the dialog on screen.
  const symbolItems = (): SearchPickerItem[] => [
    ...flattenOutline(outlineNodes).filter((node) => node.kind !== "input").map((node) => ({
      id: `section:${node.id}`,
      label: node.title,
      detail: `${node.path || activeFile}:${node.line}`,
      group: t`Section`,
    })),
    ...liveReferences.map((reference) => {
      const title = reference.title || referenceKindLabel(reference.kind);
      return {
        id: `label:${reference.path}:${reference.label}`,
        label: reference.label,
        detail: `${reference.path}:${reference.line}${title !== reference.label ? `, ${title}` : ""}`,
        group: t`Label`,
      };
    }),
  ];
  const goToSymbol = (item: SearchPickerItem) => {
    if (item.id.startsWith("section:")) {
      const node = flattenOutline(outlineNodes).find((entry) => `section:${entry.id}` === item.id);
      if (node) void openProjectFile(node.path || activeFile, { line: node.line });
      return;
    }
    const reference = liveReferences.find((entry) => `label:${entry.path}:${entry.label}` === item.id);
    if (reference) void openProjectFile(reference.path, { line: reference.line });
  };
  const citationItems = (): SearchPickerItem[] => props.citations.length
    ? props.citations.map((citation) => ({
      id: `cite:${citation.key}`,
      label: citation.key,
      detail: [citation.title, paperBylineAuthors({ authors: citation.authors }), citation.year].filter(Boolean).join(", "),
      group: t`Citation`,
    }))
    : props.citationKeys.map((key) => ({ id: `cite:${key}`, label: key, group: t`Citation` }));
  const referenceItems = (): SearchPickerItem[] => liveReferences.map((reference) => ({
    id: `ref:${reference.path}:${reference.label}`,
    label: reference.label,
    detail: `${reference.path}:${reference.line}`,
    group: t`Reference`,
  }));
  return (
    <>
      <QuickOpenDialog
        open={open === "quick-open"}
        paths={open === "quick-open" ? collectFilePaths(props.files, (node) => Boolean(node.path)) : []}
        recent={open === "quick-open" ? props.recentPaths() : []}
        current={activeFile}
        lineTarget={props.lineTarget}
        symbols={symbolItems}
        onClose={close}
        onIntent={props.prewarmLikelyProjectFile}
        onOpen={closeThen((path: string, line?: number) => {
          // A quick look: its panel's preview tab (trellis-tab-policy.ts).
          trellis?.tabs.preview(path);
          if (isProjectAssetFilePath(path)) void props.openProjectAsset(path);
          else void openProjectFile(path, line ? { line } : undefined);
        })}
        onSymbol={closeThen(goToSymbol)}
        onLine={closeThen(props.goToLine)}
      />
      <SearchPickerDialog
        open={open === "goto-symbol"}
        title={t`Go to symbol`}
        placeholder={t`Go to section or label…`}
        items={open === "goto-symbol" ? symbolItems() : []}
        onClose={close}
        onSelect={closeThen(goToSymbol)}
      />
      <CitationPicker
        open={open === "cite"}
        items={open === "cite" ? citationItems() : []}
        onClose={close}
        onInsert={closeThen((citation: string) => props.insertAtCaret(citation, true))}
      />
      <SearchPickerDialog
        open={open === "ref"}
        title={t`Insert reference`}
        placeholder={t({ message: "Insert \\ref{…}" })}
        items={open === "ref" ? referenceItems() : []}
        onClose={close}
        onSelect={closeThen((item) => props.insertAtCaret(`\\ref{${item.label}}`, false))}
      />
      <GotoLineDialog
        open={open === "goto-line"}
        line={props.editorPosition?.line ?? 1}
        // Counted only while open: splitting a long document per keystroke is not free.
        maxLine={open === "goto-line" ? Math.max(1, props.source.split("\n").length) : 1}
        onClose={close}
        onGoto={closeThen(props.goToLine)}
      />
    </>
  );
}

export function AppProjectSearchDialogs({ search, ...props }: {
  search: ProjectSearch;
  openMarkdownProjectPath: (path: string) => void;
  openProjectFile: OpenProjectFile;
}) {
  const { find, replace } = search;
  const trellis = useTrellisController();
  return (
    <>
      <LazyMountOnce when={find.open}>
        <ProjectFindDialog
          open={find.open}
          busy={find.busy}
          error={find.error}
          hits={find.hits}
          seed={find.seed}
          onClose={search.closeFind}
          onSearch={search.search}
          onOpenHit={(path, line) => {
            if (parsePaperLinkPath(path)) props.openMarkdownProjectPath(path);
            else {
              // Each hit looked at takes the place of the last one's preview tab.
              trellis?.tabs.preview(path);
              void props.openProjectFile(path, { line });
            }
          }}
        />
      </LazyMountOnce>
      <LazyMountOnce when={replace.open}>
        <ProjectReplaceDialog
          open={replace.open}
          busy={replace.busy}
          error={replace.error}
          preview={replace.preview}
          onClose={search.closeReplace}
          onOpenMatch={(path, line) => {
            void props.openProjectFile(path, { line });
          }}
          onPreview={(query, options) => void search.previewReplace(query, options)}
          onReplace={(query, replacement, options) => void search.applyReplace(query, replacement, options)}
        />
      </LazyMountOnce>
    </>
  );
}
