import { invoke } from "@tauri-apps/api/core";
import type { RefObject } from "react";
import type { PaperSummary, ProjectSnapshot } from "../app-types";

/**
 * After the Agent repaired a build error: the open file is re-read when the
 * writer has not touched it since the last save, then the project builds
 * again. Each wait checks that the same project and operation still own the
 * window, so a project switched meanwhile is left alone.
 */
export async function landCompileRepair(deps: {
  projectRef: RefObject<ProjectSnapshot | null>;
  generationRef: RefObject<number>;
  refreshProject: (options: { expectedRoot: string; generation: number }) => Promise<unknown>;
  activeFileRef: RefObject<string>;
  activeAssetRef: RefObject<unknown>;
  sourceRef: RefObject<string>;
  savedSourceRef: RefObject<string>;
  activePaper: PaperSummary | null;
  accept: (path: string, content: string, kind: "clean") => void;
  compileRef: RefObject<() => Promise<unknown>>;
}) {
  const { projectRef, generationRef, activeFileRef, sourceRef, savedSourceRef } = deps;
  const root = projectRef.current?.root;
  const generation = generationRef.current;
  if (!root) return;
  const owns = () => projectRef.current?.root === root && generationRef.current === generation;
  await deps.refreshProject({ expectedRoot: root, generation });
  if (!owns()) return;
  const path = activeFileRef.current;
  const clean = () => activeFileRef.current === path && sourceRef.current === savedSourceRef.current;
  if (!deps.activePaper && !deps.activeAssetRef.current && path && clean()) {
    const content = await invoke<string>("read_project_file", { path, projectRoot: root });
    if (!owns()) return;
    deps.accept(path, content, "clean");
  }
  if (owns()) await deps.compileRef.current();
}
