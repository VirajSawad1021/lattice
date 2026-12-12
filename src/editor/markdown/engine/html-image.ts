/**
 * An HTML `<img>` read as an image node, and what an image's attributes mean.
 *
 * Clean implementation for Lattice; spec: docs/visual-editor-spec.md.
 */
import type { JSONContent } from "@tiptap/core";
import { readOpenTag } from "./mdx-components";

const IMAGE_PROPS = new Set(["src", "alt", "title", "width", "align"]);

/** The meaning of an image's attributes, to tell whether its authored source still describes it. */
export const imageKey = (attrs: { src?: unknown; alt?: unknown; title?: unknown; width?: unknown; align?: unknown }) => JSON.stringify([
  attrs.src ?? "", attrs.alt || null, attrs.title || null, attrs.width ?? null, attrs.align ?? null,
]);

/**
 * An HTML `<img>` with only the attributes Lattice writes (`src`, `alt`,
 * `title`, `width`, `align`) as an image node; any other tag, or an image with
 * other attributes, stays source (R-BLK-3, §11.5).
 */
export function htmlImage(source: string): JSONContent | null {
  const trimmed = source.trim();
  if (!/^<img[\s/>]/i.test(trimmed)) return null;
  const tag = readOpenTag(trimmed, 0);
  if (!tag || tag.end !== trimmed.length || tag.name.toLowerCase() !== "img") return null;
  const values: Record<string, string | number | null> = {};
  for (const prop of tag.props) {
    if (!IMAGE_PROPS.has(prop.name) || prop.name in values) return null;
    if (prop.kind === "string") values[prop.name] = prop.value;
    else if (prop.kind === "number" && prop.name === "width" && Number.isInteger(prop.value) && prop.value > 0) values.width = prop.value;
    else return null;
  }
  if (typeof values.width === "string") {
    if (!/^\d+$/.test(values.width)) return null;
    values.width = Number(values.width);
  }
  if (values.align != null && !["left", "center", "right"].includes(String(values.align))) return null;
  const attrs = {
    src: String(values.src ?? ""),
    alt: values.alt == null ? null : String(values.alt),
    title: values.title == null ? null : String(values.title),
    width: (values.width as number | undefined) ?? null,
    align: (values.align as string | undefined) ?? null,
  };
  return { type: "image", attrs: { ...attrs, source: trimmed, sourceKey: imageKey(attrs), html: true } };
}
