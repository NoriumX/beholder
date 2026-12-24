import { useEffect, useRef, useState } from "react";
import clsx from "clsx";
import { Activity, Play, Plus, Replace, RotateCcw, Route, Users } from "lucide-react";
import { invoke, isTauri } from "../../lib/tauri";
import { qError } from "../../lib/query";
import { useAdbDevicesQuery, useInvalidateDevices } from "../../queries/devices";
import { useAvdsQuery, useInvalidateEmulators } from "../../queries/emulators";
import { buildTargetItems } from "./targetItems";
import { canMix, hasTabs, nextTarget } from "./deviceTabs";
import { DeviceStrip } from "./DeviceStrip";
import { chooseTab, useDeviceTabs } from "./useDeviceTabs";
import { MappingControl } from "../screenmap/MappingControl";
import { captureTab, startCapture, stopCapture } from "./startCapture";
import { useDeviceWizard } from "../devices/store";
import { useCaptureHealthQuery, type CaptureCheckT } from "../../queries/captureHealth";
import { useMocks } from "../../queries/mocks";
import { useDeviceSessions, type DeviceSession } from "../../queries/deviceSessions";
import { useRoutesStatus } from "../../queries/routes";
import { useShareStatus } from "../../queries/share";
import { peerName } from "../routes/share";
import type { AvdInfo } from "../../store/types";
import { useTraffic, type View } from "../../store/traffic";
import { usePalette } from "../palette/store";
import { ErrorBox } from "../../components/ui/ErrorBox";
import { Button } from "../../components/ui/Button";
import { Menu } from "../../components/ui/Menu";
import { formatElapsed, healthSummary, type HealthTone } from "./captureStatus";

const HEALTH_TONE_CLS: Record<HealthTone, string> = {
  muted: "text-muted hover:text-txt",
  ok: "text-ok",
  warn: "text-warn",
  danger: "text-danger",
};

export function CommandBar() {
  const metro = useTraffic((s) => s.metro);
  const view = useTraffic((s) => s.activeView);
  const setTarget = useTraffic((s) => s.setTarget);
  const setActiveView = useTraffic((s) => s.setActiveView);
  const setOnboarding = useTraffic((s) => s.setOnboarding);

  const adbQ = useAdbDevicesQuery(true);
  const avdsQ = useAvdsQuery();
  const sessions = useDeviceSessions();
  const { target, tabs, chosen, several, all } = useDeviceTabs();
  const showsAll = all && canMix(view);
  const shown = hasTabs(view) && !showsAll ? chosen : null;
  const session = shown?.session ?? null;
  const capturing = session?.capturing ? session : null;
  const healthQ = useCaptureHealthQuery(capturing?.serial ?? null);
  const checks = healthQ.data ?? [];
  const refreshAvds = useInvalidateEmulators();
  const refreshDevices = useInvalidateDevices();
  const [busy, setBusy] = useState<string[]>([]);
  const [error, setError] = useState<string | null>(null);

  const onlineSerials = (adbQ.data ?? [])
    .filter((d) => d.state === "Online")
    .map((d) => d.serial)
    .join(",");
  useEffect(() => {
    void refreshAvds();
    if (isTauri) {
      invoke("clear_stale_proxies").catch(() => {});
    }
  }, [onlineSerials, refreshAvds]);

  useEffect(() => {
    const next = nextTarget(tabs, target);
    if (next) chooseTab(next);
  }, [tabs, target]);

  async function openAvd(avd: AvdInfo) {
    setTarget(null, avd.name, "emulator");
    useTraffic.getState().setAllDevices(false);
    try {
      await invoke("launch_avd", { name: avd.name });
      setOnboarding({ avdName: avd.name, createdNew: false });
    } catch (e) {
      setError(String(e));
    }
  }

  async function change(serial: string, work: () => Promise<unknown>) {
    setBusy((list) => [...list, serial]);
    setError(null);
    try {
      await work();
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy((list) => list.filter((s) => s !== serial));
    }
  }

  const restart = (serial: string) => change(serial, async () => {
    await startCapture(serial, "capture_restart");
    if (!sessions.some((s) => s.capturing && s.serial !== serial)) useTraffic.getState().clear();
  });

  const addItems = buildTargetItems({
    avds: avdsQ.data ?? [],
    devices: adbQ.data ?? [],
    targetSerial: target.serial,
    adbError: qError(adbQ.error) ?? qError(avdsQ.error),
    onOpenAvd: (avd) => void openAvd(avd),
    onSetup: (serial) => useDeviceWizard.getState().open(serial),
    onCreate: () => setActiveView("emulators"),
  });

  const summary = healthSummary({
    checks,
    unknown: healthQ.isPending || healthQ.isError,
    capturePort: capturing?.port ?? null,
    metro: capturing?.main ? metro : null,
  });

  return (
    <header data-tauri-drag-region className="app-toolbar relative z-30 h-[46px] shrink-0">
      <div data-tauri-drag-region className="flex h-full flex-nowrap items-center gap-3 pl-[76px] pr-3">
        {hasTabs(view) && (
          <div className="flex h-full min-w-0 items-center gap-1">
            <DeviceStrip tabs={tabs} chosen={chosen} all={showsAll} withAll={several && canMix(view)} />
            <Menu
              items={addItems}
              onClose={() => {}}
              width={320}
              trigger={(t) => (
                <button
                  ref={t.ref}
                  type="button"
                  className="press focus-ring relative z-10 flex h-[30px] min-w-[30px] shrink-0 items-center justify-center gap-1.5 whitespace-nowrap rounded-[8px] px-1.5 text-[13px] text-muted hover:bg-surface-2 hover:text-txt"
                  onClick={() => {
                    void refreshAvds();
                    void refreshDevices();
                    t.onClick();
                  }}
                  aria-haspopup="menu"
                  aria-expanded={t["aria-expanded"]}
                  aria-label="Open a device"
                  title="Open a device"
                >
                  <Plus size={15} aria-hidden="true" />
                  {tabs.length === 0 && "Open a device"}
                </button>
              )}
            />
          </div>
        )}
        {shown ? (
          <CaptureControl
            session={session}
            ready={shown.serial != null}
            busy={shown.serial != null && busy.includes(shown.serial)}
            onStart={() => shown.serial && void change(shown.serial, () => captureTab(shown))}
            onStop={() => shown.serial && void change(shown.serial, () => stopCapture(shown.serial ?? ""))}
          />
        ) : (
          (!hasTabs(view) || showsAll) && <NowCapturing count={sessions.filter((s) => s.capturing).length} />
        )}

        <div data-tauri-drag-region className="h-full min-w-2 flex-1" />

        <div className="flex min-w-0 shrink-0 items-center gap-0.5">
          <MappingControl compact />
          {capturing && (
            <CaptureDoctor
              summary={summary.text}
              tone={summary.tone}
              checks={checks}
              busy={busy.includes(capturing.serial)}
              locked={capturing.testing}
              onRestart={() => void restart(capturing.serial)}
            />
          )}
          <SharedChip />
          <MocksChip />
          <LocalRoutesChip />
        </div>

        <button
          type="button"
          onClick={() => usePalette.getState().toggle()}
          aria-label="Search or run a command"
          aria-keyshortcuts="Meta+K Control+K"
          className="press focus-ring flex h-7 w-55 min-w-0 shrink items-center justify-between gap-6 rounded-[8px] bg-surface pl-3 pr-1.5 text-[12px] text-muted shadow-[inset_0_0_0_1px_var(--line)] hover:text-txt max-[1000px]:w-auto max-[1000px]:shrink-0 max-[1000px]:pl-1.5"
        >
          <span className="truncate max-[1000px]:hidden">Search or run a command</span>
          <kbd className="shrink-0 rounded-[4px] bg-surface-2 px-1.5 py-px font-mono text-[11px] leading-4 text-muted">
            ⌘K
          </kbd>
        </button>
      </div>

      {error && <FloatingError message={error} />}
    </header>
  );
}

export function FloatingError({ message }: { message: string }) {
  return (
    <div className="anim-pop-in absolute right-2 top-full z-40 w-80 max-w-[calc(100vw-1rem)] rounded-[10px] bg-[var(--surface-2-solid)] shadow-[var(--shadow-3),inset_0_0_0_1px_var(--line)]">
      <ErrorBox message={message} />
    </div>
  );
}

export function sharedChipLabel(status: { state: string | null; name: string; host: string; address: string }): string {
  if (status.state === "notReachable") return `Shared \u00b7 can't reach ${peerName(status)}`;
  if (status.state === "denied") return "Shared \u00b7 not connected";
  return `Shared \u00b7 ${status.name || peerName(status)}`;
}

const EXTRA = "press focus-ring flex h-7 shrink-0 items-center gap-1.5 whitespace-nowrap rounded-[8px] px-[7px] text-[12px] tabular-nums hover:bg-surface-2";

function openView(view: View) {
  useTraffic.getState().setActiveView(view);
  useTraffic.getState().setSettingsOpen(false);
}

function SharedChip() {
  const { data } = useShareStatus(false);
  if (!data || !data.joined || !data.enabled || data.state === "ended" || data.state === null) {
    return null;
  }
  const label = sharedChipLabel(data);
  return (
    <button
      type="button"
      onClick={() => openView("routes")}
      aria-label={label}
      title={`${label}. Requests to ${data.name || "the shared environment"} go to ${peerName(data)}`}
      className={clsx(EXTRA, data.state === "notReachable" ? "text-warn" : data.state === "denied" ? "text-muted" : "text-accent")}
    >
      <Users size={15} aria-hidden="true" />
      <span className="max-w-40 truncate max-[1200px]:hidden">{label}</span>
    </button>
  );
}

function MocksChip() {
  const { data } = useMocks();
  const on = data?.filter((m) => m.enabled).length ?? 0;
  if (on === 0) return null;
  const label = on === 1 ? "1 mock on" : `${on} mocks on`;
  return (
    <button type="button" onClick={() => openView("mocks")} aria-label={label} title={label} className={clsx(EXTRA, "text-muted hover:text-txt")}>
      <Replace size={15} aria-hidden="true" />
      {on}
    </button>
  );
}

function LocalRoutesChip() {
  const { summary } = useRoutesStatus();
  if (summary.enabled === 0) return null;
  const label = `${summary.enabled} of ${summary.total} local routes on${summary.unreachable > 0 ? `, ${summary.unreachable} unreachable` : ""}`;
  return (
    <button
      type="button"
      onClick={() => openView("routes")}
      aria-label={label}
      title={label}
      className={clsx(EXTRA, summary.unreachable > 0 ? "text-danger" : "text-muted hover:text-txt")}
    >
      <Route size={15} aria-hidden="true" />
      {summary.enabled}
    </button>
  );
}

function NowCapturing({ count }: { count: number }) {
  return (
    <span role="status" className="flex h-7 shrink-0 items-center gap-2 whitespace-nowrap text-[12px] text-muted">
      <span aria-hidden="true" className={clsx("h-[7px] w-[7px] rounded-full", count > 0 ? "bg-accent" : "bg-muted/50")} />
      {count > 0 ? `${count} capturing` : "Not capturing"}
    </span>
  );
}

function CaptureControl({ session, ready, busy, onStart, onStop }: {
  session: DeviceSession | null;
  ready: boolean;
  busy: boolean;
  onStart: () => void;
  onStop: () => void;
}) {
  return (
    <>
      {session?.testing && <RunningPill label="Testing" since={session.started_at} />}
      {session?.capturing && !session.testing && <RunningPill label="Capturing" since={session.started_at} busy={busy} onStop={onStop} />}
      {!session?.capturing && (
        <Button
          variant="primary"
          size="sm"
          icon={Play}
          disabled={busy || !ready}
          onClick={onStart}
          className="shrink-0 whitespace-nowrap rounded-full!"
          title={ready ? "Start capture" : "Waiting for the device to start"}
        >
          Capture
        </Button>
      )}
    </>
  );
}

function RunningPill({ label, since, busy, onStop }: { label: string; since: number; busy?: boolean; onStop?: () => void }) {
  const [now, setNow] = useState(() => Date.now());

  useEffect(() => {
    const t = window.setInterval(() => setNow(Date.now()), 1000);
    return () => window.clearInterval(t);
  }, []);

  return (
    <div
      role="status"
      aria-label={`${label} on this device`}
      className={clsx(
        "flex h-7 shrink-0 items-center gap-2 rounded-full bg-accent/13 pl-3 text-[12px] shadow-[inset_0_0_0_1px_color-mix(in_srgb,var(--accent)_22%,transparent)]",
        onStop ? "pr-1" : "pr-3",
      )}
    >
      <span className="font-semibold text-accent">{label}</span>
      <span className="font-mono tabular-nums text-txt">{formatElapsed(now - since)}</span>
      {onStop && (
        <button
          type="button"
          onClick={onStop}
          disabled={busy}
          aria-label="Stop capture"
          title="Stop capture"
          className="press focus-ring grid h-5 w-5 place-items-center rounded-full hover:bg-danger/25 disabled:pointer-events-none disabled:opacity-40"
        >
          <span className="h-2 w-2 rounded-[2px] bg-txt" />
        </button>
      )}
    </div>
  );
}

function checkTextCls(status: CaptureCheckT["status"]): string {
  if (status === "fail") return "text-danger";
  if (status === "warn") return "text-warn";
  return "text-ok";
}

function CaptureDoctor({ summary, tone, checks, busy, locked, onRestart }: {
  summary: string;
  tone: HealthTone;
  checks: CaptureCheckT[];
  busy: boolean;
  locked: boolean;
  onRestart: () => void;
}) {
  const [open, setOpen] = useState(false);
  const ref = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!open) return;
    function onClickOutside(e: MouseEvent) {
      if (ref.current && !ref.current.contains(e.target as Node)) setOpen(false);
    }
    window.addEventListener("mousedown", onClickOutside);
    return () => window.removeEventListener("mousedown", onClickOutside);
  }, [open]);

  return (
    <div ref={ref} className="relative flex shrink-0">
      <button
        type="button"
        onClick={() => setOpen((o) => !o)}
        aria-label={`Capture health: ${summary}`}
        title={summary}
        aria-expanded={open}
        className={clsx(EXTRA, HEALTH_TONE_CLS[tone])}
      >
        <Activity size={16} aria-hidden="true" />
      </button>
      {open && (
        <div className="anim-pop-in absolute right-0 top-[34px] z-40 w-80 rounded-[10px] popover p-1.5">
          <p className="px-2 pb-1 pt-1.5 text-[12px] font-semibold text-txt">{summary}</p>
          {checks.map((c) => (
            <p key={c.id} className={clsx("px-2 py-1 text-[11px] leading-relaxed", checkTextCls(c.status))}>
              {c.title} — {c.detail}
            </p>
          ))}
          <Button
            variant="danger"
            icon={RotateCcw}
            className="mt-1 w-full"
            disabled={busy || locked}
            title={locked ? "A Lab test is using this capture" : "Restart capture"}
            onClick={() => {
              setOpen(false);
              onRestart();
            }}
          >
            Restart capture
          </Button>
        </div>
      )}
    </div>
  );
}
