/**
 * The modal forms that create or rename something: the new-project dialog, the
 * rename dialog (files, folders, labels, citation keys, environments), the Add
 * papers sheet, the linked library's and the bibliography entry editor, with the literature
 * discovery panel that feeds them; the question an import asks about names
 * already in its folder; plus the TeX toolchain setup and package-install
 * dialogs.
 */
import { lazy, Suspense, useEffect } from "react";
import { closeBibReview, endBibTurn, loadHeldBibliographies, useBibReview } from "../agent/bib-turn-guard";
import { LazyMount } from "../components/lazy-mount";
import { NewProjectDialog } from "../project/project-dialogs";
import type { ProjectVenue, RenameTarget } from "../app-types";
import { TexDependencyInstaller } from "../build/tex-dependency-installer";
import { TexSetupWizard } from "../build/tex-setup-wizard";
import type { PaperSummary } from "../app-types";
import type { ReferenceImport } from "./use-reference-import";
import type { TexSetup } from "./use-tex-setup";
import type { ImportConflictRequest } from "./use-project-tree";
import type { OpenFolderConfirmRequest } from "../project/open-folder-confirm-dialog";

const BibEntryDialog = lazy(() =>
  import("../papers/bib-entry-dialog").then((module) => ({ default: module.BibEntryDialog })),
);
const AddPapersSheet = lazy(() =>
  import("../papers/add-papers-sheet").then((module) => ({ default: module.AddPapersSheet })),
);
const LinkedLibrarySheet = lazy(() =>
  import("../papers/linked-library-sheet").then((module) => ({ default: module.LinkedLibrarySheet })),
);
const AgentBibReviewSheet = lazy(() =>
  import("../agent/agent-bib-review-sheet").then((module) => ({ default: module.AgentBibReviewSheet })),
);
const ImportConflictDialog = lazy(() => import("../project/import-conflict-dialog"));
const OpenFolderConfirmDialog = lazy(() => import("../project/open-folder-confirm-dialog"));
const RenameDialog = lazy(() => import("../project/rename-dialog").then((module) => ({ default: module.RenameDialog })));
const LiteratureDiscoveryPanel = lazy(() =>
  import("../papers/literature-discovery-panel").then((module) => ({ default: module.LiteratureDiscoveryPanel })),
);

/** The new-project form; every edit clears the previous attempt's error. */
export type CreateProjectForm = { open: boolean; error: string | null; name: string; venue: ProjectVenue };

export function AppProjectDialogs({
  references, papers, importedArxivIds, lifecycle, rename, importConflict,
}: {
  references: ReferenceImport;
  papers: readonly PaperSummary[];
  importedArxivIds: Set<string>;
  lifecycle: {
    createForm: CreateProjectForm;
    updateCreateForm: (update: Partial<CreateProjectForm>) => void;
    createProject: () => Promise<void>;
    openFolderConfirm?: OpenFolderConfirmRequest | null;
  };
  rename: {
    target: RenameTarget | null;
    error: string | null;
    submit: (name: string) => Promise<void>;
    close: () => void;
  };
  importConflict: ImportConflictRequest | null;
}) {
  const { createForm, updateCreateForm, createProject, openFolderConfirm } = lifecycle;
  const { bibEntry, setLiteratureOpen, addSheet, linkedLibrary } = references;
  const bibRoot = references.projectRoot;
  const bibReview = useBibReview(bibRoot);
  // Changes an earlier session's turn left held for review. Leaving the
  // project checks its turn, whose end the panel may never report.
  useEffect(() => {
    if (!bibRoot) return;
    void loadHeldBibliographies(bibRoot).catch(() => {});
    return () => { void endBibTurn(bibRoot); };
  }, [bibRoot]);
  return (
    <>
      <LazyMount when={addSheet.open}>
        <AddPapersSheet
          key={addSheet.key}
          seed={addSheet.seed}
          papers={papers}
          importing={references.importing}
          onResolve={references.resolveBibQuery}
          onInspectPdf={references.inspectLocalPdf}
          onAdd={references.addPapers}
          onStop={references.cancelImport}
          onEnterManually={() => {
            references.closeAddSheet();
            references.enterBibEntryManually();
          }}
          onLinkLibrary={() => {
            references.closeAddSheet();
            references.openLinkedLibrary();
          }}
          onClose={references.closeAddSheet}
        />
      </LazyMount>
      <LazyMount when={linkedLibrary.open && Boolean(references.projectRoot)}>
        <LinkedLibrarySheet
          key={linkedLibrary.key}
          projectRoot={references.projectRoot ?? ""}
          bibliography={references.bibliography}
          onRewrite={references.rewriteBibliography}
          onClose={references.closeLinkedLibrary}
        />
      </LazyMount>
      <LazyMount when={bibReview !== null}>
        {bibRoot && bibReview && (
          <AgentBibReviewSheet
            key={bibRoot}
            projectRoot={bibRoot}
            held={bibReview}
            onRewrite={references.rewriteBibliography}
            onClose={() => closeBibReview(bibRoot)}
          />
        )}
      </LazyMount>
      <Suspense fallback={null}>
        <BibEntryDialog
          key={bibEntry.key}
          open={bibEntry.open}
          busy={bibEntry.busy}
          error={bibEntry.error}
          mode={bibEntry.mode}
          initialResolveQuery={bibEntry.resolveSeed}
          initialDraft={bibEntry.initial}
          onClose={() => {
            if (!bibEntry.busy) references.setBibEntry({ open: false });
          }}
          onResolve={references.resolveBibQuery}
          onSave={(draft, insertCite) => { void references.saveBibEntry(draft, insertCite); }}
        />
      </Suspense>
      <LazyMount when={references.literatureOpen}>
        <LiteratureDiscoveryPanel
          key={references.literatureSeed.key}
          initialQuery={references.literatureSeed.query}
          onClose={() => setLiteratureOpen(false)}
          importedIds={importedArxivIds}
          onImportArxiv={async (arxivId) => Boolean((await references.importReference(arxivId))?.citationKey)}
          onAddBib={(query) => {
            setLiteratureOpen(false);
            references.openBibEntry(query);
          }}
        />
      </LazyMount>
      <NewProjectDialog
        open={createForm.open}
        currentProject
        projectName={createForm.name}
        setProjectName={(name) => updateCreateForm({ name })}
        projectVenue={createForm.venue}
        setProjectVenue={(venue) => updateCreateForm({ venue })}
        error={createForm.error}
        onCreate={createProject}
        onClose={() => updateCreateForm({ open: false })}
      />
      <LazyMount when={importConflict !== null}>
        {importConflict && <ImportConflictDialog request={importConflict} />}
      </LazyMount>
      <LazyMount when={Boolean(openFolderConfirm)}>
        {openFolderConfirm && <OpenFolderConfirmDialog request={openFolderConfirm} />}
      </LazyMount>
      <LazyMount when={rename.target !== null}>
        {rename.target && (
          <RenameDialog target={rename.target} error={rename.error} onRename={rename.submit} onClose={rename.close} />
        )}
      </LazyMount>
    </>
  );
}

export function TexSetupDialogs({ setup }: { setup: TexSetup }) {
  return (
    <>
      <TexSetupWizard
        open={setup.wizardOpen}
        report={setup.doctorReport}
        checking={setup.doctorBusy}
        paperToolsNeeded={setup.paperToolsNeeded}
        onClose={setup.closeWizard}
        onRecheck={() => setup.runDoctor({ openWizardIfMissing: true })}
      />
      <TexDependencyInstaller status={setup.install} onClose={setup.closeInstall} onRetry={setup.installDependency} />
    </>
  );
}
