/** The writer's `.bib` setting, as `citation_format.rs` saves it. */
export type FieldPreset = "full" | "common" | "minimal" | "custom";
export type NameOrder = "last-first" | "first-last" | "as-written";
export type CitationFormat = { preset: FieldPreset; customFields: string[]; nameOrder: NameOrder };

/** The optional fields a custom setting may keep (`KEEPABLE_FIELDS`). */
export const keepableFields = [
  "volume", "number", "pages", "doi", "url", "arxiv", "publisher", "editor", "series", "address",
  "month", "note",
] as const;

export const defaultCitationFormat: CitationFormat = {
  preset: "common",
  customFields: ["volume", "number", "pages", "doi", "url", "arxiv"],
  nameOrder: "last-first",
};

const presets: FieldPreset[] = ["full", "common", "minimal", "custom"];
const orders: NameOrder[] = ["last-first", "first-last", "as-written"];

/** A reading the backend could not make, or an older file, falls back field by field. */
export function parseCitationFormat(value: unknown): CitationFormat {
  const raw = (value && typeof value === "object" ? value : {}) as Record<string, unknown>;
  return {
    preset: presets.find((preset) => preset === raw.preset) ?? defaultCitationFormat.preset,
    customFields: Array.isArray(raw.customFields)
      ? raw.customFields.filter((field): field is string => typeof field === "string")
      : defaultCitationFormat.customFields,
    nameOrder: orders.find((order) => order === raw.nameOrder) ?? defaultCitationFormat.nameOrder,
  };
}
