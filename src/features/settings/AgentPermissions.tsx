import { useId, useMemo, useRef, useState } from "react";
import clsx from "clsx";
import {
  Activity, ChevronRight, Database, Eye, FilePenLine, FlaskConical, Globe, Hand, KeyRound,
  Package, Reply, Route, Search, ShieldAlert, Smartphone, SquareTerminal, Stethoscope,
  type LucideIcon,
} from "lucide-react";
import { Button } from "../../components/ui/Button";
import { Input } from "../../components/ui/Input";
import { SegmentedControl } from "../../components/ui/SegmentedControl";
import { Toggle } from "../../components/ui/Toggle";
import { toolAccess, type AgentBridgeStatus } from "./agentBridge";
import { groupTools, matchingGroups, type AccessFilter, type ToolGroup } from "./toolGroups";

const icons: Record<string, LucideIcon> = {
  emulators: Smartphone,
  capture: Activity,
  metrics_write: Activity,
  metrics_delete: ShieldAlert,
  console: SquareTerminal,
  lab_runs: FlaskConical,
  lab_act: Hand,
  lab_impact: Activity,
  lab_reports: Activity,
  lab_plan: Eye,
  lab_propose: FilePenLine,
  lab_edit: FilePenLine,
  database: Database,
  apks: Package,
  routes: Route,
  mocks: Reply,
  hosts: Globe,
  doctor: Stethoscope,
};

const filters = [
  { value: "all", label: "All" },
  { value: "allowed", label: "Allowed" },
  { value: "locked", label: "Locked" },
] as const;

type PermissionProps = {
  status: AgentBridgeStatus;
  busy: boolean;
  onChange: (permission: string, allowed: boolean) => void;
};

function PermissionRow({
  group, status, busy, onChange, searching,
}: PermissionProps & { group: ToolGroup; searching: boolean }) {
  const { permission, tools, label, allowed, warning } = group;
  const [expanded, setExpanded] = useState(searching);
  const [confirm, setConfirm] = useState(false);
  const switchArea = useRef<HTMLDivElement>(null);
  const id = useId();
  const Icon = permission ? icons[permission] ?? KeyRound : Eye;
  function finish(allow: boolean) {
    setConfirm(false);
    switchArea.current?.querySelector("button")?.focus();
    if (allow && permission) onChange(permission, true);
  }

  return (
    <li>
      <div className="flex items-center gap-3 pl-1.5 pr-4">
        <button
          type="button"
          aria-expanded={expanded}
          aria-controls={expanded ? id : undefined}
          onClick={() => setExpanded(!expanded)}
          className="focus-ring flex min-h-[58px] min-w-0 flex-1 items-center gap-3 rounded-lg px-2 py-2 text-left hover:bg-surface-2/60"
        >
          <Icon
            size={17}
            strokeWidth={1.7}
            className={clsx("shrink-0", allowed && permission && status.enabled ? "text-accent" : "text-muted")}
          />
          <span className="min-w-0 flex-1">
            <span className="block text-[13px] font-medium text-txt">{label}</span>
            <span className="mt-0.5 block text-[11px] leading-snug text-muted">{group.summary}</span>
          </span>
          <span className="flex shrink-0 items-center gap-1.5 text-[11px] tabular-nums text-muted">
            {tools.length < group.total && `${tools.length} of `}
            {group.total} {group.total === 1 ? "tool" : "tools"}
            <ChevronRight size={13} aria-hidden className={clsx(expanded && "rotate-90")} />
          </span>
        </button>
        <div className="flex w-8 shrink-0 justify-center" ref={switchArea}>
          {permission ? (
            <Toggle
              checked={allowed}
              disabled={busy || (permission === "lab_act" && !status.permissions.includes("lab_runs"))}
              label={`Allow ${label.toLowerCase()}`}
              onChange={(next) => {
                if (warning && next) setConfirm(!confirm);
                else onChange(permission, next);
              }}
            />
          ) : (
            <span className="text-[11px] font-medium text-muted">{status.enabled ? "On" : "Off"}</span>
          )}
        </div>
      </div>
      {confirm && !allowed && warning && (
        <div
          className="mx-3 mb-3 flex items-start gap-2 rounded-lg border border-warn/30 bg-warn/5 p-3"
          role="group"
          aria-label={`Allow ${label.toLowerCase()}?`}
          onKeyDown={(event) => {
            if (event.key === "Escape") {
              event.stopPropagation();
              finish(false);
            }
          }}
        >
          <ShieldAlert size={16} className="mt-0.5 shrink-0 text-warn" />
          <div className="min-w-0 flex-1">
            <p className="text-[12px] leading-relaxed text-txt">{warning}</p>
            <div className="mt-2 flex justify-end gap-2">
              <Button size="sm" autoFocus onClick={() => finish(false)}>Cancel</Button>
              <Button size="sm" variant="primary" disabled={busy} onClick={() => finish(true)}>
                Allow {label.toLowerCase()}
              </Button>
            </div>
          </div>
        </div>
      )}
      {expanded && (
        <div id={id} className="border-t border-line/60 bg-bg/50 py-1 pl-11 pr-4">
          {tools.map((tool) => (
            <details key={tool.name} className="group/tool">
              <summary className="focus-ring flex cursor-pointer list-none items-center gap-2 rounded py-2 text-[11px] text-muted hover:text-txt">
                <ChevronRight size={12} className="shrink-0 group-open/tool:rotate-90" />
                <code className="min-w-0 flex-1 break-all font-mono text-txt">{tool.name}</code>
                <span className={clsx(allowed && permission && status.enabled && "text-ok")}>
                  {toolAccess(status, tool)}
                </span>
              </summary>
              <p className="pb-3 pl-5 text-[12px] leading-relaxed text-muted">{tool.description}</p>
            </details>
          ))}
        </div>
      )}
    </li>
  );
}

export function AgentPermissions({ status, busy, onChange }: PermissionProps) {
  const [filter, setFilter] = useState("");
  const [access, setAccess] = useState<AccessFilter>("all");
  const query = filter.trim().toLowerCase();
  const groups = useMemo(() => groupTools(status.tools, status.permissions), [status.tools, status.permissions]);
  const visible = useMemo(() => matchingGroups(groups, query, access), [groups, query, access]);
  const controls = groups.filter((group) => group.permission);
  const allowed = controls.filter((group) => group.allowed).length;
  return (
    <section aria-label="Module permissions">
      <div className="flex items-baseline justify-between gap-3">
        <h2 className="text-[14px] font-semibold text-txt">Module permissions</h2>
        <span className="text-[12px] tabular-nums text-muted" aria-live="polite">
          {allowed} of {controls.length} {status.enabled ? "allowed" : "saved"}
        </span>
      </div>
      <p className="mt-1 text-[12px] leading-relaxed text-muted">
        {status.enabled
          ? "Each switch controls a whole module for all connected agents."
          : "The bridge is off. Saved permissions take effect when you turn it on."}
      </p>
      <div className="my-3 flex items-center gap-2.5">
        <Input
          type="search"
          aria-label="Filter MCP tools"
          placeholder={`Search ${status.tools.length} tools or modules`}
          trailingIcon={Search}
          value={filter}
          onChange={(event) => setFilter(event.target.value)}
          onKeyDown={(event) => {
            if (event.key === "Escape" && filter) {
              event.stopPropagation();
              setFilter("");
            }
          }}
        />
        <SegmentedControl ariaLabel="Filter permissions" options={filters} value={access} onChange={setAccess} />
      </div>
      {visible.length > 0 ? (
        <ul className="divide-y divide-line overflow-hidden rounded-xl border border-line bg-surface">
          {visible.map((group) => (
            <PermissionRow
              key={`${group.permission}:${query}:${access}`}
              group={group}
              status={status}
              busy={busy}
              searching={Boolean(query)}
              onChange={onChange}
            />
          ))}
        </ul>
      ) : (
        <div className="rounded-xl border border-line py-6 text-center text-[12px] text-muted">
          <p className="mb-2">{query ? "No matching tools" : `No ${access} permissions`}</p>
          <Button size="sm" onClick={() => { setAccess("all"); setFilter(""); }}>Show all tools</Button>
        </div>
      )}
    </section>
  );
}
