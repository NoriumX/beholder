import { sentence } from "./caseDraft";
import type { Decision } from "./ReplayTrace";
import { display, fact, linear, type Recording } from "./traceHistory";

interface Mask { x: number; y: number; width: number; height: number }
interface Frame { step: number; state: "after"; png: string }
interface Bundle {
  version: number;
  build: string;
  fixture: string;
  layout: string;
  locale: string;
  trace: Recording;
  frames: Frame[];
  masks?: Mask[];
}

export const maxReviewBytes = 12 * 1024 * 1024;
const maxPixels = 5_000_000;

function stable(value: unknown): string {
  return JSON.stringify(value, (_, item) => item && typeof item === "object" && !Array.isArray(item)
    ? Object.fromEntries(Object.keys(item).sort().map((key) => [key, item[key]])) : item);
}

function read(source: string): Bundle {
  if (new TextEncoder().encode(source).length > maxReviewBytes) throw new Error("Review exceeds 12 MiB.");
  const data = JSON.parse(source, (_, value) => {
    if (typeof value === "number" && !Number.isSafeInteger(value)) throw new Error("Unsafe review number.");
    return value;
  }) as Bundle;
  if (data?.version !== 1 || data.trace?.version !== 1 || !Array.isArray(data.frames) ||
    [data.fixture, data.layout, data.locale, data.build].some((field) =>
      typeof field !== "string" || !field.trim() || field.length > 180)) {
    throw new Error("Choose a v1 review with build, fixture, layout, locale, trace and frames.");
  }
  const masks = data.masks ?? [];
  if (!Array.isArray(masks) || masks.length > 32 || masks.some((m) =>
    ![m?.x, m?.y, m?.width, m?.height].every(Number.isSafeInteger) || m.x < 0 || m.y < 0 || m.width < 1 || m.height < 1)) {
    throw new Error("Invalid mask rectangles.");
  }
  if (!Array.isArray(data.trace.plan?.steps) || data.trace.plan.steps.length > 64 ||
    !Array.isArray(data.trace.attempts) || data.trace.attempts.length > 64) {
    throw new Error("Choose a recording of up to 64 planned inputs.");
  }
  const seen = new Set<number>();
  for (const frame of data.frames) {
    if (frame?.state !== "after" || !Number.isInteger(frame.step) || frame.step < 1 ||
      !data.trace.attempts[frame.step - 1]?.observations?.length || seen.has(frame.step) ||
      typeof frame.png !== "string" || frame.png.length > 4 * 1024 * 1024 || !/^iVBORw0KGgo[A-Za-z0-9+/]+=*$/.test(frame.png)) {
      throw new Error("Each frame needs a unique observed step, after state and base64 PNG.");
    }
    seen.add(frame.step);
  }
  return data;
}

function expand({ plan }: Recording) {
  const steps: typeof plan.steps = [];
  let budget = 1024;
  function visit(items: typeof steps, depth: number) {
    if (!items?.length || depth > 16) throw new Error("Cannot expand this plan.");
    for (const step of items) {
      if (--budget < 0 || steps.length >= 64) throw new Error("Review up to 64 expanded inputs.");
      if ("run" in step.action) visit(plan.flows?.[step.action.run] ?? [], depth + 1);
      else steps.push(step);
    }
  }
  visit(plan.steps, 0);
  return steps;
}

function align(trace: Recording, decision: Decision, steps: Recording["plan"]["steps"]) {
  const inputs = linear(trace) ? trace.attempts.map((_, i) => i + 1) : decision.alignment ?? [];
  let seen = 0;
  for (const [i, input] of inputs.entries()) {
    const step = steps[i];
    if (!step || (input === null ? !Object.keys(step.when ?? {}).length :
      input !== ++seen || stable(trace.attempts[input - 1]?.action) !== stable(step.action))) {
      throw new Error("The recorded actions do not align with the plan.");
    }
  }
  if (seen !== trace.attempts.length || inputs.length - seen !== decision.skipped) {
    throw new Error("Replay could not align every recorded input.");
  }
  return inputs;
}

export async function compareRuns(reference: string, candidate: string, replay: (document: string) => Promise<Decision>) {
  const base = read(reference);
  const next = read(candidate);
  for (const field of ["fixture", "layout", "locale"] as const) {
    if (base[field] !== next[field]) throw new Error(`Incompatible ${field}. Select comparable runs.`);
  }
  if (stable(base.masks ?? []) !== stable(next.masks ?? [])) throw new Error("Use identical masks for both runs.");
  const decisions = await Promise.all([base, next].map((item) => replay(JSON.stringify(item.trace))));
  if (decisions[0].verdict !== "pass") throw new Error("The reference must pass offline replay.");
  if (stable(base.trace.plan) !== stable(next.trace.plan)) throw new Error("Use the same plan for both runs.");
  const planned = expand(base.trace);
  const [referenceInputs, candidateInputs] = [base, next].map(({ trace }, i) => align(trace, decisions[i], planned));
  if (referenceInputs.length !== planned.length || !base.trace.attempts.length) throw new Error("The reference must exercise the plan.");
  const masks = base.masks ?? [];
  let pixels = 0;
  const steps = [];
  for (const [i, step] of planned.entries()) {
    const inputs = [referenceInputs[i], candidateInputs[i]];
    const [a, b] = [base, next].map(({ trace }, j) => inputs[j] ? trace.attempts[inputs[j]! - 1] : undefined);
    const first = a?.observations[a.observations.length - 1]?.facts;
    const second = b?.observations[b.observations.length - 1]?.facts;
    const expected = { ...step.expect, ...(i === planned.length - 1 && base.trace.plan.expect) };
    const keys = new Set([...Object.keys(expected), ...Object.keys(first ?? {}), ...Object.keys(second ?? {})]);
    if (keys.size > 128) throw new Error("Review supports up to 128 fields per step.");
    const fields = [...keys].map((key) => ({
      key, base: fact(first, key), next: fact(second, key), expected: fact(expected, key),
    }));
    const frames = [];
    for (const [j, item] of [base, next].entries()) {
      const frame = item.frames.find((f) => f.step === inputs[j]);
      const picture = frame && await maskFrame(frame.png, masks);
      pixels += picture ? picture.width * picture.height : 0;
      if (pixels > 48_000_000) throw new Error("Too many image pixels. Review fewer frames.");
      frames.push(picture);
    }
    const [before, after] = frames;
    if (before && after && (before.width !== after.width || before.height !== after.height)) {
      throw new Error("Frame sizes differ. Select comparable runs.");
    }
    const visual = inputs[1] === undefined ? "Candidate input missing" :
      !a && !b ? "Both skipped" : !a ? "Reference skipped" : !b ? "Candidate skipped" :
      before && after ? "" : "Missing frame";
    const difference = before && after ? pixelDifference(before.pixels, after.pixels) : null;
    const changed = visual !== "Both skipped" && (!first || !second || a?.ack !== b?.ack || fields.some((f) => f.base !== f.next) ||
      (decisions[1].verdict !== "pass" && decisions[1].step === i + 1));
    const acks = [a, b].map((item, j) => inputs[j] === null ? "Skipped" : item?.ack);
    steps.push({ name: sentence(step), fields, changed, visual, difference, frames: frames.map((f) => f?.png), acks });
  }
  return { name: base.trace.plan.name, builds: [base.build, next.build], masks, steps, decisions };
}

async function maskFrame(source: string, masks: Mask[]) {
  const header = atob(source.slice(0, 32));
  if (header.length < 24 || header.slice(12, 16) !== "IHDR") throw new Error("Invalid PNG header.");
  const size = new DataView(Uint8Array.from(header, (c) => c.charCodeAt(0)).buffer);
  const width = size.getUint32(16);
  const height = size.getUint32(20);
  if (!width || !height || width > 8192 || height > 8192 || width * height > maxPixels) throw new Error("Invalid frame size.");
  const image = new Image();
  image.src = "data:image/png;base64," + source;
  await image.decode();
  if (image.naturalWidth !== width || image.naturalHeight !== height) throw new Error("Invalid frame dimensions.");
  const canvas = document.createElement("canvas");
  canvas.width = width;
  canvas.height = height;
  const ctx = canvas.getContext("2d");
  if (!ctx) throw new Error("Image comparison unavailable.");
  ctx.drawImage(image, 0, 0);
  ctx.fillStyle = "#222635";
  for (const mask of masks) {
    if (mask.x + mask.width > width || mask.y + mask.height > height) throw new Error("Mask outside a frame.");
    ctx.fillRect(mask.x, mask.y, mask.width, mask.height);
  }
  const png = canvas.toDataURL("image/png");
  if (!png.startsWith("data:image/png;base64,")) throw new Error("Could not mask this frame.");
  return { png, width, height, pixels: new Uint32Array(ctx.getImageData(0, 0, width, height).data.buffer) };
}

export function pixelDifference(a: Uint32Array, b: Uint32Array) {
  let count = 0;
  for (let i = 0; i < a.length; i++) if (a[i] !== b[i]) count++;
  return 100 * count / a.length;
}

function escape(value: string) {
  return value.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/"/g, "&quot;");
}

export function visualVerdict(report: Awaited<ReturnType<typeof compareRuns>>, threshold: number) {
  if (!Number.isFinite(threshold) || threshold < 0 || threshold > 100) throw new Error("Invalid pixel threshold.");
  const steps = report.steps.filter((s) => s.visual !== "Both skipped");
  const exact = steps.flatMap(s => s.fields).filter(f => f.expected !== undefined);
  if (report.decisions[1].verdict === "fail" || exact.some(f => f.next !== undefined && f.next !== f.expected)) return "fail";
  if (steps.some((s) => s.difference !== null && s.difference > threshold)) return "fail";
  if (report.decisions[1].verdict !== "pass" || exact.some(f => f.next === undefined)) return "inconclusive";
  return steps.length && steps.every((s) => s.difference !== null) ? "pass" : "inconclusive";
}

export function renderReview(report: Awaited<ReturnType<typeof compareRuns>>, threshold = 0) {
  const visualStatus = visualVerdict(report, threshold);
  const { name, builds, decisions, masks, steps } = report;
  const first = steps.findIndex((s) => s.changed || (s.difference ?? 0) > threshold);
  const title = first < 0 ? "No aligned step differences" : "First difference · Step " + (first + 1);
  const masked = masks.map((m) => `(${m.x}, ${m.y}) ${m.width} × ${m.height}`).join(" · ");
  const sides = ["Reference", "Candidate"];
  const sections = steps.map((step, i) => {
    const cards = sides.map((side, j) => {
      const image = step.frames[j];
      const verdict = decisions[j].verdict;
      return `<article><h3>${side} <span class="${verdict}">Run · ${verdict}</span></h3>
        <small>Build ${escape(builds[j].slice(0,12))} · ${escape(step.acks[j] ?? "Input missing")}</small>
        ${image ? `<img alt="${side} after step ${i+1}" src="${image}">` : step.acks[j] === "Skipped" ? "" : '<p>Missing frame</p>'}</article>`;
    }).join("");
    const rows = [...step.fields].sort((a, b) => Number(b.base !== b.next) - Number(a.base !== a.next)).map((f) =>
      `<tr class="${f.base !== f.next ? "change" : ""}"><th>${escape(f.key)}</th><td>${escape(display(f.base))}</td><td>${escape(display(f.next))}</td><td>${f.expected === undefined ? "—" : escape(display(f.expected))}</td></tr>`).join("");
    const pixels = step.difference === null ? step.visual : step.difference === 0 ? "Same pixels"
      : `${step.difference.toPrecision(3)}% changed · ${step.difference > threshold ? "Above threshold" : "Within threshold"}`;
    const visual = step.fields.some(f => f.expected !== undefined && f.next !== undefined && f.next !== f.expected)
      ? `Expected field mismatch · ${pixels}` : pixels;
    return `<details ${i === Math.max(first,0) ? "open" : ""}><summary>Step ${i+1} · ${escape(step.name)} <small>${visual}</small></summary>
      <div class="pair">${cards}</div>
      <table><thead><tr><th>Field</th><th>Reference</th><th>Candidate</th><th>Expected</th></tr></thead><tbody>${rows}</tbody></table></details>`;
  }).join("");
  return `<!doctype html><html lang="en"><meta charset="utf-8">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; img-src data:; style-src 'unsafe-inline'; base-uri 'none'; form-action 'none'">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>Beholder · Run comparison</title>
<style>
:root{color-scheme:dark}body{background:#121317;color:#eef0f6;font:14px/1.45 system-ui;max-width:930px;margin:0 auto;padding:22px;overflow-wrap:anywhere}
header,summary,h3{display:flex;align-items:center;justify-content:space-between;gap:10px;flex-wrap:wrap}
header,small,footer{color:#b3b8c8;font-size:12px}h1{font-size:24px;margin:12px 0 4px;letter-spacing:-.6px}
h3{margin:0;font-size:14px}p{margin:5px 0 14px}details{border:1px solid #323540;border-radius:12px;margin-top:12px;overflow:hidden}
summary{font-weight:600;background:#21232c;cursor:pointer;padding:12px 16px;justify-content:start}
summary:before{content:'+'}details[open] summary:before{content:'–'}summary small{margin-left:auto}
.pair{display:grid;grid-template-columns:1fr 1fr;gap:1px;background:#323540}article{background:#1a1c23;padding:12px 16px}
img{display:block;max-width:100%;max-height:350px;margin:10px auto 0;border-radius:9px}span{padding:2px 8px;border-radius:6px;text-transform:capitalize;font-size:12px}
.pass{background:#15372e;color:#95e4c5}.fail{background:#522a30;color:#ffb3af}.inconclusive{background:#48391d;color:#ffd48d}
table{border-collapse:collapse;text-align:left;table-layout:fixed;width:100%;font-size:13px}td,th{padding:8px 12px;border-top:1px solid #323540}th{color:#b3b8c8;font-weight:500}
.change{background:#382b23;color:#ffd4a7}.change th{color:inherit}footer{margin-top:16px}
</style>
<header><strong>BEHOLDER · OFFLINE REVIEW / V1</strong>${title}</header>
<h1>${escape(name)}</h1><p>${escape(decisions[1].reason)}${decisions[1].step ? " · Step " + decisions[1].step : ""} · ${decisions[1].confirmed} inputs confirmed · ${decisions[1].skipped} skipped</p>
<small>After each input · ${masked ? "Masked regions " + masked : "No masks"} · Pixel threshold ${threshold}% · Visual verdict · ${visualStatus}. Expected fields must match exactly and replay must pass.</small>
${sections}<footer>Local copy · Outside remote revocation. Missing evidence is unknown. Build and fixture labels come from the selected files.</footer></html>`;
}
