import { create } from "zustand";

export const caseLabels = { control: "Standard checkout", server: "Server retry", loss: "Connection loss" };
type Variant = keyof typeof caseLabels;

export interface RestoreTarget {
  variant: Variant;
  serial: string;
  avd: string;
  transport: string;
  pin: string;
}

export interface DraftStep {
  action: string;
  screen: string;
  rows: number;
  status: number;
  interrupted: boolean;
  png?: string;
}

export interface SavedDraft {
  source: Variant;
  traceSha256: string;
  build: string;
  locale: string;
  layout: string;
  item: string;
  price: number;
  catalog: number[];
  steps: DraftStep[];
  choices: RestoreTarget[];
}

export interface DraftFolder {
  drafts: SavedDraft[];
  issues: string[];
}

export interface RestoreResult {
  parent: string;
  out: string;
  elapsedMs: number;
  result: SavedDraft;
}

export const useLabCanvas = create<{ from: "lab" | "canvas" | null; tool: "restore" | "preview" }>(() => ({
  from: null, tool: "restore",
}));

export function checkResult(draft: SavedDraft, target: RestoreTarget, report: RestoreResult) {
  const next = report.result;
  const last = next.steps[next.steps.length - 1];
  if (report.parent !== draft.traceSha256 || next.source !== target.variant || next.build !== draft.build ||
      next.locale !== draft.locale || next.layout !== draft.layout || next.item !== draft.item || next.price !== draft.price ||
      next.catalog.join() !== draft.catalog.join() || !next.steps.some((s) => s.action === "save" && s.rows === 1) ||
      next.steps.some((s) => s.interrupted) !== (target.variant === "loss") ||
      last?.status !== 200 || last.rows !== 1) {
    throw new Error("The result does not match the selected draft. Reopen the run folder.");
  }
  return report;
}

export function paths(draft: SavedDraft, result?: SavedDraft) {
  const save = draft.steps.findIndex((s) => s.action === "save");
  const nodes = [{ id: "draft", label: "Saved draft", step: draft.steps[save], x: 0, y: 100, width: 248, height: 394 }];
  const links: { from: string; to: string }[] = [];
  for (const [key, run, y] of [["original", draft, 0], ["restored", result, 330]] as const) {
    if (!run) continue;
    const tail = run.steps.slice(run.steps.findIndex((s) => s.action === "save") + 1);
    let from = "draft";
    tail.forEach((step, i) => {
      const id = key + i;
      const label = step.interrupted ? "Connection lost" : step.action === "recover" ? "Draft recovered" : "Payment preview";
      const x = tail.length === 1 ? 502 : 344 + i * 324;
      nodes.push({ id, label, step, x, y, width: 248, height: 264 });
      links.push({ from, to: id });
      from = id;
    });
  }
  return { nodes, links, save };
}
