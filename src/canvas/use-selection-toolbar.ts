/**
 * The source editor's selection toolbar: where it sits for the selection, as
 * the selection, the document and the editor's place on screen change, and
 * when it goes away.
 */
import { useCallback, useEffect, useReducer, type RefObject } from "react";
import type { EditorView, ViewUpdate } from "@codemirror/view";
import { createStore, type StoreApi } from "zustand/vanilla";
import { SELECTION_TOOLBAR_SURFACES } from "../editor/latex/latex-selection-toolbar";
import { selectionToolbarPlacement, type SelectionToolbarPlacement } from "../editor/latex/selection-toolbar-placement";
import { pointerSelectionSettled } from "../editor/pointer-selection";
import { onLayoutChange } from "../app/effect-helpers";
import { useStoreSlice } from "../hooks/use-store-slice";

/**
 * A scroll with a selection held places the toolbar again on each editor
 * update, and only the toolbar reads where it sits. Kept as the canvas's
 * state, each placement rendered the whole canvas again (perf-bench's
 * `source-scroll-selected`); in this store, the canvas renders only when the
 * toolbar comes or goes.
 */
type SelectionToolbarState = {
  /** The placement shown, or on its way to the screen; null once dismissed. */
  placement: SelectionToolbarPlacement | null;
};

export type SelectionToolbarStore = StoreApi<SelectionToolbarState>;

const createSelectionToolbarStore = (): SelectionToolbarStore => createStore<SelectionToolbarState>(() => ({ placement: null }));
const keepStore = (store: SelectionToolbarStore) => store;
const toolbarShown = (state: SelectionToolbarState) => state.placement !== null;
export const toolbarPlacement = (state: SelectionToolbarState) => state.placement;

export function useSelectionToolbar() {
  // Made once per mount and kept: nothing is ever dispatched to this reducer.
  const [store] = useReducer(keepStore, null, createSelectionToolbarStore);
  const shown = useStoreSlice(store, toolbarShown);
  const dismiss = useCallback(() => store.setState({ placement: null }), [store]);
  const update = useCallback((view: EditorView, path: string) => {
    const next = selectionToolbarPlacement(view, path, store.getState().placement);
    if (!next) return dismiss();
    store.setState({ placement: next });
  }, [dismiss, store]);
  /** Its answer to a source editor update; `path` is the file the canvas shows. */
  const follow = useCallback((editorUpdate: ViewUpdate, path: string) => {
    const { view } = editorUpdate;
    // Focus moving to another control (a tab, a panel, a command) hides
    // the toolbar; its own menus and the link field keep it.
    const focused = view.dom.ownerDocument.activeElement;
    const focusLeft = editorUpdate.focusChanged && focused && focused !== view.dom.ownerDocument.body
      && !view.dom.contains(focused) && !focused.closest(SELECTION_TOOLBAR_SURFACES);
    if (focusLeft) dismiss();
    // A dismissed toolbar stays dismissed until the selection changes. The
    // blur that follows a click outside (which dismissed it) used to show
    // it again, left floating over whatever panel replaced the editor. A
    // selection being dragged out never gets here (use-source-session.ts):
    // the update that ends the drag places the toolbar for it.
    else if (editorUpdate.selectionSet || editorUpdate.docChanged || pointerSelectionSettled(editorUpdate) || store.getState().placement) {
      update(view, path);
    }
  }, [dismiss, store, update]);
  return { store, shown, dismiss, update, follow };
}

/**
 * Keeps a shown toolbar on its selection while the source editor's box moves
 * or resizes, and drops it when the file changes or the source editor goes.
 */
export function useSelectionToolbarOnScreen(
  toolbar: ReturnType<typeof useSelectionToolbar>,
  viewRef: RefObject<EditorView | null>,
  activeFile: string,
  sourceHidden: boolean,
) {
  const { store, update, dismiss } = toolbar;
  useEffect(() => onLayoutChange(
    [viewRef.current?.dom.closest(".source-editor")],
    () => {
      const { placement } = store.getState();
      const view = viewRef.current;
      if (placement && view) update(view, placement.path);
    },
  ), [activeFile, store, update, viewRef]);
  useEffect(dismiss, [activeFile, dismiss, sourceHidden]);
}
