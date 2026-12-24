import type { CatalogModule } from "./catalog";
import type { ScenarioDraft } from "./scenarioDraft";
import { isRunActive } from "./summary";
import type { Lab } from "./types";

export function proposalBusy({ running, runs }: Pick<Lab, "running" | "runs">) {
  return isRunActive(running) || !!runs?.some(isRunActive);
}

export function proposalView(selection: { kind: string; id?: string } | null, proposals?: Proposal[]) {
  const pending = selection?.kind === "proposal" ? proposals?.find((p) => p.id === selection.id) : undefined;
  return { pending, showCoverage: selection?.kind === "coverage" || (selection?.kind === "proposal" && !pending) };
}

export interface Proposal {
  id: string;
  draft: {
    file: string;
    revision: string;
    name: string;
    actions: string[];
    feature: string | null;
    requires: string | null;
    values: Record<string, string>;
    template: string | null;
    repairOf?: string | null;
    serviceRepair?: { attempt: string; enqueued: number };
  };
}

export function proposalPlan(module: CatalogModule, { draft }: Pick<Proposal, "draft">) {
  if (draft.file !== module.file || draft.revision !== module.revision) return;
  const path = draft.actions.flatMap((id) => module.actions.find((a) => a.id === id) ?? []);
  const template = module.scenarios.find((s) => s.id === draft.template);
  if (!path.length || path.length !== draft.actions.length || (draft.template && !template)) return;
  const plan: ScenarioDraft = { path, parts: draft.actions, values: draft.values };
  return {
    plan, template, name: draft.name,
    feature: draft.feature ?? template?.feature ?? "",
    requires: draft.requires ?? template?.requires ?? "",
  };
}
