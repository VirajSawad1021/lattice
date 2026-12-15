import { isOpenSlideDeckPath } from "../app-utils";
import { isSpreadsheetPath } from "../editor/spreadsheet/spreadsheet-types";

export type StructuredDocumentKind = "board" | "spreadsheet" | "presentation";

export function structuredDocumentKind(path: string): StructuredDocumentKind | null {
  if (/\.excalidraw$/i.test(path)) return "board";
  if (isSpreadsheetPath(path)) return "spreadsheet";
  return isOpenSlideDeckPath(path) ? "presentation" : null;
}
