// @vitest-environment node
import { describe, expect, it } from "vitest";
import { e2eNeeds, macosNeeds } from "./ci-local-select.mjs";
import { ciTier } from "./ci-tier.mjs";
import { KNOWN_FAILURES_FILE, MODULES, knownFailuresNeeds, modulesFor, readModules } from "./gpui-e2e-modules.mjs";

describe("modulesFor", () => {
  it("picks a module from its own scenario file or folder", () => {
    expect(modulesFor(["gpui/crates/lattice-gpui/src/scenario/e2e/status_bar.rs"]).modules).toEqual(["status_bar"]);
    expect(modulesFor(["gpui/crates/lattice-gpui/src/scenario/e2e/pdf/navigation.rs"]).modules).toEqual(["pdf"]);
    expect(modulesFor(["gpui/crates/lattice-gpui/src/scenario/e2e/markdown_scroll.rs"]).modules).toEqual(["markdown"]);
  });

  it("picks modules from the app source they exercise", () => {
    expect(modulesFor(["gpui/crates/lattice-gpui/src/file_tree/naming.rs", "gpui/crates/lattice-gpui/src/submission.rs"]).modules).toEqual(["submission", "tree"]);
    expect(modulesFor(["gpui/crates/lattice-gpui/src/editor_panel/bib_view.rs"]).modules).toEqual(["bib"]);
  });

  it("picks the dock steps from the layout code", () => {
    expect(modulesFor(["gpui/crates/trellis/src/lib.rs", "gpui/crates/lattice-gpui/src/scenario/shell_steps.rs"]).modules).toEqual(["dock"]);
  });

  it("picks none for shared files and nothing GPUI for the rest", () => {
    expect(modulesFor(["gpui/crates/lattice-gpui/src/shell.rs", "gpui/Cargo.lock"])).toMatchObject({ gpui: true, modules: [] });
    expect(modulesFor(["src/App.tsx"])).toMatchObject({ gpui: false, modules: [] });
  });

  it("reads every module the scenario registers, and only those", () => {
    // A sample, not the whole list, so a new module does not edit this test:
    // a plain file, a folder's `mod.rs`, a macOS-only one and the wrapped dock.
    expect(MODULES).toEqual(expect.arrayContaining(["assets", "pdf", "overleaf", "islands", "dock", "terminal"]));
    expect(MODULES).toEqual([...MODULES].sort());
    // The helpers beside the modules register nothing.
    for (const helper of ["steps", "registry", "markdown_pages", "terminal_focus", "editor_pointer"]) expect(MODULES).not.toContain(helper);
  });

  it("reads a module's covers from its file", () => {
    expect(readModules().get("assets")).toEqual([
      "gpui/crates/lattice-gpui/src/assets.rs",
      "gpui/crates/lattice-gpui/src/asset_preview.rs",
      "gpui/crates/lattice-gpui/src/shell/assets.rs",
    ]);
    // A module merged into another or cut registers under no name of its own.
    for (const gone of ["fluid", "new_entries", "tree_corners", "submission_checklist"]) expect(readModules().has(gone)).toBe(false);
  });
});

describe("knownFailuresNeeds", () => {
  const list = (...steps) => JSON.stringify({ steps: steps.map(([step, reason]) => ({ step, platforms: ["linux"], reason, followup: "LEO-1" })) });
  const sources = new Map([
    ["gpui/crates/lattice-gpui/src/scenario/e2e/dock.rs", 'steps.check("a panel closes", ok, json!({}));'],
    ["gpui/crates/lattice-gpui/src/scenario/e2e/pdf/navigation.rs", 'steps.check("PDF: copies \\\\cmpd{key}", ok, json!({}));'],
    ["gpui/crates/lattice-gpui/src/scenario/shell_steps.rs", 'async fn shell_steps(&self) { self.closing(cx).await; }'],
    ["gpui/crates/lattice-gpui/src/scenario/shell_steps/closing.rs", 'pub(super) async fn closing(&self) { steps.push(("a tab closes", ok)); }'],
    ["gpui/crates/lattice-gpui/src/scenario/e2e/tree.rs", 'for step in run.shell_steps(cx).await? {}'],
    ["gpui/crates/lattice-gpui/src/scenario/e2e/steps.rs", 'fn shared() { steps.check("a shared step", ok, json!({})); }'],
    ["gpui/crates/lattice-gpui/src/scenario/smoke.rs", 'fn smoke() { steps.check("the app opens", ok, json!({})); }'],
  ]);
  const before = list(["a panel closes", "a"], ["PDF: copies \\cmpd{key}", "b"], ["the app opens", "c"]);

  it("picks the modules whose scenario files name each step a change adds, removes or edits", () => {
    expect(knownFailuresNeeds(before, list(["a panel closes", "a, and macOS"], ["PDF: copies \\cmpd{key}", "b"], ["the app opens", "c"]), sources)).toMatchObject({ full: false, modules: ["dock"] });
    expect(knownFailuresNeeds(before, list(["a panel closes", "a"], ["the app opens", "c"]), sources)).toMatchObject({ full: false, modules: ["pdf"] });
    expect(knownFailuresNeeds(before, before, sources)).toMatchObject({ full: false, modules: [] });
  });

  it("follows a step checked in a shared file to the modules that call it, and runs everything when none does", () => {
    expect(knownFailuresNeeds(before, list(["a tab closes", "d"], ...JSON.parse(before).steps.map((entry) => [entry.step, entry.reason])), sources)).toMatchObject({ full: false, modules: ["tree"] });
    expect(knownFailuresNeeds(before, list(["a panel closes", "a"], ["PDF: copies \\cmpd{key}", "b"]), sources)).toMatchObject({ full: true });
    expect(knownFailuresNeeds(before, list(["a step built at run time", "d"]), sources)).toMatchObject({ full: true });
  });

  it("counts every entry a step name has, and runs everything for a step only a non-module file under e2e/ checks", () => {
    const twice = JSON.stringify({ steps: [{ step: "a panel closes", platforms: ["macos"], reason: "m" }, ...JSON.parse(before).steps] });
    expect(knownFailuresNeeds(before, twice, sources)).toMatchObject({ full: false, modules: ["dock"] });
    expect(knownFailuresNeeds(before, list(["a shared step", "e"], ...JSON.parse(before).steps.map((entry) => [entry.step, entry.reason])), sources)).toMatchObject({ full: true });
  });

  it("stands in for the file's whole-scenario need in e2eNeeds only when it could be read", () => {
    expect(e2eNeeds([KNOWN_FAILURES_FILE], new Map(), null, { full: false, modules: ["dock"], why: [] })).toMatchObject({ full: false, modules: ["dock"], why: { dock: [KNOWN_FAILURES_FILE] } });
    expect(e2eNeeds([KNOWN_FAILURES_FILE], new Map())).toMatchObject({ full: true, fullBecause: [KNOWN_FAILURES_FILE] });
    expect(e2eNeeds([KNOWN_FAILURES_FILE], new Map(), null, { full: true, modules: [], why: "x" })).toMatchObject({ full: true });
  });
});

describe("the e2e a change to ci:local's own driver needs", () => {
  const e2e = (files) => macosNeeds(ciTier(files), files, null).e2e;

  it("is the smoke flow on macOS", () => {
    expect(e2e(["scripts/ci-local.mjs", "scripts/lib/build-root.mjs"])).toMatchObject({ full: false, modules: [] });
  });

  it("stays whole for the selector and what judges the e2e, beside any other file", () => {
    for (const file of ["scripts/ci-local-select.mjs", "scripts/gpui-e2e-modules.mjs", "scripts/gpui-e2e-verdict.mjs"]) {
      expect(e2e([file, "scripts/lib/build-root.mjs"]), file).toMatchObject({ full: true });
      expect(e2e([file, "src/index.css"]), file).toMatchObject({ full: true });
    }
  });
});
