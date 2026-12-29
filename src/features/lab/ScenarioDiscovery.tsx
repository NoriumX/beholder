import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { ArrowUpRight, Waypoints, X } from "lucide-react";
import { Button } from "../../components/ui/Button";
import { Modal } from "../../components/ui/Modal";
import { Select } from "../../components/ui/Select";
import { qError } from "../../lib/query";
import { invoke } from "../../lib/tauri";
import { labQueryKey } from "../../queries/lab";
import type { CatalogModule } from "./catalog";
import type { Proposal } from "./proposals";

export interface Candidate {
  draft: Omit<Proposal["draft"], "template">;
  reason: "unusedAction" | "newTransition";
  status: "ready" | "needsInput" | "needsServices" | "needsReview";
  parameters: string[];
  checks: number;
  interactions: number;
  freshInstall: boolean;
}

interface Discovery {
  candidates: Candidate[];
  limited: boolean;
  actionCount: number;
  usedActions: number;
  unreached: string[];
  savedScenarios: number;
}

interface Props {
  dir: string;
  module: CatalogModule;
  onReview: (item: Candidate) => void;
  onClose: () => void;
}

export function reasonFor(item: Candidate) {
  return item.reason === "unusedAction" ? "Action missing from saved scenarios" : "New transition between known actions";
}

export function ScenarioDiscovery({ dir, module, onReview, onClose }: Props) {
  const [action, setAction] = useState("");
  const { file, revision } = module;
  const result = useQuery({
    queryKey: [...labQueryKey, "discover", dir, file, revision, action],
    queryFn: () => invoke<Discovery>("lab_discover", { dir, file, revision, action: action || null }),
    retry: false,
  });
  const data = result.data;
  const names = new Map(module.actions.map((a) => [a.id, a.name]));
  const labels = (ids: string[]) => ids.map((id) => names.get(id) ?? id).join(" → ");
  return <Modal open onClose={onClose} ariaLabel="Discover scenarios" className="!max-w-[calc(100vw-3rem)]" width={660}>
    <div className="space-y-4 p-5 text-[12px]">
      <header className="flex items-center gap-2">
        <Waypoints size={18} className="text-accent" />
        <h2 className="mr-auto text-[17px] font-semibold">Discover scenarios</h2>
        <Button icon={X} size="icon" aria-label="Close discovery" onClick={onClose} />
      </header>
      <p className="break-words text-muted">{module.name} · Find gaps in saved paths. No device access or test execution.</p>
      <Select label="Focus on an action" value={action} onChange={(e) => setAction(e.target.value)}>
        <option value="">All actions</option>
        {module.actions.map((a) => <option key={a.id} value={a.id}>{a.name} · {a.from} → {a.to}</option>)}
      </Select>
      {result.isLoading && <p role="status">Checking possible paths…</p>}
      {result.isError && <p role="alert" className="text-danger">{qError(result.error) ?? "Refresh this module."}</p>}
      {data && !result.isError && <>
        <p>{data.usedActions} of {data.actionCount} actions used · {data.savedScenarios} saved {data.savedScenarios === 1 ? "scenario" : "scenarios"}</p>
        {data.limited && <p className="text-warn">Search limit reached. Select an action to narrow the search.</p>}
        {data.unreached.length > 0 && <p className="break-words text-warn">No entry path found for {data.unreached.map((id) => names.get(id)).join(", ")}. {module.fresh_install ? "Record a path from launch." : "Choose an action or record a starting screen."}</p>}
        {!data.candidates.length && <p role="status">{!data.actionCount ? "Record an action in Screen Map first." : "No new path found in this search. Check coverage for missing execution evidence."}</p>}
        {data.candidates.map((item) => {
          const blocked = item.status === "needsServices" || item.status === "needsReview";
          return <article className="space-y-2 rounded-xl border border-line bg-bg p-4" key={JSON.stringify(item.draft.actions)}>
            <div className="flex flex-wrap items-center justify-between gap-2">
              <span className="font-medium text-accent">{reasonFor(item)}</span>
              {!blocked && <Button icon={ArrowUpRight} onClick={() => onReview(item)}>Review on canvas</Button>}
            </div>
            <h3 className="break-words text-[14px] font-medium">{labels(item.draft.actions)}</h3>
            <p className="break-words text-muted">{item.draft.requires} · {item.interactions} {item.interactions === 1 ? "interaction" : "interactions"} · {item.checks} UI {item.checks === 1 ? "check" : "checks"}</p>
            {item.parameters.length > 0 && <p className="break-words text-warn">Provide test values for {item.parameters.join(", ")}.</p>}
            {item.status === "needsServices" && <p className="text-warn">Configure services and protected paths before navigation.</p>}
            {item.status === "needsReview" && <p className="text-warn">Review the starting state and catalog rules before proposing this path.</p>}
          </article>;
        })}
        <p className="text-muted">New paths use the recorded UI steps. Review business expectations separately.</p>
      </>}
    </div>
  </Modal>;
}
