import { useEffect, useMemo, useRef, useState } from "react";
import clsx from "clsx";
import {
  ChevronDown,
  CircleDot,
  Loader2,
  MonitorSmartphone,
  RefreshCw,
  Smartphone,
} from "lucide-react";
import { resolveEmulator } from "../emulators/provision";
import { invoke } from "../../lib/tauri";
import { qError } from "../../lib/query";
import { useDropdownPosition } from "../../components/ui/popover";
import { Button } from "../../components/ui/Button";
import { useAdbDevicesQuery, useInvalidateDevices } from "../../queries/devices";
import { useAvdsQuery } from "../../queries/emulators";
import {
  applyBootEvent,
  buildDeviceOptions,
  type BootState,
  type RunningDeviceOption,
  type StoppedAvdOption,
} from "./deviceOptions";

function errorText(e: unknown): string {
  return String(e).replace(/^Error: /, "");
}

export function DevicePicker({
  serial,
  onSelect,
}: {
  serial: string;
  onSelect: (serial: string) => void;
}) {
  const devicesQ = useAdbDevicesQuery();
  const avdsQ = useAvdsQuery();
  const refresh = useInvalidateDevices();
  const devices = devicesQ.data ?? [];
  const avds = avdsQ.data ?? [];
  const loading = devicesQ.isPending || avdsQ.isPending;
  const error = qError(devicesQ.error) ?? qError(avdsQ.error);
  const refreshing = (devicesQ.isFetching || avdsQ.isFetching) && !loading;

  const [boot, setBoot] = useState<BootState>({ phase: "idle" });
  const [open, setOpen] = useState(false);
  const ref = useRef<HTMLDivElement>(null);
  const { anchorRef, menuRef, style } = useDropdownPosition(open, { width: 320, estHeight: 300 });

  const options = useMemo(() => buildDeviceOptions(devices, avds), [devices, avds]);

  useEffect(() => {
    if (!open) return;
    void refresh();
    function onClickOutside(e: MouseEvent) {
      if (ref.current && !ref.current.contains(e.target as Node)) setOpen(false);
    }
    window.addEventListener("mousedown", onClickOutside);
    return () => window.removeEventListener("mousedown", onClickOutside);
  }, [open, refresh]);
  const running = options.filter((o): o is RunningDeviceOption => o.kind === "device");
  const stopped = options.filter((o): o is StoppedAvdOption => o.kind === "avd");
  const firstRunningId = running[0]?.id ?? "";
  const hasSelectedRunning = running.some((d) => d.id === serial);

  useEffect(() => {
    if (!firstRunningId || hasSelectedRunning) return;
    onSelect(firstRunningId);
  }, [firstRunningId, hasSelectedRunning, onSelect]);

  async function bootAvd(name: string) {
    if (boot.phase === "booting") return;
    setBoot((cur) => applyBootEvent(cur, { type: "start", avdName: name }));
    try {
      await invoke("launch_avd", { name });
      const resolved = await resolveEmulator(name);
      await invoke("wait_booted", { serial: resolved });
      setBoot((cur) => applyBootEvent(cur, { type: "reset" }));
      await refresh();
      onSelect(resolved);
      setOpen(false);
    } catch (e) {
      setBoot((cur) =>
        applyBootEvent(cur, { type: "fail", avdName: name, message: errorText(e) }),
      );
    }
  }

  const booting = boot.phase === "booting" ? boot.avdName : null;

  return (
    <div ref={ref} className="relative">
      <Button
        ref={anchorRef}
        variant="subtle"
        size="sm"
        onClick={() => setOpen(!open)}
      >
        <MonitorSmartphone size={14} className="text-muted" />
        <span className="max-w-52 truncate font-mono">
          {booting ? `Booting ${booting}…` : serial || "select device"}
        </span>
        {booting ? (
          <Loader2 size={14} className="animate-spin text-accent" />
        ) : (
          <ChevronDown size={14} className="text-muted" />
        )}
      </Button>
      {open && (
        <div
          ref={menuRef}
          style={style}
          className="anim-pop-in z-20 overflow-y-auto overscroll-contain rounded-[var(--radius-md)] popover p-1.5 text-left"
        >
          {error && (
            <p className="px-2 py-2 text-[11px] leading-relaxed text-danger">{error}</p>
          )}
          {loading && options.length === 0 && (
            <p className="flex items-center gap-2 px-2 py-2 text-[11px] text-muted">
              <Loader2 size={12} className="animate-spin" /> Searching for devices…
            </p>
          )}
          {!loading && !error && options.length === 0 && (
            <p className="px-2 py-2 text-[11px] text-muted">No devices or emulators found.</p>
          )}
          {running.length > 0 && (
            <p className="px-2 pb-1 pt-1.5 text-[10px] uppercase tracking-wider text-muted/70">
              running
            </p>
          )}
          {running.map((o) => (
            <DeviceRow
              key={o.id}
              option={o}
              active={serial === o.id}
              onSelect={() => {
                setOpen(false);
                onSelect(o.id);
              }}
            />
          ))}
          {stopped.length > 0 && (
            <p className="px-2 pb-1 pt-1.5 text-[10px] uppercase tracking-wider text-muted/70">
              stopped avds
            </p>
          )}
          {stopped.map((o) => (
            <AvdRow
              key={o.id}
              option={o}
              booting={booting === o.name}
              disabled={booting != null}
              onBoot={() => bootAvd(o.name)}
            />
          ))}
          {boot.phase === "error" && (
            <p className="px-2 py-2 text-[11px] leading-relaxed text-danger" title={boot.message}>
              {boot.message}
            </p>
          )}
          <button
            type="button"
            onClick={() => void refresh()}
            disabled={refreshing}
            className="focus-ring mt-1 flex w-full items-center gap-2 rounded-md px-2.5 py-2 text-[12px] text-muted transition-colors hover:bg-surface disabled:pointer-events-none disabled:opacity-40"
          >
            <RefreshCw size={12} className={refreshing ? "animate-spin" : ""} /> Refresh
          </button>
        </div>
      )}
    </div>
  );
}

function DeviceRow({
  option,
  active,
  onSelect,
}: {
  option: RunningDeviceOption;
  active: boolean;
  onSelect: () => void;
}) {
  return (
    <button
      type="button"
      onClick={onSelect}
      className={clsx(
        "focus-ring flex w-full items-center gap-2 rounded-md px-2.5 py-1.5 text-left text-[12px] transition-colors hover:bg-surface",
        active && "bg-surface",
      )}
    >
      {option.isEmulator ? (
        <CircleDot size={12} className="shrink-0 text-ok" />
      ) : (
        <Smartphone size={12} className="shrink-0 text-accent" />
      )}
      <span className="min-w-0 flex-1 truncate font-mono text-txt/90">{option.serial}</span>
      <span className="shrink-0 text-[10px] text-muted/70">
        {option.isEmulator ? "emulator" : "device"}
      </span>
      {active && <span className="h-1.5 w-1.5 shrink-0 rounded-full bg-accent" />}
    </button>
  );
}

function AvdRow({
  option,
  booting,
  disabled,
  onBoot,
}: {
  option: StoppedAvdOption;
  booting: boolean;
  disabled: boolean;
  onBoot: () => void;
}) {
  return (
    <button
      type="button"
      onClick={onBoot}
      disabled={disabled}
      className={clsx(
        "focus-ring flex w-full items-center gap-2 rounded-md px-2.5 py-1.5 text-left text-[12px] transition-colors hover:bg-surface disabled:pointer-events-none disabled:opacity-40",
        booting && "bg-surface",
      )}
    >
      {booting ? (
        <Loader2 size={12} className="shrink-0 animate-spin text-accent" />
      ) : (
        <span className="h-3 w-3 shrink-0" />
      )}
      <span className="min-w-0 flex-1 truncate font-mono text-txt/90">
        {booting ? `Booting ${option.name}…` : option.name}
      </span>
      <span className="shrink-0 text-[10px] text-muted/70">
        {option.beholderReady ? `API ${option.apiLevel ?? "?"}` : "no root"}
      </span>
    </button>
  );
}
