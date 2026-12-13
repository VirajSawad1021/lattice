import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import test from "node:test";
import { transform } from "esbuild";
import { transformOpenSlideAgentEntryPoints } from "./agent-chat.mjs";
import { REQUEST_FRAME, SAY_DECK_DRAWN, transformOpenSlideDeckDrawn } from "./deck-drawn-patch.mjs";
import { transformOpenSlideSlidePages } from "./slide-pages-patch.mjs";
import { transformOpenSlideToolbar } from "./toolbar-patch.mjs";

// The bug: Lattice revealed a deck's frame as soon as the runtime's bootstrap
// page loaded, so the writer saw Open Slide's "Loading" and "Loading assets"
// views after Lattice's own placeholder. The editor now says when it has
// drawn the deck, and its asset warm-up no longer waits on animation frames,
// which WebKit does not run in the hidden page Lattice holds it in.

const CORE = "node_modules/@open-slide/core/src/app";
const ROUTE = `${CORE}/routes/slide.tsx`;
const LAYER = `${CORE}/components/slide-preload-layer.tsx`;
const runtimeId = (file) => `/runtime/${file}?direct`;
const upstream = (file) => readFile(new URL(`./${file}`, import.meta.url), "utf8");

test("patches the pinned slide route and preload layer, beside the route's other patches", async () => {
  const route = await upstream(ROUTE);
  const chained = [transformOpenSlideToolbar, transformOpenSlideSlidePages, transformOpenSlideDeckDrawn, transformOpenSlideAgentEntryPoints]
    .reduce((code, patch) => patch(code, runtimeId(ROUTE)) ?? code, route);
  assert.notEqual(chained, route);
  await transform(chained, { loader: "tsx" });

  const layer = await upstream(LAYER);
  const patched = transformOpenSlideDeckDrawn(layer, runtimeId(LAYER));
  assert.notEqual(patched, null);
  await transform(patched, { loader: "tsx" });

  assert.equal(transformOpenSlideDeckDrawn(route, "/project/slides/talk/index.tsx"), null);
  assert.throws(() => transformOpenSlideDeckDrawn("changed", runtimeId(ROUTE)), /slide route views/);
  assert.throws(() => transformOpenSlideDeckDrawn("changed", runtimeId(LAYER)), /slide preload frames/);
});

/** The patch's code, compiled and run against `page`, a stand-in for the browser globals it reads. */
async function load(source, name, page) {
  const { code } = await transform(source, { loader: "ts" });
  return new Function(...Object.keys(page), `${code}\nreturn ${name};`)(...Object.values(page));
}

/** Waits out the message tasks the patch queues. */
async function tasks() {
  for (let turn = 0; turn < 5; turn += 1) await new Promise((resolve) => setImmediate(resolve));
}

/** Browser globals with frames and timers the test runs by hand, and a count of layouts. */
function fakePage(visibilityState) {
  let nextId = 1;
  const frames = new Map();
  const timers = new Map();
  const page = {
    layouts: 0,
    frames,
    timers,
    globals: {
      document: {
        visibilityState,
        documentElement: { get offsetHeight() { page.layouts += 1; return 0; } },
      },
      requestAnimationFrame: (callback) => { frames.set(nextId, callback); return nextId++; },
      cancelAnimationFrame: (id) => frames.delete(id),
      setTimeout: (callback) => { timers.set(nextId, callback); return nextId++; },
      clearTimeout: (id) => timers.delete(id),
      MessageChannel,
    },
    run(queue) {
      for (const [id, callback] of [...queue]) {
        queue.delete(id);
        callback();
      }
    },
  };
  return page;
}

test("a hidden page, which runs no animation frames, warms on the next task after a layout", async () => {
  const page = fakePage("hidden");
  const requestFrame = await load(REQUEST_FRAME, "latticeRequestFrame", page.globals);
  const layoutsAtCall = [];
  requestFrame(() => layoutsAtCall.push(page.layouts));
  assert.deepEqual(layoutsAtCall, []);
  await tasks();
  assert.deepEqual(layoutsAtCall, [1]);
  // The frame it also asked for, should the page be shown, is withdrawn.
  assert.equal(page.frames.size, 0);
});

test("a visible page warms on its frame, or without one after a wait", async () => {
  const framed = fakePage("visible");
  const requestFrame = await load(REQUEST_FRAME, "latticeRequestFrame", framed.globals);
  let runs = 0;
  requestFrame(() => { runs += 1; });
  framed.run(framed.frames);
  assert.equal(runs, 1);
  assert.equal(framed.timers.size, 0);
  assert.equal(framed.layouts, 0);

  const frameless = fakePage("visible");
  const standIn = await load(REQUEST_FRAME, "latticeRequestFrame", frameless.globals);
  standIn(() => { runs += 1; });
  frameless.run(frameless.timers);
  assert.equal(runs, 2);
  assert.equal(frameless.layouts, 1);
  assert.equal(frameless.frames.size, 0);
});

test("a cancelled frame request runs nothing", async () => {
  const page = fakePage("hidden");
  const requestFrame = await load(REQUEST_FRAME, "latticeRequestFrame", page.globals);
  let runs = 0;
  requestFrame(() => { runs += 1; })();
  await tasks();
  page.run(page.frames);
  assert.equal(runs, 0);
});

/** A framed page whose fonts finish loading when the test says. */
function framedPage(visibilityState = "hidden") {
  const page = fakePage(visibilityState);
  const posted = [];
  let fontsLoaded;
  page.globals.document.fonts = { ready: new Promise((resolve) => { fontsLoaded = resolve; }) };
  page.globals.window = { parent: { postMessage: (message, target) => posted.push([message, target]) } };
  return { page, posted, fontsLoaded: () => fontsLoaded() };
}

const DRAWN = [{ type: "lattice:deck-drawn", version: 1 }, "*"];

test("says the deck has drawn once per page, a task after the commit and once its fonts are in", async () => {
  const { page, posted, fontsLoaded } = framedPage();
  const sayDrawn = await load(SAY_DECK_DRAWN, "latticeSayDeckDrawn", page.globals);
  assert.equal(typeof sayDrawn(), "function");
  await tasks();
  assert.deepEqual(posted, []);
  // The layout that starts the font loads came before the wait for them.
  assert.equal(page.layouts, 1);
  fontsLoaded();
  await tasks();
  assert.deepEqual(posted, [DRAWN]);

  assert.equal(sayDrawn(), undefined);
  await tasks();
  assert.deepEqual(posted, [DRAWN]);
});

test("says the deck has drawn without fonts that never finish loading", async () => {
  const { page, posted } = framedPage();
  const sayDrawn = await load(SAY_DECK_DRAWN, "latticeSayDeckDrawn", page.globals);
  sayDrawn();
  await tasks();
  assert.equal(page.timers.size, 1);
  page.run(page.timers);
  assert.deepEqual(posted, [DRAWN]);
});

test("a cancelled wait says nothing, and the next one still can", async () => {
  const { page, posted, fontsLoaded } = framedPage();
  const sayDrawn = await load(SAY_DECK_DRAWN, "latticeSayDeckDrawn", page.globals);
  sayDrawn()();
  fontsLoaded();
  await tasks();
  page.run(page.timers);
  assert.deepEqual(posted, []);

  sayDrawn();
  await tasks();
  assert.deepEqual(posted, [DRAWN]);
});

test("a page outside a frame, such as the presenter window, says nothing", async () => {
  const { page, posted, fontsLoaded } = framedPage();
  page.globals.window = { postMessage: (message, target) => posted.push([message, target]) };
  page.globals.window.parent = page.globals.window;
  const sayDrawn = await load(SAY_DECK_DRAWN, "latticeSayDeckDrawn", page.globals);
  assert.equal(sayDrawn(), undefined);
  fontsLoaded();
  await tasks();
  assert.deepEqual(posted, []);
});
