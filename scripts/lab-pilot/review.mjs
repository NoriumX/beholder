import { spawnSync } from "node:child_process";
import { readFileSync, statSync, writeFileSync } from "node:fs";

const verdicts = new Set(["pass", "fail", "inconclusive"]);

function verdict(value) {
  if (!verdicts.has(value)) throw new Error("Invalid verdict");
  return `<span class="${value}">${value}</span>`;
}

function duration(run) {
  if (!Number.isSafeInteger(run.durationMs) || run.durationMs < 1) throw new Error("Invalid duration");
  return `<td>${run.durationMs} ms</td>`;
}

function input(run) {
  if (run.wrongTarget === true || run.duplicateInput === true) return "flagged";
  return run.wrongTarget === false && run.duplicateInput === false ? "verified" : "unverified";
}

export function review(study, blockers) {
  if (study.version !== 1 || !study.pairs?.length || !Array.isArray(blockers)) throw new Error("Invalid pilot");
  const layouts = new Map();
  const scenarios = new Map();
  let flagged = 0;
  for (const [i, pair] of study.pairs.entries()) {
    const { candidate, reference, layout } = pair;
    if (!candidate.fixture || reference.fixture !== candidate.fixture) throw new Error("Incompatible fixtures");
    if (!layouts.has(layout)) layouts.set(layout, []);
    if (!scenarios.has(pair.case)) scenarios.set(pair.case, scenarios.size + 1);
    const expected = study.expected[pair.case];
    const attention = [candidate, reference].some((run) => run.verdict !== expected || input(run) !== "verified");
    if (attention) flagged++;
    layouts.get(layout).push(`<tr class="${attention ? "review" : "matched"}">
      <td>${i + 1}</td><td>Case ${scenarios.get(pair.case)}</td><td>${verdict(expected)}</td>
      <td>${verdict(reference.verdict)}</td>${duration(reference)}<td>${input(reference)}</td>
      <td>${verdict(candidate.verdict)}</td>${duration(candidate)}<td>${input(candidate)}</td></tr>`);
  }
  const sections = [...layouts.values()].map((rows, i) => `<details open><summary>Layout ${i + 1} · ${rows.length} pairs</summary>
    <table><thead><tr><th colspan="3">Control</th><th colspan="3">Reference</th><th colspan="3">Candidate</th></tr>
    <tr>${["Pair", "Scenario", "Expected", "Verdict", "Time", "Input", "Verdict", "Time", "Input"].map((v) => `<th>${v}</th>`).join("")}</tr></thead>
    <tbody>${rows.join("")}</tbody></table></details>`).join("");
  return `<!doctype html><html lang="en"><meta charset="utf-8">
  <meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'; base-uri 'none'; form-action 'none'">
  <meta name="viewport" content="width=device-width,initial-scale=1">
  <title>Beholder · Pilot review</title>
  <style>
  body{background:#101116;color:#ebedf4;font:15px system-ui;margin:4% auto;max-width:1100px;padding:0 20px}
  h1{letter-spacing:-.04em;font-size:34px;margin:12px 0}p,small{color:#bbc0d2}summary,label,input{cursor:pointer}
  details{margin:24px 0;overflow:auto;border:1px solid #323643;border-radius:12px;background:#181a22}
  summary{padding:18px;font-weight:600}table{width:100%;border-collapse:collapse;font-variant-numeric:tabular-nums}
  th,td{padding:12px 14px;text-align:left;border-top:1px solid #323643;font-size:14px;white-space:nowrap}
  th{color:#c5c9da;background:#202431}thead tr:first-child th{color:#9eb5ff}
  tr>*:nth-child(4),tr>*:nth-child(7),thead tr:first-child th+th{border-left:1px solid #323643}
  span{font-weight:600}.pass{color:#6de2b0}.fail{color:#ff9e95}.inconclusive{color:#ffd180}
  .review td:first-child{border-left:3px solid #ffb875}input:checked~details .matched{display:none}
  </style><main><small>BEHOLDER / LAB &nbsp; · &nbsp; OFFLINE REVIEW V1</small>
  <h1>${study.pairs.length} paired runs</h1>
  <p>${blockers.length ? `Adoption blocked · ${blockers.length} open criteria` : "Ready for review"} · ${scenarios.size} scenarios · ${layouts.size} layouts</p>
  <p>Compare both verdicts with the expected outcome. A failure can be correct for a seeded defect. Labels are local to this report.</p>
  <input id="filter" type="checkbox"> <label for="filter">Only verdict mismatches or input concerns (${flagged})</label>
  ${sections}</main></html>`;
}

if (import.meta.main) {
  const [path, output] = process.argv.slice(2);
  try {
    if (!output?.endsWith(".html") || !statSync(path).isFile() || statSync(path).size > 4 * 1024 * 1024) throw new Error();
    const input = readFileSync(path, "utf8");
    const run = spawnSync(process.env.BEHOLDER_ENGINE ?? "target/debug/bh-engine", ["pilot", "-"], { input, encoding: "utf8", timeout: 15000 });
    if (![0, 2].includes(run.status)) throw new Error();
    const html = review(JSON.parse(input), JSON.parse(run.stdout).blockers);
    writeFileSync(output, html, { flag: "wx", mode: 0o600 });
  } catch {
    console.error("Review requires a valid paired study, matching fixtures, a local engine and a new .html file.");
    process.exitCode = 3;
  }
}
