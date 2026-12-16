import { invoke } from "@tauri-apps/api/core";
import type { CompileDiagnostic } from "../build/compile-diagnostics";

export type EpistemeStatus = {
  running: boolean;
  url: string | null;
  port: number | null;
  workspaceRoot: string | null;
  projectId: string | null;
  mcpConfigured: boolean;
};

export type VerifyTextIssue = {
  code: string;
  severity?: "error" | "warning" | string;
  message: string;
  line?: number | null;
  claim_id?: string | null;
};

export type VerifyTextResult = {
  ok: boolean;
  bound_claims: string[];
  errors: VerifyTextIssue[];
  warnings: VerifyTextIssue[];
  citations?: unknown[];
};

export type EpistemeAssumption = {
  id: string;
  kind: string;
  key: string;
  value: string;
  status: string;
};

export type EpistemeClaimDetail = {
  claim: {
    id: string;
    statement: string;
    status: string;
    confidence: number;
    max_tier: number;
    branch_id?: string;
  };
  assumptions?: Record<string, EpistemeAssumption>;
  run_ids?: string[];
  downstream?: string[];
};

export type IngestPaperResult = {
  source_id: string;
  identifier: string;
  doi?: string | null;
  arxiv_id?: string | null;
  title?: string;
  retracted: boolean;
  citation_status: string;
  passages_stored: number;
  claims_created: string[];
  warnings: string[];
};

export type EpistemeTab = "chat" | "knowledge" | "experiments" | "compute" | "artifacts" | "gates";

const TAB_ROUTES: Record<EpistemeTab, string> = {
  chat: "",
  knowledge: "knowledge/overview",
  experiments: "experiments",
  compute: "compute",
  artifacts: "artifacts",
  gates: "pipelines",
};

export function epistemeTabUrl(status: EpistemeStatus | null, tab: EpistemeTab): string | null {
  if (!status?.running || !status.url) return null;
  const base = status.url.replace(/\/+$/, "");
  const route = TAB_ROUTES[tab];
  const suffix = route ? `/${route}` : "";
  // eslint-disable-next-line lingui/no-unlocalized-strings -- URL fragment template
  return status.projectId ? `${base}/#/p/${encodeURIComponent(status.projectId)}${suffix}` : `${base}/#${route || "/"}`;
}

export async function getEpistemeStatus(): Promise<EpistemeStatus> {
  return invoke<EpistemeStatus>("episteme_status");
}

export async function startEpisteme(workspaceRoot?: string): Promise<EpistemeStatus> {
  return invoke<EpistemeStatus>("episteme_start", { workspaceRoot });
}

export async function stopEpisteme(): Promise<void> {
  await invoke("episteme_stop");
}

export async function ensureEpistemeWorkspace(projectRoot?: string): Promise<boolean> {
  return invoke<boolean>("episteme_ensure_workspace", { projectRoot });
}

export async function verifyEpistemeText(
  projectRoot: string | undefined,
  text: string,
  options?: { strictTier?: boolean; checkCitations?: boolean },
): Promise<VerifyTextResult> {
  return invoke<VerifyTextResult>("episteme_verify_text", {
    projectRoot,
    text,
    strictTier: options?.strictTier ?? true,
    checkCitations: options?.checkCitations ?? false,
  });
}

export async function getEpistemeClaim(
  projectRoot: string | undefined,
  claimId: string,
): Promise<EpistemeClaimDetail> {
  return invoke<EpistemeClaimDetail>("episteme_get_claim", {
    projectRoot,
    claimId,
  });
}

export async function ingestPaperToEpisteme(
  projectRoot: string | undefined,
  payload: {
    identifier: string;
    title?: string;
    text?: string;
    createClaims?: boolean;
    checkRetraction?: boolean;
  },
): Promise<IngestPaperResult> {
  return invoke<IngestPaperResult>("episteme_ingest_paper", {
    projectRoot,
    identifier: payload.identifier,
    title: payload.title,
    text: payload.text,
    createClaims: payload.createClaims ?? true,
    checkRetraction: payload.checkRetraction ?? true,
  });
}

export function toCompileDiagnostics(
  result: VerifyTextResult,
  file?: string,
): CompileDiagnostic[] {
  const mapIssue = (issue: VerifyTextIssue, level: "error" | "warning"): CompileDiagnostic => ({
    file,
    line: issue.line ?? 1,
    level,
    code: issue.code,
    message: `[episteme:${issue.code}] ${issue.message}`,
  });
  return [
    ...(result.errors ?? []).map((issue) => mapIssue(issue, "error")),
    ...(result.warnings ?? []).map((issue) => mapIssue(issue, "warning")),
  ];
}
