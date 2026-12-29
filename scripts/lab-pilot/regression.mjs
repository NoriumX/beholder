import { spawnSync } from "node:child_process";
import { mkdirSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";

export function selection(pairs, files) {
  const matches = (pair, file) => pair.paths?.some((p) => p.endsWith("/") ? file.startsWith(p) : p === file);
  if (!files.length || files.some((f) => !pairs.some((p) => matches(p, f)))) return pairs;
  return pairs.filter((p) => files.some((f) => matches(p, f)));
}

export function reports(result) {
  const valid = (list, count) => Array.isArray(list) && list.length === count && list.every((v) => Number.isSafeInteger(v) && v > 0);
  if (result !== null && (!valid(result.attempts, 4) || !valid(result.overlaps, 2) ||
    result.attempts.some((ms, i) => ms < result.overlaps[Math.floor(i / 2)]))) throw new Error("Incomplete regression evidence.");
  const { attempts, overlaps } = result ?? { attempts: [], overlaps: [] };
  const rows = attempts.map((ms, i) => ({
    name: `Round ${Math.floor(i / 2) + 1} profile ${i % 2 + 1}`, ms, overlap: overlaps[Math.floor(i / 2)],
  }));
  const details = rows.map(({ name, ms }) => `<testcase classname="Lab" name="${name}" time="${ms / 1000}"/>`).join("");
  const junit = `<testsuite name="Verified regression" tests="${rows.length || 1}" failures="${result ? 0 : 1}">${details ||
    '<testcase name="Release verification"><failure message="Verification incomplete. Review Lab locally."/></testcase>'}</testsuite>`;
  const html = `<!doctype html><html lang="en"><meta charset="utf-8"><title>Lab regression</title>
<style>body{max-width:48rem;margin:10vh auto;font:16px system-ui}th,td{padding:1rem;text-align:left;border-bottom:1px solid #aaa}</style>
<h1>Release verification · ${result ? "Passed" : "Incomplete"}</h1>${result ?
    `<table><tr><th>Attempt</th><th>Scenario</th><th>Overlap</th></tr>${rows.map(({name,ms,overlap}) =>
      `<tr><td>${name}</td><td>${ms} ms</td><td>${overlap} ms</td></tr>`).join("")}</table>` :
    "<p>Review the failed or blocked run in Lab.</p>"}</html>`;
  return { json: JSON.stringify({ verified: Boolean(result), attempts, overlaps }), junit, html };
}

export function run(plan, output, files, binary, execute = spawnSync) {
  const ref = /^catalog\/[A-Za-z0-9_-]+\.toml#[A-Za-z0-9_-]+$/;
  if (!binary || !Array.isArray(plan) || !plan.length || plan.some((p) => !Array.isArray(p?.pair) ||
    p.pair.length !== 2 || p.pair.some((r) => typeof r !== "string" || !ref.test(r)) ||
    p.pair[0].split("#")[0] === p.pair[1].split("#")[0] ||
    (p.paths != null && (!Array.isArray(p.paths) || p.paths.some((s) => typeof s !== "string" || !s))))) {
    throw new Error("Expected a Beholder executable and a list of reviewed catalog pairs.");
  }
  mkdirSync(output, { recursive: true, mode: 0o700 });
  if (readdirSync(output).length) throw new Error("Use an empty report directory.");
  const selected = selection(plan, files);
  for (const item of selected) {
    const index = plan.indexOf(item) + 1;
    const { status, stdout } = execute(binary, ["--lab-regression", ...item.pair], {
      encoding: "utf8", stdio: ["ignore", "pipe", "ignore"], maxBuffer: 4 * 1024 * 1024,
    });
    const matches = stdout?.match(/^BEHOLDER_RESULT .+$/gm);
    let report = reports(null);
    if (status === 0 && matches?.length === 1) {
      try {
        report = reports(JSON.parse(matches[0].slice("BEHOLDER_RESULT ".length)));
      } catch {
        report = reports(null);
      }
    }
    for (const [format, data] of Object.entries(report)) {
      writeFileSync(join(output, `pair-${index}.${format === "junit" ? "xml" : format}`), data, { flag: "wx", mode: 0o600 });
    }
    if (!JSON.parse(report.json).verified) return 1;
  }
  return 0;
}

if (import.meta.main) {
  const [file, out, ...files] = process.argv.slice(2);
  try {
    process.exitCode = run(JSON.parse(readFileSync(file, "utf8")), out, files, process.env.BEHOLDER_APP);
  } catch {
    console.error("Check the plan, BEHOLDER_APP and the unused report directory.");
    process.exitCode = 2;
  }
}
