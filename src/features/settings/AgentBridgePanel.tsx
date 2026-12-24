import { useCallback, useEffect, useRef, useState } from "react";
import clsx from "clsx";
import { ChevronDown, Terminal } from "lucide-react";
import { invoke, isTauri } from "../../lib/tauri";
import { toast } from "../../components/ui/toast";
import { Button } from "../../components/ui/Button";
import { Toggle } from "../../components/ui/Toggle";
import {
  connectionsLine,
  isAgentClientActive,
  type AgentBridgeStatus,
  type AgentConnections,
} from "./agentBridge";
import { AgentClientSetup } from "./AgentClientSetup";
import { AgentPermissions } from "./AgentPermissions";

function Connection({ connections }: { connections: AgentConnections }) {
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    if (!connections.enabled || !connections.last_seen_ms) return;
    const timer = window.setInterval(() => setNow(Date.now()), 5_000);
    return () => window.clearInterval(timer);
  }, [connections.enabled, connections.last_seen_ms]);

  const active = isAgentClientActive(connections);
  return (
    <p className="mt-1 flex items-center gap-1.5 text-[11px] text-muted">
      <span className={clsx("size-1.5 shrink-0 rounded-full", active ? "bg-ok" : "bg-muted/60")} />
      {connectionsLine(connections, now)}
    </p>
  );
}

export function AgentBridgePanel() {
  const [status, setStatus] = useState<AgentBridgeStatus | null>(null);
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const [setup, setSetup] = useState(false);
  const request = useRef(0);
  const refresh = useCallback(async () => {
    const id = ++request.current;
    try {
      const next = await invoke<AgentBridgeStatus>("agent_bridge_status");
      if (id === request.current) {
        setStatus(next);
        setError("");
      }
    } catch (e) {
      if (id === request.current) setError(String(e));
    }
  }, []);

  useEffect(() => {
    if (!isTauri) return;
    void refresh();
    const listeners = import("@tauri-apps/api/event").then(({ listen }) =>
      Promise.all([
        listen<AgentConnections>("agent-connections", ({ payload }) => {
          setStatus((prev) => (prev ? { ...prev, connections: payload } : prev));
        }),
        listen("config-changed", () => void refresh()),
      ]),
    );
    return () => {
      request.current++;
      void listeners.then((remove) => remove.forEach((stop) => stop()));
    };
  }, [refresh]);

  async function save(command: string, args: Record<string, unknown>) {
    if (busy) return;
    setBusy(true);
    try {
      await invoke(command, args);
    } catch (e) {
      toast(String(e), "danger");
    } finally {
      await refresh();
      setBusy(false);
    }
  }

  if (!isTauri) return <p className="text-[12px] text-muted">Open Beholder on your desktop to manage agent access.</p>;
  if (error) {
    return (
      <div role="alert" className="space-y-2 text-[12px]">
        <h2 className="font-semibold">Could not load agent permissions</h2>
        <p className="break-words text-muted">{error}</p>
        <Button onClick={() => void refresh()}>Retry</Button>
      </div>
    );
  }
  if (!status) return <p className="text-[12px] text-muted">Loading agent permissions…</p>;

  return (
    <>
      <div className="rounded-xl border border-line bg-surface">
        <div className="flex flex-wrap items-center gap-3 p-4">
          <div className="min-w-0 flex-1">
            <h2 className="text-[16px] font-semibold tracking-tight text-txt">Agent Bridge</h2>
            <Connection connections={status.connections} />
          </div>
          <Button
            icon={Terminal}
            aria-expanded={setup}
            aria-controls={setup ? "agent-client-setup" : undefined}
            onClick={() => setSetup(!setup)}
          >
            Client setup
            <ChevronDown size={13} aria-hidden className={clsx(setup && "rotate-180")} />
          </Button>
          <span className="flex items-center border-l border-line pl-3">
            <Toggle
              checked={status.enabled}
              onChange={(enabled) => void save("agent_set_enabled", { enabled })}
              disabled={busy}
              label="Enable agent bridge"
            />
          </span>
        </div>
        {setup && <AgentClientSetup status={status} />}
      </div>
      <AgentPermissions
        status={status}
        busy={busy}
        onChange={(permission, allowed) => void save("agent_set_permission", { permission, allowed })}
      />
    </>
  );
}
