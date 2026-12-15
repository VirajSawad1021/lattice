/**
 * The citation command Settings › Editor chooses for Insert citation
 * (issue #1842), and the writer's own template.
 */
import { afterEach, describe, expect, it, vi } from "vitest";
import {
  BUILT_IN_CITATION_COMMANDS,
  CITATION_COMMAND_KEY,
  type CitationChoice,
  type CitationCommand,
  chooseCitationCommand,
  citationChoices,
  citationCommandSetting,
  citationLabel,
  citeWith,
  defaultCitation,
  defaultCitationFor,
} from "./citation-command";

afterEach(() => localStorage.clear());

describe("the citation Insert citation writes", () => {
  // The task's constraint: `\cite{key}` stays the default, so nothing
  // changes for a writer who never touches the setting.
  it("is \\cite for a writer who never chose, and for a stored choice that is not one", () => {
    expect(defaultCitationFor("knuth1984")).toBe("\\cite{knuth1984}");
    localStorage.setItem(CITATION_COMMAND_KEY, "{ not json");
    expect(defaultCitationFor("knuth1984")).toBe("\\cite{knuth1984}");
    localStorage.setItem(CITATION_COMMAND_KEY, JSON.stringify({ command: "footcite", template: 3 }));
    expect(citationCommandSetting.get()).toEqual({ command: "cite", template: "" });
  });

  // Issue #1842 names the commands Settings offers.
  it("is each built-in command around the key", () => {
    expect(BUILT_IN_CITATION_COMMANDS.map((command) => citeWith(defaultCitation({ command, template: "" }), "knuth1984"))).toEqual([
      "\\cite{knuth1984}",
      "\\parencite{knuth1984}",
      "\\textcite{knuth1984}",
      "\\citep{knuth1984}",
      "\\citet{knuth1984}",
      "~\\cite{knuth1984}",
    ]);
  });

  // Issue #1842: a custom template, `{key}` where the key goes.
  it("is a custom template with the key where it says {key}, and \\cite while it cannot say where", () => {
    const custom: CitationChoice = { command: "custom", template: "\\autocite[p.~5]{key}" };
    expect(citeWith(defaultCitation(custom), "knuth1984")).toBe("\\autocite[p.~5]{knuth1984}");
    expect(citationLabel(defaultCitation(custom))).toBe("\\autocite[p.~5]{…}");
    expect(citationChoices(custom).choices.at(citationChoices(custom).start)).toEqual(custom);
    for (const template of ["\\autocite{}", "\\autocite{key}\n", ""]) {
      expect(defaultCitation({ command: "custom", template })).toBe("\\cite{key}");
      const { choices, start } = citationChoices({ command: "custom", template });
      expect([choices.length, start]).toEqual([6, 0]);
    }
  });

  it("starts Custom from the citation in use, and keeps a template the writer already wrote", () => {
    expect(chooseCitationCommand({ command: "parencite", template: "" }, "custom"))
      .toEqual({ command: "custom", template: "\\parencite{key}" });
    expect(chooseCitationCommand({ command: "cite", template: "\\footcite{key}" }, "custom"))
      .toEqual({ command: "custom", template: "\\footcite{key}" });
  });
});

/** Every template of up to three pieces, a template's awkward parts among them. */
function templates() {
  const pieces = ["{key}", "\\cite", "~", "{", "}", "[p.~5]", "\n", "$&"];
  const all = [""];
  let last = [""];
  for (let length = 0; length < 3; length += 1) {
    last = last.flatMap((stem) => pieces.map((piece) => stem + piece));
    all.push(...last);
  }
  return all;
}

// The task's rule: a choice in Settings persists across reopen, restart and
// update. Bounded check: every command with every template of up to three
// pieces, written in one window and read by a freshly started one.
it("reads every saved choice back as itself after a restart", async () => {
  vi.resetModules();
  const restarted = await import("./citation-command");
  const commands: CitationCommand[] = [...BUILT_IN_CITATION_COMMANDS, "custom"];
  const misread: { saved: CitationChoice; read: CitationChoice }[] = [];
  let cases = 0;
  for (const command of commands) {
    for (const template of templates()) {
      const saved = { command, template };
      citationCommandSetting.set(saved);
      const read = restarted.citationCommandSetting.get();
      if (read.command !== command || read.template !== template) misread.push({ saved, read });
      cases += 1;
    }
  }
  expect(cases).toBe(7 * 585);
  expect(misread).toEqual([]);
});
