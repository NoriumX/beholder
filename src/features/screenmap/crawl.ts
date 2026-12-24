import type { Screen, ScreenElement, ScreenMap, Transition } from "./types";

export interface CrawlFiles {
  document: unknown;
  images: Record<string, string>;
}

interface Finding {
  condition: string;
  rule: string;
  detail: string;
  after: string;
  allowed: boolean;
  reproduce: string[];
}

export interface CrawlScreen {
  screen: Screen;
  title: string;
  activity: string;
  captures: [string, string][];
  findings: Finding[];
  actions: { label: string; to: string }[];
  steps: string[];
}

export interface Crawl {
  map: ScreenMap;
  details: Map<string, CrawlScreen>;
  images: Map<string, string>;
  warnings: string[];
  conditions: string[];
  checks: number | null;
  seconds: number | null;
}

type Row = Record<string, unknown>;
const object = (v: unknown): Row => v && typeof v === "object" && !Array.isArray(v) ? v as Row : {};
const str = (v: unknown) => typeof v === "string" ? v : "";
const strings = (v: unknown) => Array.isArray(v) ? v.map(str).filter(Boolean) : [];
const number = (v: unknown) => typeof v === "number" && Number.isFinite(v) && v >= 0 ? v : null;

function rows(v: unknown, name: string, max: number) {
  if (!Array.isArray(v) || v.length > max) throw new Error(`Invalid apksim ${name}. Expected up to ${max} entries.`);
  return v.map(object);
}

function bounds(box: unknown, size: unknown): ScreenElement["bounds"] {
  if (!Array.isArray(box) || !Array.isArray(size) || box.length !== 4 || size.length !== 2 ||
      [...box, ...size].some((n) => number(n) === null)) return null;
  const [x, y, right, bottom] = box;
  const [width, height] = size;
  if (right <= x || bottom <= y || right > width || bottom > height) return null;
  return [x / width, y / height, (right - x) / width, (bottom - y) / height];
}

export function parseCrawl({ document, images }: CrawlFiles): Crawl {
  const raw = object(document);
  const details = new Map<string, CrawlScreen>();
  const warnings: string[] = [];
  const links = new Map<string, Transition>();
  const controls = new Map<string, Map<string, ScreenElement>>();
  const screens = rows(raw.screens, "screens", 1000).map((s): Screen => {
    const name = str(s.id);
    if (!name || details.has(name)) throw new Error("Each crawl screen needs a unique ID.");
    const elements: ScreenElement[] = [];
    const lookup = new Map<string, ScreenElement>();
    for (const a of rows(s.actions ?? [], "actions", 10000)) {
      const id = str(a.label) || str(a.cmd);
      if (!id) continue;
      const element: ScreenElement = { id, kind: "text", taps: 0, bounds: bounds(a.box, s.size) };
      elements.push(element);
      if (str(a.cmd)) lookup.set(str(a.cmd), element);
      if (!lookup.has(id)) lookup.set(id, element);
    }
    controls.set(name, lookup);
    const screen: Screen = { name, elements, navigator: null, firstSeen: 0, lastSeen: 0, visits: 1 };
    const activity = str(s.activity);
    const captures = Object.entries(object(s.captures)).filter((x): x is [string, string] => typeof x[1] === "string");
    details.set(name, {
      screen, activity, title: str(s.title) || activity.split(".").pop() || name, captures,
      findings: [], actions: [], steps: strings(object(s.path).steps),
    });
    return screen;
  });
  if (!screens.length) throw new Error("This crawl contains no screens.");
  const viaCounts = new Map<string, { element: string; count: number }>();
  const interrupted = [raw.stopped, raw.incomplete, raw.cut_by, raw.unexplored].some((v) =>
    v === true || (number(v) ?? 0) > 0 || (Array.isArray(v) && v.length > 0) || !!str(v).trim());
  const missingEdges = interrupted && raw.edges == null;
  if (missingEdges) warnings.push("Navigation evidence unavailable.");
  let unresolved = 0;
  for (const edge of rows(missingEdges ? [] : raw.edges, "edges", 50000)) {
    const from = str(edge.from);
    const to = str(edge.to);
    const label = str(edge.action) || str(edge.cmd) || "Interaction";
    const source = details.get(from);
    source?.actions.push({ label, to });
    const control = controls.get(from)?.get(str(edge.cmd)) ?? controls.get(from)?.get(label);
    if (control) control.taps++;
    if (!source || !details.has(to)) {
      unresolved++;
      continue;
    }
    const key = JSON.stringify([from, to]);
    const link: Transition = links.get(key) ?? { from, to, count: 0, declared: false, via: [] };
    link.count++;
    const actionKey = JSON.stringify([from, to, label]);
    const via = viaCounts.get(actionKey);
    if (via) via.count++;
    else {
      const entry = { element: label, count: 1 };
      link.via.push(entry);
      viaCounts.set(actionKey, entry);
    }
    links.set(key, link);
  }
  if (unresolved) warnings.push(`Unresolved transitions: ${unresolved}`);
  if (interrupted) {
    warnings.push("Exploration did not finish. Some screens may be missing.");
  }
  const sweep = object(raw.sweep);
  const conditions = [...new Set(strings(sweep.plan))];
  const checks = Number.isSafeInteger(sweep.checked) ? number(sweep.checked) : null;
  const skipped = strings(sweep.skipped);
  for (const condition of skipped) warnings.push(`Skipped check: ${condition}`);
  if (typeof sweep.skipped === "number" && sweep.skipped > 0) {
    warnings.push(`Skipped checks: ${sweep.skipped}`);
  }
  if (conditions.length && (checks == null || checks < conditions.length) && !skipped.length && !sweep.skipped) {
    warnings.push("Some planned conditions have no recorded result.");
  }
  for (const f of rows(raw.findings ?? [], "findings", 10000)) {
    const source = details.get(str(f.screen));
    const rule = str(f.rule) || str(f.kind) || "Finding";
    const detail = str(f.detail) || rule;
    if (!source) warnings.push(detail);
    else source.findings.push({ rule, detail, condition: str(f.perturbation) || rule, after: str(f.after), allowed: f.allowed === true,
      reproduce: [...strings(f.repro), ...strings(f.repro_cmds)] });
  }
  const app = str(raw.apk).split(/[/\\]/).pop() || "Imported APK";
  return {
    map: { version: 2, app, generatedAt: 0, screens, transitions: [...links.values()], sessions: [] },
    details, warnings, conditions, checks, seconds: number(object(raw.seconds).total),
    images: new Map(Object.entries(images).filter(([, data]) => data.startsWith("data:image/png;base64,"))),
  };
}

export function imageReferences(crawl: Crawl) {
  return new Set([...crawl.details.values()].flatMap((s) => [
    ...s.captures.map(([, path]) => path), ...s.findings.map((f) => f.after),
  ]).filter(Boolean));
}

export function evidenceGroups(info: CrawlScreen) {
  const groups = new Map<string, Finding[]>();
  for (const finding of info.findings) {
    const key = JSON.stringify([finding.condition, finding.after]);
    const group = groups.get(key) ?? [];
    group.push(finding);
    groups.set(key, group);
  }
  return [...groups.values()];
}
