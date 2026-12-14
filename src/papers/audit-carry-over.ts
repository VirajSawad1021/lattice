/**
 * Which of Check references' saved results still describe a reference after
 * a rescan. Each entry is judged alone: an edit to one entry, or to the
 * manuscript, leaves every other result standing.
 */
import type { AuditEntry, AuditResult, S2BatchStatus } from "./bibliography-audit";
import type { AuditReport, SavedAudit } from "./bibliography-audit-storage";

/** Results follow an entry across rescans by its file and citation key. */
export const auditKey = (entry: AuditEntry) => `${entry.path}\0${entry.key}`;

export function auditReport(entries: AuditEntry[], results: Record<number, AuditResult>, applied: Set<number>, kept: Set<number>): AuditReport {
  return entries.flatMap((entry, index) => results[index]
    ? [[auditKey(entry), {
      snapshot: entry.bibtex,
      ...(entry.fingerprint ? { fingerprint: entry.fingerprint } : {}),
      result: results[index],
      applied: applied.has(index),
      ...(kept.has(index) ? { kept: true } : {}),
    }]]
    : []);
}

/**
 * Carries prior results over to a fresh scan while an entry says the same
 * thing: the same BibTeX, or the same content written differently (the scan's
 * `fingerprint`), as when a tool reformats the whole file. A reformatted
 * entry's result is rebased onto its current text, which applying a fix
 * checks against. `changed` decides what an edited entry shows instead.
 */
export function carryOver(entries: AuditEntry[], prior: Map<string, SavedAudit>, changed?: (entry: AuditEntry, saved: SavedAudit) => AuditResult) {
  const results: Record<number, AuditResult> = {};
  const applied = new Set<number>();
  const kept = new Set<number>();
  entries.forEach((entry, index) => {
    const saved = prior.get(auditKey(entry));
    if (saved && (saved.snapshot === entry.bibtex || (!!entry.fingerprint && saved.fingerprint === entry.fingerprint))) {
      results[index] = saved.snapshot === entry.bibtex ? saved.result : { ...saved.result, before: entry.bibtex };
      if (saved.applied) applied.add(index);
      if (saved.kept) kept.add(index);
    } else if (saved && changed) {
      results[index] = changed(entry, saved);
    }
  });
  return { results, applied, kept };
}

/**
 * Whether `now` puts the same question to the writer as `earlier` did: the
 * same unverified candidate, or the same publisher's notice. Only then does a
 * re-check leave "Keep mine" standing.
 */
export function asksWhatWasKept(now: AuditResult, earlier: AuditResult): boolean {
  if (now.candidate || earlier.candidate) return !!now.candidate && !!earlier.candidate && now.candidate.bibtex === earlier.candidate.bibtex;
  const noticed = (result: AuditResult) => result.health && !["unknown", "unavailable"].includes(result.health.kind) ? result.health.kind : null;
  const kind = noticed(now);
  return kind !== null && kind === noticed(earlier);
}

/** Without each index in `indexes`: a fresh result replaces what the writer did with the old one. */
export const without = (indexes: Iterable<number>) => (previous: Set<number>) => {
  const next = new Set(previous);
  for (const index of indexes) next.delete(index);
  return next;
};

/** Keep mine survives a re-check only for the answers that ask what was kept; `prior` holds the results before the run. */
export const keptAfterRecheck = (prior: Record<number, AuditResult>) => (answers: Iterable<readonly [number, AuditResult]>) => (previous: Set<number>) => {
  const next = new Set(previous);
  for (const [index, answer] of answers) if (!(prior[index] && asksWhatWasKept(answer, prior[index]))) next.delete(index);
  return next;
};

/**
 * The run's results once its Semantic Scholar batch is in: an answer the batch
 * brought only for a reference whose own check had none, and, when the batch
 * failed, what each reference's sources say of it.
 */
export function settleBatch(previous: Record<number, AuditResult>, indexes: number[], batch: (AuditResult | null)[], handled: Set<number>, failure?: S2BatchStatus) {
  const updated = { ...previous };
  indexes.forEach((index, offset) => {
    const late = !!batch[offset] && !handled.has(offset);
    const result = late ? batch[offset] : updated[index];
    if (!result) return;
    const checkedAt = late ? new Date().toISOString() : updated[index]?.checkedAt;
    updated[index] = { ...result, checkedAt, ...(failure ? {
      sources: [...(result.sources ?? []).filter(source => source.source !== "semanticscholar"), { source: "semanticscholar", outcome: failure === "not_configured" ? "not_configured" : `batch_${failure}` }],
    } : {}) };
  });
  return updated;
}
