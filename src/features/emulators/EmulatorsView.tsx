import { useEffect, useState } from "react";
import clsx from "clsx";
import {
  Copy,
  MonitorSmartphone,
  Play,
  Plus,
  RefreshCw,
} from "lucide-react";
import { invoke } from "../../lib/tauri";
import { qError } from "../../lib/query";
import {
  useAvdsQuery,
  useInvalidateEmulators,
} from "../../queries/emulators";
import { Badge } from "../../components/ui/primitives";
import { Button } from "../../components/ui/Button";
import { ErrorBox } from "../../components/ui/ErrorBox";
import { useTraffic } from "../../store/traffic";
import { CreateEmulators, EmulatorProgress } from "./CreateEmulators";
import { EmulatorDetail } from "./EmulatorDetail";
import { avdSummary, resolveSelectedAvd } from "./emulatorSelection";

interface HostCheckLite {
  status: "ok" | "warn" | "fail";
  title: string;
  detail: string;
}

export function EmulatorsView() {
  const setOnboarding = useTraffic((s) => s.setOnboarding);
  const setSetupOpen = useTraffic((s) => s.setSetupOpen);
  const targetSerial = useTraffic((s) => s.targetSerial);
  const targetAvd = useTraffic((s) => s.targetAvd);
  const avdsQ = useAvdsQuery();
  const refresh = useInvalidateEmulators();
  const avds = avdsQ.data ?? [];
  const [actionError, setActionError] = useState<string | null>(null);
  const busy = avdsQ.isFetching;
  const [selectedName, setSelectedName] = useState<string | null>(null);
  const [creating, setCreating] = useState(false);
  const [hostReady, setHostReady] = useState<boolean | null>(null);
  const [hostIssues, setHostIssues] = useState<HostCheckLite[] | null>(null);

  const anyQueryError = avdsQ.isError;
  const queryError = qError(avdsQ.error);

  useEffect(() => {
    if (!anyQueryError) {
      setHostReady((cur) => (cur === false ? true : cur));
      return;
    }
    let cancelled = false;
    (async () => {
      const checks = await invoke<HostCheckLite[]>("run_host_doctor").catch(() => null);
      if (cancelled) return;
      if (checks && checks.some((c) => c.status === "fail")) {
        setHostReady(false);
        setHostIssues(checks.filter((c) => c.status === "fail"));
      } else {
        setHostReady(true);
      }
    })();
    return () => {
      cancelled = true;
    };
  }, [anyQueryError]);

  async function launch(avdName: string) {
    setActionError(null);
    try {
      await invoke("launch_avd", { name: avdName });
      setOnboarding({ avdName, createdNew: false });
      setTimeout(() => void refresh(), 1500);
    } catch (e) {
      setActionError(String(e));
    }
  }

  async function duplicate(avdName: string) {
    setActionError(null);
    try {
      await invoke<string>("duplicate_avd", { name: avdName });
      await refresh();
    } catch (e) {
      setActionError(String(e));
    }
  }

  function openCreate() {
    setCreating(true);
    requestAnimationFrame(() => document.getElementById("create-avd-name")?.focus());
  }

  const selectedAvd = resolveSelectedAvd(avds, selectedName, targetSerial, targetAvd);
  const showCreate = creating || selectedAvd == null;
  const viewError = actionError ?? queryError;

  if (hostReady === false) {
    const failing = (hostIssues ?? []).map((c) => c.title).join(", ");
    return (
      <div className="panel flex h-full flex-col items-center justify-center p-6">
        <div className="flex max-w-md flex-col items-center gap-3 text-center">
          <MonitorSmartphone size={28} className="text-muted" />
          <p className="text-sm font-semibold text-txt">Set up your Android environment</p>
          <p className="text-[12px] leading-relaxed text-muted">
            Beholder needs the Android SDK tooling to manage emulators. Missing: {failing}.
          </p>
          <details className="w-full rounded-[var(--radius-md)] bg-surface-2 px-3 py-2 text-left">
            <summary className="cursor-pointer text-[11px] text-muted">Details</summary>
            <ul className="mt-1.5 flex flex-col gap-1">
              {(hostIssues ?? []).map((c) => (
                <li key={c.title} className="break-all font-mono text-[10px] text-muted">
                  {c.title}: {c.detail}
                </li>
              ))}
            </ul>
          </details>
          <Button variant="primary" onClick={() => setSetupOpen(true)}>
            Open setup
          </Button>
        </div>
      </div>
    );
  }

  return (
    <div className="flex h-full min-h-0 flex-col gap-2">
      <EmulatorProgress />
      {viewError && <ErrorBox message={viewError} className="shrink-0" />}
      <div className="flex min-h-0 flex-1 gap-2">
        <section className="panel flex w-[360px] shrink-0 flex-col">
          <div className="flex h-12 shrink-0 items-center gap-2 px-4">
            <p className="text-[13px] font-semibold text-txt">Emulators</p>
            <span className="text-[12px] text-muted">{avds.length}</span>
            <span className="flex-1" />
            <Button
              variant="ghost"
              size="icon"
              onClick={refresh}
              disabled={busy}
              title="Refresh"
              aria-label="Refresh"
            >
              <RefreshCw size={14} className={busy ? "animate-spin" : ""} />
            </Button>
            <Button variant="ghost" size="sm" icon={Plus} onClick={openCreate}>
              New emulator
            </Button>
          </div>
          <div className="min-h-0 flex-1 overflow-y-auto px-2 pb-2">
            {avds.length === 0 && (
              <div className="m-2 flex flex-col items-center gap-2 rounded-[var(--radius-md)] bg-surface-2 px-3 py-5 text-center">
                <p className="text-[12px] font-medium text-txt">No emulators yet</p>
                <p className="text-[11px] text-muted">
                  Beholder picks a rootable image and applies the right settings automatically.
                </p>
                <Button variant="ghost" size="sm" icon={Plus} onClick={openCreate}>
                  Create emulator
                </Button>
              </div>
            )}
            <ul className="flex flex-col gap-0.5">
              {avds.map((avd) => {
                const active = !showCreate && selectedAvd?.name === avd.name;
                return (
                  <li
                    key={avd.name}
                    className={clsx(
                      "flex h-[52px] items-center gap-2 rounded-[var(--radius-md)] pr-2 transition-colors",
                      active ? "bg-accent/10 shadow-[inset_0_0_0_1px_var(--line)]" : "hover:bg-surface-2",
                    )}
                  >
                    <button
                      type="button"
                      aria-pressed={active}
                      onClick={() => {
                        setSelectedName(avd.name);
                        setCreating(false);
                      }}
                      className="focus-ring flex h-full min-w-0 flex-1 flex-col justify-center rounded-[var(--radius-md)] pl-3 text-left"
                    >
                      <span className="truncate font-mono text-[12px] font-semibold text-txt">
                        {avd.name}
                      </span>
                      <span className="truncate font-mono text-[11px] text-muted">
                        {avdSummary(avd)}
                      </span>
                    </button>
                    <div className="flex shrink-0 items-center gap-1.5">
                      {avd.running && <Badge tone="accent">running</Badge>}
                      {!avd.beholder_ready && <Badge tone="danger">no root</Badge>}
                      {!avd.running && avd.beholder_ready && (
                        <>
                          <Button
                            variant="ghost"
                            size="sm"
                            icon={Copy}
                            onClick={() => duplicate(avd.name)}
                            title="Copy this emulator with its apps and data, to run Lab tests on several at once"
                          >
                            Duplicate
                          </Button>
                          <Button variant="ghost" size="sm" icon={Play} onClick={() => launch(avd.name)}>
                            Launch
                          </Button>
                        </>
                      )}
                    </div>
                  </li>
                );
              })}
            </ul>
          </div>
          <p className="shrink-0 border-t border-line px-4 py-3 text-[12px] leading-relaxed text-muted">
            Play Store images refuse adb root, so Beholder cannot capture from them.
          </p>
        </section>

        <section className="panel flex min-w-0 flex-1 flex-col">
          <div className="min-h-0 flex-1 overflow-y-auto">
            <div className="max-w-3xl px-5 pb-5 pt-1">
              {avdsQ.isPending ? <p className="py-4 text-[12px] text-muted">Checking emulators…</p> : showCreate || selectedAvd == null ? (
                <CreateEmulators
                  onClose={selectedAvd ? () => setCreating(false) : undefined}
                  onReady={(_, name) => {
                    setSelectedName(name);
                    setCreating(false);
                  }}
                />
              ) : (
                <EmulatorDetail avd={selectedAvd} onLaunch={launch} />
              )}
            </div>
          </div>
        </section>
      </div>
    </div>
  );
}
