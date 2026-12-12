/**
 * The engine's `listFolds` prop for the island: the file's folds and the item it is zoomed into, which the owner
 * keeps outside the file (`md:list-folds { folds, zoom }`, `editor_panel/list_folds.rs`). One event can bring
 * both before a render (a find that jumps out of the zoom into a folded item's hidden text leaves the zoom and
 * unfolds the item), so each is posted with the other as the page last had it, not as the last render saw it.
 */
import { useLayoutEffect, useMemo } from "react";
import type { ListFold, ListFolds } from "../../../src/editor/markdown/engine/list-folds";

type Keep = {
  /** Keep what the engine reports in the page's own state. */
  send: (action: { type: "list-folds"; folds: ListFold[] } | { type: "list-zoom"; zoom: ListFold | null }) => void;
  post: (payload: { folds: readonly ListFold[]; zoom: ListFold | null }) => void;
  /** The zoom changed what the page draws. */
  zoomed: () => void;
};

let latest: { folds: readonly ListFold[]; zoom: ListFold | null } = { folds: [], zoom: null };
let keep: Keep | null = null;

export function useListFoldsProp(folds: readonly ListFold[], zoom: ListFold | null, path: string | undefined, handlers: Keep): ListFolds {
  useLayoutEffect(() => {
    latest = { folds, zoom };
    keep = handlers;
  });
  return useMemo((): ListFolds => ({
    folds,
    zoom,
    fileName: path?.split("/").pop(),
    onChange: (next) => {
      latest = { ...latest, folds: next };
      keep?.send({ type: "list-folds", folds: next });
      keep?.post(latest);
    },
    onZoom: (next) => {
      latest = { ...latest, zoom: next };
      keep?.send({ type: "list-zoom", zoom: next });
      keep?.post(latest);
      keep?.zoomed();
    },
  }), [folds, zoom, path]);
}
