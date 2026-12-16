import { describe, expect, it } from "vitest";
import { findEpistemeClaimAt } from "../editor/latex/episteme-hover-card";
import { epistemeTabUrl, toCompileDiagnostics } from "./episteme-client";

describe("episteme-client", () => {
  it("builds project-scoped Episteme view URLs for all six workbench tabs", () => {
    const running = {
      running: true,
      url: "http://127.0.0.1:8765/",
      port: 8765,
      workspaceRoot: "/tmp/proj",
      projectId: "proj-1",
      mcpConfigured: true,
    };
    expect(epistemeTabUrl(running, "chat")).toBe("http://127.0.0.1:8765/#/p/proj-1");
    expect(epistemeTabUrl(running, "knowledge")).toBe("http://127.0.0.1:8765/#/p/proj-1/knowledge/overview");
    expect(epistemeTabUrl(running, "experiments")).toBe("http://127.0.0.1:8765/#/p/proj-1/experiments");
    expect(epistemeTabUrl(running, "compute")).toBe("http://127.0.0.1:8765/#/p/proj-1/compute");
    expect(epistemeTabUrl(running, "artifacts")).toBe("http://127.0.0.1:8765/#/p/proj-1/artifacts");
    expect(epistemeTabUrl(running, "gates")).toBe("http://127.0.0.1:8765/#/p/proj-1/pipelines");
    expect(epistemeTabUrl({ ...running, running: false }, "compute")).toBeNull();
  });

  it("maps Episteme verification errors and warnings to CompileDiagnostic entries", () => {
    const diagnostics = toCompileDiagnostics(
      {
        ok: false,
        bound_claims: ["c_1"],
        errors: [
          { code: "tainted_claim", message: "Claim c_1 rests on drifted data", line: 12, claim_id: "c_1" },
        ],
        warnings: [
          { code: "tier3_only", message: "Literature-only claim", line: 18 },
        ],
      },
      "sections/results.tex",
    );
    expect(diagnostics).toEqual([
      {
        file: "sections/results.tex",
        line: 12,
        level: "error",
        code: "tainted_claim",
        message: "[episteme:tainted_claim] Claim c_1 rests on drifted data",
      },
      {
        file: "sections/results.tex",
        line: 18,
        level: "warning",
        code: "tier3_only",
        message: "[episteme:tier3_only] Literature-only claim",
      },
    ]);
  });

  it("matches \\epistemeclaim{ID} and [claim:ID] tokens under the cursor", () => {
    const tex = "Accuracy reached 87.4\\% \\epistemeclaim{c_8285a49094a04a9d}.\nTable row % [claim:c_9988]\n";
    const first = findEpistemeClaimAt(tex, tex.indexOf("c_8285a49094a04a9d") + 2);
    expect(first?.id).toBe("c_8285a49094a04a9d");

    const second = findEpistemeClaimAt(tex, tex.indexOf("[claim:c_9988]") + 5);
    expect(second?.id).toBe("c_9988");

    expect(findEpistemeClaimAt(tex, 3)).toBeNull();
  });
});
