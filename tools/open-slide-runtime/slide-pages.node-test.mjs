import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import test from "node:test";
import { transform as transformTsx } from "esbuild";
import { transformOpenSlideAgentEntryPoints } from "./agent-chat.mjs";
import { transformOpenSlideSlidePages } from "./slide-pages-patch.mjs";
import { transformOpenSlideToolbar } from "./toolbar-patch.mjs";

const SLIDE_ROUTE = "node_modules/@open-slide/core/src/app/routes/slide.tsx";
const runtimeId = `/runtime/${SLIDE_ROUTE}?direct`;

// The bug: a deck opened in Lattice drew Open Slide's "Nothing to show" empty
// state for one frame before its slides, because upstream copies a loaded
// module's pages into state from an effect.
test("copies a loaded deck's pages during render instead of from an effect", async () => {
  const source = await readFile(new URL(`./${SLIDE_ROUTE}`, import.meta.url), "utf8");
  const effectCopy = /useEffect\(\(\) => \{\n\s*setPages\(modulePages\);\n\s*\}, \[modulePages\]\);/;
  assert.match(source, effectCopy);
  const transformed = transformOpenSlideSlidePages(source, runtimeId);
  assert.doesNotMatch(transformed, effectCopy);
  assert.match(transformed, /if \(pagesFrom !== modulePages\) \{\n\s*setPagesFrom\(modulePages\);\n\s*setPages\(modulePages\);\n\s*\}/);
  // The empty state itself stays for a deck that really exports no pages.
  assert.match(transformed, /if \(pageCount === 0\) \{/);
  assert.equal(transformOpenSlideSlidePages(source, "/project/slides/talk/index.tsx"), null);
  assert.throws(() => transformOpenSlideSlidePages("changed", runtimeId), /slide route page list/);
  // Every Lattice patch to this module must still apply, in registration order.
  const chained = [transformOpenSlideToolbar, transformOpenSlideSlidePages, transformOpenSlideAgentEntryPoints]
    .reduce((code, transform) => transform(code, runtimeId) ?? code, source);
  await transformTsx(chained, { loader: "tsx" });
});
