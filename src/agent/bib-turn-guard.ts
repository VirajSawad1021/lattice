// The bibliography turn guard's front end (src-tauri/lattice-core/src/bib_turn_guard.rs).
// Where the Agent runs without the sandbox that refuses .bib writes, Lattice
// remembers each bibliography when a turn starts and, when the turn ends,
// puts back what the Agent changed on its own. Those changes wait here for
// the writer's review (agent-bib-review-sheet.tsx). The Rust side decides
// whether a project is guarded at all (`begin` answers false where the sandbox
// keeps the bibliographies) and whether a turn is still running (`end` answers
// null while the agent service names one).
import { invoke } from "@tauri-apps/api/core";
import { useSyncExternalStore } from "react";
import { msg } from "@lingui/core/macro";
import { toMessage } from "../app-utils";
import { showError } from "../app/notify";
import { i18n } from "../i18n";

/** One bibliography the Agent changed by its own route: before, and as it left it. `null` is no file. */
export type HeldBibliography = { id: string; path: string; baseline: string | null; agent: string | null };

type Guarded = {
  /**
   * `unguarded`: this turn needs no guard, or none could be made. `failed`: the
   * last end could not check the files; the next turn begins again.
   */
  phase: "idle" | "open" | "unguarded" | "failed";
  /** An end is on its way, so a turn reported running now must begin after it. */
  closing: boolean;
  settling: Promise<unknown>;
  ending?: Promise<BibTurnEnd>;
  recheck?: number;
};

/**
 * What an end left: the bibliographies put back (or never guarded), a turn
 * the service still names, or files that could not be checked.
 */
export type BibTurnEnd = "ended" | "running" | "failed";

// A thread the panel stops showing reports no end, so a guard the service
// still names a turn for is asked about again.
export const BIB_RECHECK_MS = 5_000;

const projects = new Map<string, Guarded>();
const reviews = new Map<string, HeldBibliography[]>();
const listeners = new Set<() => void>();

/** Put what the project has waiting in front of the writer; nothing waiting closes the review. */
function showBibReview(root: string, held: HeldBibliography[]) {
  if (held.length) reviews.set(root, held);
  else reviews.delete(root);
  for (const listener of listeners) listener();
}

export function closeBibReview(root: string) {
  showBibReview(root, []);
}

/** The review waiting for the writer of the project at `root`, if any. */
export function useBibReview(root: string | null): HeldBibliography[] | null {
  return useSyncExternalStore(
    (listener) => { listeners.add(listener); return () => { listeners.delete(listener); }; },
    () => (root && reviews.get(root)) || null,
    () => null,
  );
}

/** Whether a guarded turn is open on the project, whose bibliographies are not yet put back. */
export function bibTurnOpen(root: string): boolean {
  return projects.get(root)?.phase === "open";
}

/** A turn is running in the project at `root`: guard it if it needs guarding. */
export function beginBibTurn(root: string): Promise<unknown> {
  let project = projects.get(root);
  if (!project) {
    project = { phase: "idle", closing: false, settling: Promise.resolve() };
    projects.set(root, project);
  }
  const state = project;
  if ((state.phase === "open" || state.phase === "unguarded") && !state.closing) return state.settling;
  state.phase = "open";
  state.closing = false;
  state.settling = state.settling.then(() => invoke<boolean>("agent_bib_guard_begin", { projectRoot: root })).then(
    (guarded) => { if (!guarded) state.phase = "unguarded"; },
    (reason: unknown) => {
      // The end that follows resets the phase, so the next turn begins again.
      state.phase = "unguarded";
      showError(i18n._(msg`Lattice could not save a copy of this project's .bib files before the Agent's turn, so it will not review the Agent's changes to them this time. Check your .bib files once the turn ends; Lattice tries again at the next turn. Reason: ${toMessage(reason)}`));
    },
  );
  return state.settling;
}

/**
 * A turn of the project at `root` may have ended. Once no turn of it is live,
 * put back what the Agent changed itself and open the review for it.
 */
export function endBibTurn(root: string): Promise<BibTurnEnd> {
  const project = projects.get(root);
  if (!project) return Promise.resolve("ended");
  if (project.closing && project.ending) return project.ending;
  if (project.phase === "failed") return Promise.resolve("failed");
  if (project.phase === "idle") return Promise.resolve("ended");
  window.clearTimeout(project.recheck);
  project.closing = true;
  const ending = project.settling.then(async (): Promise<BibTurnEnd> => {
    const held = project.phase === "unguarded"
      ? []
      : await invoke<HeldBibliography[] | null>("agent_bib_guard_end", { projectRoot: root });
    // A turn that started meanwhile has its own begin queued behind this.
    const superseded = !project.closing;
    project.closing = false;
    if (held === null) {
      project.recheck = window.setTimeout(() => void endBibTurn(root), BIB_RECHECK_MS);
      return "running";
    }
    if (!superseded) project.phase = "idle";
    if (held.length) showBibReview(root, held);
    return "ended";
  }).catch((reason: unknown): BibTurnEnd => {
    const superseded = !project.closing;
    project.closing = false;
    // Rust has dropped the turn, so the next one has to begin again.
    if (!superseded) project.phase = "failed";
    // The writer has to know a bibliography may still hold the Agent's text.
    showError(i18n._(msg`Lattice could not check this turn's bibliography changes, so a .bib file may still hold text the Agent wrote itself. Check your .bib files; Lattice tries again at the next turn. Reason: ${toMessage(reason)}`));
    return "failed";
  });
  project.settling = project.ending = ending;
  return ending;
}

/** The panel reported a thread idle: check every project still guarded. */
export function settleBibTurns() {
  for (const root of projects.keys()) void endBibTurn(root);
}

/** What the project's earlier turns left held, for when the project opens. */
export async function loadHeldBibliographies(root: string): Promise<void> {
  const held = await invoke<HeldBibliography[]>("agent_bib_guard_pending", { projectRoot: root });
  if (held.length) showBibReview(root, held);
}

/** The writer accepted or discarded the changes `ids`. */
export async function resolveHeldBibliographies(root: string, ids: string[]): Promise<void> {
  showBibReview(root, await invoke<HeldBibliography[]>("agent_bib_guard_resolve", { projectRoot: root, ids }));
}
