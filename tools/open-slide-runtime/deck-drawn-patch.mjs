// The deck's first drawing in the editor, which Lattice waits for behind a
// placeholder of its own so the writer never sees the editor's "Loading" and
// "Loading assets" views (src/editor/presentation/open-slide-workspace.tsx).
//
// - The slide route tells the embedding page, once per document, when it first
//   shows the deck, its load error or its empty state (`lattice:deck-drawn`).
// - The asset warm-up behind "Loading assets" paces itself on animation
//   frames. Lattice keeps the frame's page hidden until the deck has drawn, and
//   WebKit runs no animation frames in a hidden page, so the warm-up would
//   wait there for good. While the document is hidden, the next task stands in
//   for a frame.
//
// Nor can the route wait on a frame to say it has drawn. As Lattice's own
// pages do (gpui/islands/shared/drawn.ts), it waits one task after its commit,
// lays the page out, which starts loading the fonts its text is set in, and
// waits for those fonts, at most a second.

import { moduleFilePath, replaceRequired } from "./patch-contract.mjs";

const SLIDE_ROUTE = "/@open-slide/core/src/app/routes/slide.tsx";
const PRELOAD_LAYER = "/@open-slide/core/src/app/components/slide-preload-layer.tsx";

// Every view the route returns from here on is the deck or why it has none,
// except its two loaders: the deck module still loading, and its assets
// warming. An empty deck is read from the module, not from the route's own
// page list, which upstream fills a render late (slide-pages-patch.mjs).
const FIRST_VIEW = "  if (error) {\n";
const DRAWN_EFFECT = `  const latticeDeckShown =
    Boolean(error) ||
    (slide !== null && (modulePages.length === 0 || view === 'assets' || isDeckWarmed(slideId)));
  useEffect(() => {
    if (latticeDeckShown) return latticeSayDeckDrawn();
  }, [latticeDeckShown]);

`;

/** Exported for its test, which runs it against stand-ins for the page. */
export const SAY_DECK_DRAWN = `
const LATTICE_FONTS_WAIT_MS = 1000;
let latticeDeckDrawn = false;

function latticeSayDeckDrawn(): (() => void) | undefined {
  if (latticeDeckDrawn || window.parent === window) return undefined;
  let settled = false;
  let fontsWait: ReturnType<typeof setTimeout> | undefined;
  const channel = new MessageChannel();
  const say = () => {
    if (settled) return;
    settled = true;
    clearTimeout(fontsWait);
    void document.documentElement.offsetHeight;
    latticeDeckDrawn = true;
    window.parent.postMessage({ type: 'lattice:deck-drawn', version: 1 }, '*');
  };
  channel.port1.onmessage = () => {
    channel.port1.close();
    if (settled) return;
    void document.documentElement.offsetHeight;
    fontsWait = setTimeout(say, LATTICE_FONTS_WAIT_MS);
    // Read after the layout: the set's \`ready\` is replaced once a load starts.
    void document.fonts.ready.then(say, say);
  };
  // A message, not a timer: React schedules its renders as messages too, so
  // one already queued runs first.
  channel.port2.postMessage(null);
  return () => {
    settled = true;
    clearTimeout(fontsWait);
    channel.port1.close();
  };
}
`;

const NEXT_FRAME = `function nextFrame(): Promise<void> {
  return new Promise((resolve) => requestAnimationFrame(() => resolve()));
}`;
const NEXT_FRAME_OR_TASK = `function nextFrame(): Promise<void> {
  return new Promise((resolve) => {
    latticeRequestFrame(() => resolve());
  });
}`;
const MOUNT_PER_FRAME = `    const raf = requestAnimationFrame(() => {
      setMountedCount((n) => Math.min(order.length, n + PAGES_PER_FRAME));
    });
    return () => cancelAnimationFrame(raf);`;
const MOUNT_PER_FRAME_OR_TASK = `    return latticeRequestFrame(() => {
      setMountedCount((n) => Math.min(order.length, n + PAGES_PER_FRAME));
    });`;

/**
 * Exported for its test. A frame of a visible document that does not come in
 * \`LATTICE_FRAME_WAIT_MS\` gets the hidden document's stand-in too, so a page
 * that runs no frames yet reports itself visible still warms.
 */
export const REQUEST_FRAME = `
const LATTICE_FRAME_WAIT_MS = 100;

function latticeRequestFrame(callback: () => void): () => void {
  const channel = new MessageChannel();
  let timer: ReturnType<typeof setTimeout> | undefined;
  const cancel = () => {
    cancelAnimationFrame(frame);
    clearTimeout(timer);
    channel.port1.close();
  };
  // The layout a frame would have run, which starts the font loads the
  // warm-up then waits for.
  const standIn = () => {
    cancel();
    void document.documentElement.offsetHeight;
    callback();
  };
  const frame = requestAnimationFrame(() => {
    cancel();
    callback();
  });
  if (document.visibilityState === 'hidden') {
    channel.port1.onmessage = standIn;
    channel.port2.postMessage(null);
  } else {
    timer = setTimeout(standIn, LATTICE_FRAME_WAIT_MS);
  }
  return cancel;
}
`;

export function transformOpenSlideDeckDrawn(source, id) {
  const modulePath = moduleFilePath(id);
  if (modulePath.endsWith(SLIDE_ROUTE)) {
    return replaceRequired(source, FIRST_VIEW, DRAWN_EFFECT + FIRST_VIEW, "slide route views") + SAY_DECK_DRAWN;
  }
  if (modulePath.endsWith(PRELOAD_LAYER)) {
    const paced = replaceRequired(source, NEXT_FRAME, NEXT_FRAME_OR_TASK, "slide preload frames");
    return replaceRequired(paced, MOUNT_PER_FRAME, MOUNT_PER_FRAME_OR_TASK, "slide preload frames") + REQUEST_FRAME;
  }
  return null;
}
