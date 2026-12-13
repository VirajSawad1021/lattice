#!/usr/bin/env node
/**
 * `node scripts/check-e2e-pauses.mjs`: the e2e scenario waits for a condition
 * (`Run::flushed`, `Run::wait_for`, `Run::settled`), never for a fixed time
 * hoping it was enough. A wait only the clock can end (a held key, a product
 * timer running out, proof that nothing happens in a window) goes through
 * `Run::real_time(cx, duration, "why")`, and its reason must say which.
 * Fails on, inside the e2e scenario's sources:
 * - a call to `.pause(`, the old unexplained fixed wait;
 * - a `real_time` call whose reason is missing, not a string literal, or
 *   shorter than three words;
 * - a bare `sleep(`, `.timer(` or `thread::sleep(` outside a line that carries
 *   a `// real-time: <reason>` comment (a poll loop's own tick, or a stand-in
 *   server's delay).
 */
import { readFileSync, readdirSync, statSync } from "node:fs";
import { dirname, join, relative } from "node:path";
import { fileURLToPath } from "node:url";

const SCENARIO = "gpui/crates/lattice-gpui/src/scenario";
const SCOPE = [`${SCENARIO}/e2e`, `${SCENARIO}/e2e.rs`, `${SCENARIO}/shell_steps`, `${SCENARIO}/shell_steps.rs`];

function rustFiles(path) {
  let stat;
  try {
    stat = statSync(path);
  } catch {
    return [];
  }
  if (stat.isFile()) return path.endsWith(".rs") ? [path] : [];
  return readdirSync(path).flatMap((name) => rustFiles(join(path, name)));
}

/** Blank out comments and string contents so a mention in prose never counts, keeping offsets and newlines. */
function code(source) {
  return source.replace(/\/\/[^\n]*|"(?:[^"\\\n]|\\.)*"/g, (m) => (m.startsWith("//") ? " ".repeat(m.length) : `"${" ".repeat(m.length - 2)}"`));
}

function lineOf(source, offset) {
  return source.slice(0, offset).split("\n").length;
}

/** Problems in one Rust source: `{ line, problem }`. */
export function pauseProblems(source) {
  const out = [];
  const bare = code(source);
  const lines = source.split("\n");
  for (const m of bare.matchAll(/\.pause\s*\(/g)) out.push({ line: lineOf(bare, m.index), problem: "`.pause(` is a fixed wait; wait for the condition (`flushed`, `wait_for`, `settled`) or use `real_time` with a reason" });
  for (const m of bare.matchAll(/\.real_time\s*\(/g)) {
    // The reason is the call's last argument: the first string literal after its duration.
    const rest = source.slice(m.index);
    const end = rest.search(/\)\s*\.await|\)\s*;/);
    const call = end < 0 ? rest : rest.slice(0, end);
    const reason = [...call.matchAll(/"((?:[^"\\\n]|\\.)*)"\s*,?\s*$/g)][0]?.[1];
    if (!reason || reason.trim().split(/\s+/).length < 3) out.push({ line: lineOf(bare, m.index), problem: "`real_time` needs a reason of at least three words saying what only the clock ends" });
  }
  for (const m of bare.matchAll(/(?<![\w.])(?:sleep|thread::sleep)\s*\(|\.timer\s*\(/g)) {
    const line = lineOf(bare, m.index);
    if (!/\/\/\s*real-time:\s*\S+(\s+\S+){2}/.test(lines[line - 1] + (lines[line - 2] ?? ""))) out.push({ line, problem: "a bare sleep or timer needs a `// real-time: <reason>` comment of at least three words" });
  }
  return out;
}

export function allProblems(root) {
  return SCOPE.flatMap((scope) => rustFiles(join(root, scope))).flatMap((file) =>
    pauseProblems(readFileSync(file, "utf8")).map((p) => ({ file: relative(root, file), ...p })),
  );
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const root = join(dirname(fileURLToPath(import.meta.url)), "..");
  const problems = allProblems(root);
  for (const p of problems) console.error(`${p.file}:${p.line}: ${p.problem}`);
  if (problems.length) {
    console.error(`\ncheck-e2e-pauses: ${problems.length} unexplained fixed wait(s)`);
    process.exit(1);
  }
  console.log("check-e2e-pauses: ok");
}
