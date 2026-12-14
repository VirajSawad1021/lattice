/**
 * Images pasted or dropped into the visual editor: each image file on the
 * clipboard, or dragged in from the Finder, is saved through the host's
 * importer (a project keeps them in `figures/`) and written where the caret
 * or the pointer was, as a Markdown image relative to the current file.
 *
 * A clipboard that holds words beside its image (a spreadsheet's cells, a
 * page copied from Word, which also put a picture of what was copied there)
 * pastes as words: only the file's own name or address is not counted as
 * words, since the Finder and a browser's Copy Image put those beside it.
 *
 * Clean implementation for Lattice; spec: docs/visual-editor-spec.md.
 */
import { t } from "@lingui/core/macro";
import { Extension } from "@tiptap/core";
import { Fragment, type Node as PmNode, type Slice } from "@tiptap/pm/model";
import { Plugin, PluginKey, Selection, TextSelection, type Transaction } from "@tiptap/pm/state";
import type { Mappable } from "@tiptap/pm/transform";
import type { EditorView } from "@tiptap/pm/view";
import { notifyError } from "../../../../telemetry/app-notify";
import { projectAssetMarkdownHref } from "../../markdown-link-routing";
import { isItem } from "../list-fold-model";
import type { ChromeHost } from "./chrome-host";
import { inItemText } from "./slash-items";

/**
 * A paste waiting on its imports: the file it was made in, the range it
 * replaces (a caret's is empty), and the selection at the time, all mapped
 * through every edit since, so the images land where the caret was even if
 * the text above changed meanwhile.
 */
type Pending = { path: string; from: number; to: number; anchor: number; head: number };
type PendingPastes = ReadonlyMap<number, Pending>;
type PasteMeta = { id: number; add?: Pending };

const imagePasteKey = new PluginKey<PendingPastes>("latticeImagePaste");
let nextPaste = 0;

/** The formats `import_image_bytes` keeps as they are. */
const KEPT_FORMAT = /^image\/(?:png|jpe?g|webp)$/i;
const IMAGE = /^image\//i;
const ADDRESS = /^(?:file|https?):\/\/\S+$/i;

/** The image files `data` carries: its files, or (where a browser lists them only there) its file items. */
function imageFiles(data: DataTransfer | null | undefined): File[] {
  if (!data) return [];
  const files = Array.from(data.files ?? []).filter((file) => IMAGE.test(file.type));
  if (files.length) return files;
  return Array.from(data.items ?? []).flatMap((item) => {
    const file = item.kind === "file" && IMAGE.test(item.type) ? item.getAsFile() : null;
    return file ? [file] : [];
  });
}

/** Whether the paste's text says more than the files' names and addresses. */
function carriesWords(slice: Slice, files: readonly File[]): boolean {
  let text = slice.content.textBetween(0, slice.content.size, "\n", "");
  for (const { name } of files) if (name) text = text.split(name).join(" ");
  return text.split(/\s+/).some((word) => word !== "" && !ADDRESS.test(word));
}

/**
 * `file` as the project keeps images: PNG, JPEG and WebP as they are, and
 * anything else the page can draw (a TIFF from Preview, a GIF, HEIC, SVG)
 * redrawn as a PNG, as the native app's clipboard import re-encodes it. Null
 * when the page cannot draw it.
 */
async function keptFormat(file: File): Promise<File | null> {
  if (KEPT_FORMAT.test(file.type)) return file;
  let url = "";
  try {
    url = URL.createObjectURL(file);
    const image = new Image();
    image.src = url;
    await image.decode();
    const canvas = document.createElement("canvas");
    canvas.width = image.naturalWidth;
    canvas.height = image.naturalHeight;
    // eslint-disable-next-line lingui/no-unlocalized-strings -- canvas context id
    const context = canvas.getContext("2d");
    if (!context || !canvas.width || !canvas.height) return null;
    context.drawImage(image, 0, 0);
    const png = await new Promise<Blob | null>((resolve) => canvas.toBlob(resolve, "image/png"));
    return png ? new File([png], "image.png", { type: "image/png" }) : null;
  } catch {
    return null;
  } finally {
    if (url) URL.revokeObjectURL(url);
  }
}

/** Each image as a paragraph of its own: a figure, which aligns and resizes in the column. */
function figures(images: readonly PmNode[]): Fragment {
  const paragraph = images[0]!.type.schema.nodes.paragraph!;
  return Fragment.fromArray(images.map((image) => paragraph.create(null, image)));
}

/** Put `images` in as figures at `at`, a place between blocks, when the block there may hold them. */
function standAt(transaction: Transaction, at: number, images: readonly PmNode[]): number | null {
  const $at = transaction.doc.resolve(at);
  const content = figures(images);
  if (!$at.parent.canReplace($at.index(), $at.index(), content)) return null;
  transaction.insert(at, content);
  return at + content.size - 1;
}

/** Put `images` in on the line at `at`, one after another. */
function inLine(transaction: Transaction, at: number, images: readonly PmNode[]): number | null {
  const $at = transaction.doc.resolve(at);
  const content = Fragment.fromArray(images);
  if (!$at.parent.canReplace($at.index(), $at.index(), content)) return null;
  transaction.insert(at, content);
  return at + content.size;
}

/**
 * Put pasted or dropped `images` in at `position` and return where the caret
 * goes after the last one, or null when nothing there can hold an image.
 * Each image stands on a line of its own wherever the block around it allows,
 * so it reads as a figure:
 *
 * - an empty paragraph (an empty list item's text too) takes the first image
 *   as its line, and the rest follow under it;
 * - in a list item's text the images go under the text, inside the item, as
 *   the slash menu's Image puts one (`insertImageAt`), so the item keeps its
 *   words on its bullet's line;
 * - in code they go after the code block;
 * - between a list's items, where a line of its own cannot stand (a paste
 *   over selected items, a drop between two), at the end of the item before,
 *   inside it, or above the list before its first item;
 * - elsewhere they stand where the caret is: before a block it starts, after
 *   one it ends, and between the halves of one it is inside;
 * - where a block holds only one line (a table cell), they go in on that line.
 */
function placeImages(transaction: Transaction, position: number, images: readonly PmNode[]): number | null {
  if (!images.length) return null;
  const $at = transaction.doc.resolve(position);
  const block = $at.parent;
  if (!block.isTextblock) {
    if (isItem($at.nodeBefore)) return standAt(transaction, position - 1, images);
    if (isItem($at.nodeAfter)) return standAt(transaction, $at.before(), images);
    return standAt(transaction, position, images);
  }
  if (block.type.spec.code) return standAt(transaction, $at.after(), images);
  if (block.type.name === "paragraph" && !block.content.size) {
    const [first, ...rest] = images;
    const end = inLine(transaction, position, [first!]);
    if (end == null || !rest.length) return end;
    return standAt(transaction, transaction.doc.resolve(end).after(), rest) ?? inLine(transaction, end, rest);
  }
  if (inItemText($at)) return standAt(transaction, $at.after(), images) ?? inLine(transaction, position, images);
  const container = $at.node(-1);
  const index = $at.index(-1);
  const content = figures(images);
  if ($at.parentOffset === block.content.size) {
    return container.canReplace(index + 1, index + 1, content) ? standAt(transaction, $at.after(), images) : inLine(transaction, position, images);
  }
  if ($at.parentOffset === 0) {
    return container.canReplace(index, index, content) ? standAt(transaction, $at.before(), images) : inLine(transaction, position, images);
  }
  // The block split in two with the figures between (both halves are of its type).
  if (!container.canReplace(index, index + 1, Fragment.from(block).append(content).addToEnd(block))) return inLine(transaction, position, images);
  transaction.split(position);
  return standAt(transaction, position + 1, images);
}

function mapPending(pending: PendingPastes, mapping: Mappable): PendingPastes {
  const next = new Map<number, Pending>();
  for (const [id, paste] of pending) {
    const from = mapping.map(paste.from, 1);
    next.set(id, {
      ...paste,
      from,
      to: Math.max(from, mapping.map(paste.to, -1)),
      // As a text selection maps, so an untouched selection still equals these.
      anchor: mapping.map(paste.anchor),
      head: mapping.map(paste.head),
    });
  }
  return next;
}

/**
 * The imports have answered: put the images that were saved in where the paste
 * was, replacing the text it was made over, and rest the caret after the last
 * one when the writer has not moved it since. A paste made in a file that is no
 * longer the one shown puts nothing in.
 */
function finish(view: EditorView, host: ChromeHost, id: number, paths: readonly string[]) {
  if (view.isDestroyed) return;
  const done = () => view.state.tr.setMeta(imagePasteKey, { id } satisfies PasteMeta);
  const paste = imagePasteKey.getState(view.state)?.get(id);
  const { activePath } = host.props();
  if (!paste || !paths.length || paste.path !== activePath) {
    view.dispatch(done());
    return;
  }
  const image = view.state.schema.nodes.image!;
  const images = paths.map((path) => image.create({ src: projectAssetMarkdownHref(activePath, path) }));
  const transaction = done();
  if (paste.to > paste.from) transaction.delete(paste.from, paste.to);
  const end = placeImages(transaction, transaction.mapping.map(paste.from), images);
  if (end == null) {
    view.dispatch(done());
    return;
  }
  const { selection } = view.state;
  if (selection.anchor === paste.anchor && selection.head === paste.head) {
    const $end = transaction.doc.resolve(end);
    transaction.setSelection($end.parent.inlineContent ? TextSelection.create(transaction.doc, end) : Selection.near($end, -1));
    transaction.scrollIntoView();
  }
  view.dispatch(transaction);
}

/**
 * Save `files` one after another: each import names its file from the moment
 * and takes the next free name, so two saved at once could both find the same
 * name free and the second would overwrite the first.
 */
async function saveAll(importAsset: (file: File) => Promise<string | null>, files: readonly File[]): Promise<string[]> {
  const paths: string[] = [];
  for (const file of files) {
    const kept = await keptFormat(file);
    if (!kept) {
      notifyError(t`Images`, t`Could not encode the clipboard image.`);
      continue;
    }
    // The host says why when it cannot save one, and answers null.
    const path = await importAsset(kept).catch(() => null);
    if (path) paths.push(path);
  }
  return paths;
}

/** Save `files` through the host's importer and put them in over `from`–`to` once they are saved. */
function importImages(
  view: EditorView, host: ChromeHost, importAsset: (file: File) => Promise<string | null>, files: readonly File[], from: number, to: number,
) {
  const id = nextPaste++;
  const { anchor, head } = view.state.selection;
  const add: Pending = { path: host.props().activePath, from, to, anchor, head };
  view.dispatch(view.state.tr.setMeta(imagePasteKey, { id, add } satisfies PasteMeta));
  void saveAll(importAsset, files).then((paths) => finish(view, host, id, paths));
}

/**
 * Image files pasted or dropped into the editor are saved into the project and
 * written where they were put (`placeImages`); a paste that also carries words
 * pastes as the editor would without this.
 */
export function imagePasteExtension(host: ChromeHost) {
  return Extension.create({
    name: "latticeImagePaste",
    addProseMirrorPlugins: () => [new Plugin<PendingPastes>({
      key: imagePasteKey,
      state: {
        init: () => new Map(),
        apply: (transaction, pending) => {
          let next = transaction.docChanged && pending.size ? mapPending(pending, transaction.mapping) : pending;
          const meta = transaction.getMeta(imagePasteKey) as PasteMeta | undefined;
          if (meta) {
            const changed = new Map(next);
            if (meta.add) changed.set(meta.id, meta.add);
            else changed.delete(meta.id);
            next = changed;
          }
          return next;
        },
      },
      props: {
        // A host with no importer has nowhere to keep an image, so the editor's own paste and drop go on.
        handlePaste(view, event, slice) {
          const importAsset = host.props().onImportAsset;
          const files = importAsset ? imageFiles(event.clipboardData) : [];
          if (!importAsset || !files.length || carriesWords(slice, files)) return false;
          const { selection } = view.state;
          // Words selected are replaced; a selected image or block stays, with the new ones after it.
          const replace = selection instanceof TextSelection && !selection.empty;
          importImages(view, host, importAsset, files, replace ? selection.from : selection.to, selection.to);
          return true;
        },
        handleDrop(view, event, slice, moved) {
          const importAsset = host.props().onImportAsset;
          const files = importAsset && !moved ? imageFiles(event.dataTransfer) : [];
          if (!importAsset || !files.length || carriesWords(slice, files)) return false;
          const at = view.posAtCoords({ left: event.clientX, top: event.clientY })?.pos ?? view.state.selection.to;
          importImages(view, host, importAsset, files, at, at);
          return true;
        },
      },
    })],
  });
}
